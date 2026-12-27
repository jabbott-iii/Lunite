//! The script crate that a command works on, a Rust crate that also holds Lunite modules (ADR-0081:
//! packages are Rust crates, managed by Cargo), as the [package spec] describes. [`Project::find`]
//! finds it from the current folder and asks Cargo for its dependencies, [`run`] runs its program,
//! [`synced`] gives it to `lunite test`, and [`sync`] writes its `src/scripts.rs`.
//!
//! # The parts
//!
//! - [`cargo`] runs Cargo.
//! - [`disk`] reads the modules of each crate, and refuses a file outside its crate.
//! - [`manifest`] reports what is wrong with a crate, at its place in the crate's `Cargo.toml`.
//!
//! [package spec]: https://github.com/jabbott-iii/Lunite/blob/main/docs/specs/package.md

mod cargo;
pub(crate) mod disk;
pub(crate) mod manifest;

use std::ffi::OsStr;
use std::fs;
use std::io::{self, ErrorKind, Write};
use std::path::{Path, PathBuf};

use lunite_package::{Files, Limits, ModuleGraph, PackageId};

use crate::args::{CargoOptions, Script, Usage};
use crate::run::{Program, run_program};
use crate::{Report, parse};
use cargo::Start;
use disk::Disk;

/// How each file that `lunite sync` writes starts.
const MARKER: &str = "// Written by `lunite sync` ";

/// The path of a crate's program, under its `src/`.
const MAIN: &str = "main.lit";

/// What [`write_scripts`] did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Synced {
    /// The file held the text already.
    Current,
    /// It wrote the file.
    Written,
}

/// A script crate that Cargo listed, with the crates it depends on.
#[derive(Debug)]
pub(crate) struct Project {
    /// The crate's folder, which holds its `Cargo.toml`.
    pub(crate) folder: PathBuf,
    /// The crate and all it depends on.
    pub(crate) graph: ModuleGraph,
    /// The crate, one of `graph`'s.
    pub(crate) package: PackageId,
    /// What the crate's `src/scripts.rs` must hold.
    scripts: String,
}

impl Project {
    /// Returns the script crate that `from`, the current folder, is in: the one whose `Cargo.toml`
    /// is in `from`, or in the closest folder above it that has one. It returns `None` when there
    /// is no such file, or when the file's crate isn't a script crate.
    ///
    /// Cargo runs only for a script crate, or for a file that [`manifest::has_no_scripts`] can't
    /// tell about.
    fn find(from: &Path, options: CargoOptions) -> Result<Option<Self>, Report> {
        let Some(folder) = from
            .ancestors()
            .find(|folder| folder.join(manifest::FILE).is_file())
            .filter(|folder| !manifest::has_no_scripts(folder))
        else {
            return Ok(None);
        };
        let limits = Limits::default();
        let graph =
            cargo::metadata(folder, Start::Project, options, limits.json.len).and_then(|json| {
                ModuleGraph::from_metadata(&json, &mut Disk::default(), &limits)
                    .map_err(|error| manifest::report(&error, from))
            })?;
        let found = graph.package_in(folder).and_then(|package| {
            graph
                .scripts_file(package)
                .map(|scripts| (package, scripts))
        });
        Ok(found.map(|(package, scripts)| Self {
            folder: folder.into(),
            graph,
            package,
            scripts,
        }))
    }

    /// Writes the crate's `src/scripts.rs`, as [`write_scripts`] does.
    fn sync(&self, from: &Path, options: CargoOptions) -> Result<Synced, Report> {
        write_scripts(&self.folder, &self.scripts, from, options)
    }

    /// Returns the crate's program, `src/main.lit`, with the path that shows it from `from`.
    fn program(self, from: &Path) -> Result<(PathBuf, Program), Report> {
        let path = shown(from, &self.folder.join("src").join(MAIN));
        let source =
            Disk::default()
                .read(&self.folder, MAIN)
                .map_err(|error| match error.kind() {
                    ErrorKind::NotFound => Report::refused(
                        format!("the script crate has no program, '{}'", path.display()),
                        Some("add the file, or run a script by its path"),
                    ),
                    _ => unreadable(&path, &error),
                })?;
        let program = Program {
            graph: self.graph,
            package: self.package,
            source,
        };
        Ok((path, program))
    }
}

/// Returns the script crate that `from`, the current folder, is in, as [`Project::find`] finds it,
/// once its `src/scripts.rs` is up to date, or `None` outside a script crate. `lunite run` and
/// `lunite test` both start this way, so that a module they reach is one that a host will find too.
pub(crate) fn synced(from: &Path, options: CargoOptions) -> Result<Option<Project>, Report> {
    Project::find(from, options).and_then(|project| {
        project
            .map(|project| project.sync(from, options).map(|_| project))
            .transpose()
    })
}

/// Runs the program of the script crate that `from`, the current folder, is in, as `lunite run`
/// without a script does: it writes the crate's `src/scripts.rs` when that is out of date, and then
/// runs `src/main.lit` as [`run_program`] says. `script` is the command line, without a script.
///
/// Outside a script crate, the report is the usage error that `run` has no script to run.
///
/// # Errors
///
/// Returns the errors that [`run_program`] returns.
pub(crate) fn run(
    program: &OsStr,
    script: Script,
    from: &Path,
    options: CargoOptions,
) -> io::Result<Report> {
    let main = synced(from, options)
        .and_then(|project| project.ok_or_else(|| Report::usage(&Usage::NoScript)))
        .and_then(|project| project.program(from));
    match main {
        Ok((path, main)) => {
            let path = Some(path);
            run_program(program, &Script { path, ..script }, main)
        }
        Err(report) => Ok(report),
    }
}

/// Writes the `src/scripts.rs` of the script crate that `from`, the current folder, is in, as
/// `lunite sync` does, and says on `out` whether that changed the file.
///
/// # Errors
///
/// Returns the error of a write to `out` that fails.
pub(crate) fn sync(from: &Path, options: CargoOptions, out: &mut impl Write) -> io::Result<Report> {
    let synced = Project::find(from, options)
        .and_then(|project| {
            project.ok_or_else(|| {
                Report::refused(
                    "the current folder isn't in a script crate",
                    Some("`lunite init` makes a folder a script crate"),
                )
            })
        })
        .and_then(|project| {
            let path = shown(from, &scripts_path(&project.folder));
            project.sync(from, options).map(|synced| match synced {
                Synced::Current => format!("'{}' is up to date\n", path.display()),
                Synced::Written => format!("wrote '{}'\n", path.display()),
            })
        });
    say(synced, out)
}

/// Writes what a command did to `out`, or returns the report of why it did nothing.
///
/// # Errors
///
/// Returns the error of a write to `out` that fails.
pub(crate) fn say(done: Result<String, Report>, out: &mut impl Write) -> io::Result<Report> {
    match done {
        Ok(text) => out.write_all(text.as_bytes()).map(|()| Report::success()),
        Err(report) => Ok(report),
    }
}

/// Writes `text` as the `src/scripts.rs` of the crate in `folder`, unless the file holds it
/// already. The line breaks of Windows, which Git can give the file, count as the same text.
///
/// The report says why it wrote nothing, with the file's path as `from` shows it:
///
/// - The file holds something that `lunite sync` didn't write, which writing would lose.
/// - The file is out of date, and `--locked` stops every command from changing it.
/// - The file isn't a regular file, such as a symbolic link, which could lead out of the crate, or
///   the system refused to read or write it.
pub(crate) fn write_scripts(
    folder: &Path,
    text: &str,
    from: &Path,
    options: CargoOptions,
) -> Result<Synced, Report> {
    let path = scripts_path(folder);
    let name = shown(from, &path);
    if let Ok(found) = fs::symlink_metadata(&path) {
        let held = if found.is_file() {
            parse::read(&path, disk::MAX_FILE_LEN)
        } else {
            Err(io::Error::other(disk::NOT_REGULAR))
        };
        let held = held.map_err(|error| unreadable(&name, &error))?;
        let held = String::from_utf8_lossy(&held).replace("\r\n", "\n");
        if held == text {
            return Ok(Synced::Current);
        }
        if !held.starts_with(MARKER) {
            return Err(Report::refused(
                format!(
                    "'{}' holds code that `lunite sync` didn't write",
                    name.display()
                ),
                Some("move the code to another file and delete this one, which Lunite writes"),
            ));
        }
    }
    if options.locked {
        return Err(Report::refused(
            format!(
                "'{}' is out of date, and `--locked` keeps it from changing",
                name.display()
            ),
            Some("run `lunite sync` and commit the file"),
        ));
    }
    write_file(&path, from, fs::write(&path, text)).map(|()| Synced::Written)
}

/// Returns the path of the `src/scripts.rs` of the crate in `folder`.
fn scripts_path(folder: &Path) -> PathBuf {
    folder.join("src").join("scripts.rs")
}

/// Returns `path` as a message shows it to a person in `from`: relative to that folder when it is
/// inside, and whole otherwise. It has the system's separator between its parts, whichever one the
/// person typed.
pub(crate) fn shown(from: &Path, path: &Path) -> PathBuf {
    let path = path.strip_prefix(from).unwrap_or(path);
    path.components().collect()
}

/// Returns the report of `error`, which kept the file shown as `name` from being read.
pub(crate) fn unreadable(name: &Path, error: &io::Error) -> Report {
    Report::trouble(format!(
        "lunite: cannot read '{}': {error}\n",
        name.display()
    ))
}

/// Returns what `written`, a write to the file or folder at `path`, gave, or the report of its
/// error, with the path as `from` shows it.
pub(crate) fn write_file(path: &Path, from: &Path, written: io::Result<()>) -> Result<(), Report> {
    written.map_err(|error| {
        let name = shown(from, path);
        Report::trouble(format!(
            "lunite: cannot write '{}': {error}\n",
            name.display()
        ))
    })
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::Path;

    use super::{MARKER, Synced, shown, sync, write_scripts};
    use crate::args::CargoOptions;
    use crate::scratch::Scratch;
    use crate::{Report, Status};

    /// The options of a command line without any.
    const NONE: CargoOptions = CargoOptions {
        locked: false,
        offline: false,
    };
    const LOCKED: CargoOptions = CargoOptions {
        locked: true,
        offline: false,
    };

    /// The path of `src/scripts.rs`, as the system writes it.
    fn name() -> String {
        Path::new("src").join("scripts.rs").display().to_string()
    }

    /// Writes `text` as the `src/scripts.rs` of the crate in `package`, for a person who is there.
    fn write(package: &Scratch, text: &str, options: CargoOptions) -> Result<Synced, Report> {
        write_scripts(package.folder(), text, package.folder(), options)
    }

    #[test]
    fn writes_the_scripts_file_only_when_it_is_out_of_date() {
        let package = Scratch::new("scripts");
        package.write("src/lib.rs", "");
        let first = format!("{MARKER}1\n// 2\n");
        let second = format!("{MARKER}2\n");
        assert_eq!(write(&package, &first, NONE), Ok(Synced::Written));
        assert_eq!(write(&package, &first, NONE), Ok(Synced::Current));
        assert_eq!(write(&package, &first, LOCKED), Ok(Synced::Current));

        // Git gives a file the line breaks of Windows there, which change nothing.
        let windows = first.replace('\n', "\r\n");
        package.write("src/scripts.rs", &windows);
        assert_eq!(write(&package, &first, LOCKED), Ok(Synced::Current));
        let held = fs::read_to_string(package.path("src/scripts.rs")).expect("the file is there");
        assert_eq!(held, windows);

        let stale = Report::refused(
            format!(
                "'{}' is out of date, and `--locked` keeps it from changing",
                name()
            ),
            Some("run `lunite sync` and commit the file"),
        );
        assert_eq!(write(&package, &second, LOCKED), Err(stale));
        let held = fs::read_to_string(package.path("src/scripts.rs")).expect("the file is there");
        assert_eq!(held, windows);
        assert_eq!(write(&package, &second, NONE), Ok(Synced::Written));
        let held = fs::read_to_string(package.path("src/scripts.rs")).expect("the file is there");
        assert_eq!(held, second);
    }

    #[test]
    fn keeps_a_scripts_file_that_a_person_wrote() {
        let package = Scratch::new("own-scripts");
        package.write("src/scripts.rs", "fn main() {}\n");
        let report = write(&package, MARKER, NONE).expect_err("the file isn't Lunite's");
        assert_eq!(report.status, Status::Failure);
        assert_eq!(
            report.errors,
            format!(
                "\
lunite: '{}' holds code that `lunite sync` didn't write
  = hint: move the code to another file and delete this one, which Lunite writes
",
                name()
            )
        );
        let held = fs::read_to_string(package.path("src/scripts.rs")).expect("the file is there");
        assert_eq!(held, "fn main() {}\n");
    }

    #[test]
    fn says_why_the_scripts_file_can_not_be_read_or_written() {
        let package = Scratch::new("no-scripts");
        let report = write(&package, MARKER, NONE).expect_err("there is no `src`");
        assert_eq!(report.status, Status::Trouble);
        let start = format!("lunite: cannot write '{}': ", name());
        assert!(report.errors.starts_with(&start), "{}", report.errors);

        package.write("src/scripts.rs/file", "");
        assert_eq!(
            write(&package, MARKER, NONE),
            Err(Report::trouble(format!(
                "lunite: cannot read '{}': it isn't a regular file\n",
                name()
            )))
        );
    }

    #[test]
    fn shows_a_path_from_the_folder_a_person_is_in() {
        let from = Path::new("project").join("game");
        let inside = from.join("src").join("main.lit");
        assert_eq!(shown(&from, &inside), Path::new("src").join("main.lit"));
        assert_eq!(shown(&from.join("src"), &inside), Path::new("main.lit"));
        assert_eq!(shown(&from.join("tests"), &inside), inside);
    }

    #[test]
    fn a_path_is_shown_with_one_kind_of_separator() {
        // Windows takes `/` as well as `\`, so a path that a user typed can hold both.
        let from = Path::new("home");
        let typed = from.join("text/./game").join("src");
        let expected = Path::new("text").join("game").join("src");
        // Two paths that differ only in their separators are equal, so this compares their text.
        assert_eq!(shown(from, &typed).as_os_str(), expected.as_os_str());
    }

    #[test]
    fn a_folder_outside_every_crate_has_nothing_to_sync() {
        let scratch = Scratch::new("outside");
        scratch.write("Cargo.toml", "[workspace]\n");
        let mut out = Vec::new();
        let report = sync(scratch.folder(), NONE, &mut out).expect("nothing is written");
        assert_eq!(
            report,
            Report::refused(
                "the current folder isn't in a script crate",
                Some("`lunite init` makes a folder a script crate")
            )
        );
        assert_eq!(out, b"");
    }
}
