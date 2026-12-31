//! Runs `cargo metadata`, which resolves the dependencies of a project, fetches the crates it
//! lacks, and lists them all. It compiles nothing and runs no build script. It is a module of its
//! own because where Cargo starts decides what a project can make it run, as [`Start`] says
//! (ADR-0082: what script crates leave open, settled).

use std::env;
use std::ffi::OsString;
use std::fs;
use std::io::{self, ErrorKind, Read};
use std::path::{self, Path, PathBuf};
use std::process::{Command, Stdio};

use crate::args::CargoOptions;
use crate::project::manifest;
use crate::{Report, Status};

/// The folder that Cargo starts in.
///
/// Cargo reads `.cargo/config.toml` from that folder and each one above it, and the file can name a
/// program for Cargo to run as `rustc`. rustup, which most people's `cargo` is, reads
/// `rust-toolchain.toml` the same way, and that file can name a folder with a `cargo` of its own.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Start {
    /// The project's folder, so that its settings apply, such as those of a vendored source. It is
    /// for a command that runs the project's own code next, whose user trusts the project already.
    Project,
    /// Cargo's home folder, so that no file of the project names a program to run. It is for a
    /// command that only reads the project.
    #[cfg_attr(
        not(test),
        expect(
            dead_code,
            reason = "the first command that only reads a project is `check`, from M12.10"
        )
    )]
    Home,
}

/// Returns the JSON that `cargo metadata` prints for the project in `folder`, an absolute path,
/// with its `Cargo.toml` and with Cargo started where `start` says. Cargo's own messages go to
/// standard error as it writes them.
///
/// JSON longer than `limit` bytes comes back cut one byte past it, so that whatever parses it under
/// that limit refuses it, and a project can't fill the memory.
///
/// The report says why there is no JSON. When Cargo fails, it has said why itself, so the report
/// has no text.
pub(crate) fn metadata(
    folder: &Path,
    start: Start,
    options: CargoOptions,
    limit: usize,
) -> Result<Vec<u8>, Report> {
    let (json, succeeded) = command(folder, start, options)
        .and_then(|mut command| ask(&mut command, limit))
        .map_err(|error| unstarted(&error))?;
    if succeeded || json.len() > limit {
        Ok(json)
    } else {
        Err(Report {
            status: Status::Failure,
            errors: String::new(),
        })
    }
}

/// Returns the command that [`metadata`] runs.
fn command(folder: &Path, start: Start, options: CargoOptions) -> io::Result<Command> {
    let mut command = Command::new("cargo");
    command.args(["metadata", "--format-version", "1"]);
    if options.locked {
        command.arg("--locked");
    }
    if options.offline {
        command.arg("--offline");
    }
    match start {
        Start::Project => {
            command.current_dir(folder);
            Ok(command)
        }
        Start::Home => home_folder(env::var_os("CARGO_HOME"), env::home_dir()).map(|home| {
            // A relative `CARGO_HOME` would mean another folder from there.
            command.current_dir(&home).env("CARGO_HOME", home);
            command.arg("--manifest-path");
            command.arg(folder.join(manifest::FILE));
            command
        }),
    }
}

/// Returns Cargo's home folder, as an absolute path, and makes it if there is none: `var`, the
/// value of `CARGO_HOME`, unless it is empty, or else `.cargo` in `user`, the user's home folder.
fn home_folder(var: Option<OsString>, user: Option<PathBuf>) -> io::Result<PathBuf> {
    var.filter(|home| !home.is_empty())
        .map(PathBuf::from)
        .or_else(|| user.map(|user| user.join(".cargo")))
        .ok_or_else(|| io::Error::other("set `CARGO_HOME`, as there is no home folder"))
        .and_then(path::absolute)
        .and_then(|home| fs::create_dir_all(&home).map(|()| home))
}

/// Runs `command` with no input, and returns what it wrote to standard output, up to one byte past
/// `limit`, and whether it succeeded.
fn ask(command: &mut Command, limit: usize) -> io::Result<(Vec<u8>, bool)> {
    let mut child = command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .spawn()?;
    let limit = u64::try_from(limit).unwrap_or(u64::MAX);
    let mut output = Vec::new();
    // This closes the pipe at its end, so a program with more to write fails instead of waiting.
    let read = child.stdout.take().map_or(Ok(0), |pipe| {
        pipe.take(limit.saturating_add(1)).read_to_end(&mut output)
    });
    child
        .wait()
        .and_then(|status| read.map(|_| (output, status.success())))
}

/// Returns the report of `error`, which kept Cargo from starting.
fn unstarted(error: &io::Error) -> Report {
    match error.kind() {
        ErrorKind::NotFound => Report::refused(
            "cannot find `cargo`, which a script crate needs",
            Some("install Rust, which has Cargo, from https://rustup.rs"),
        ),
        _ => Report::refused(format!("cannot run `cargo`: {error}"), None),
    }
}

#[cfg(test)]
mod tests {
    use std::ffi::OsString;
    use std::fs;
    use std::io;
    use std::path::{Path, PathBuf};
    use std::process::Command;

    use super::{Start, ask, command, home_folder, metadata, unstarted};
    use crate::args::CargoOptions;
    use crate::scratch::Scratch;
    use crate::{Report, Status};

    /// More than Cargo prints for the project of a test.
    const LIMIT: usize = 1_000_000;

    /// A folder with a project of one crate and no dependency.
    fn project(name: &str) -> Scratch {
        let project = Scratch::new(name);
        project.write("Cargo.toml", "[package]\nname = \"game\"\n");
        project.write("src/lib.rs", "");
        project
    }

    /// A program that does nothing but write a file beside itself, named after it with `.ran` at
    /// the end, compiled into each of `paths` in `project`, without the ending of a program's name.
    fn add_witness(project: &Scratch, paths: &[&str]) {
        project.write(
            "witness.rs",
            r#"fn main() {
                let program = std::env::current_exe().expect("the program's path");
                std::fs::write(program.with_extension("ran"), "").expect("the file is written");
            }"#,
        );
        for path in paths {
            let program = project.path(&format!("{path}{}", std::env::consts::EXE_SUFFIX));
            fs::create_dir_all(program.parent().expect("a folder")).expect("the folder is made");
            let compiled = Command::new("rustc")
                .arg(project.path("witness.rs"))
                .arg("-o")
                .arg(&program)
                .output()
                .expect("rustc runs");
            assert!(compiled.status.success(), "{compiled:?}");
        }
    }

    /// Runs what `metadata` runs for `project` with Cargo started where `start` says, and returns
    /// whether it succeeded. The toolchain file counts, as it does for a user:
    /// `RUSTUP_TOOLCHAIN`, which `cargo test` sets for the tests, would win over it.
    fn succeeds(project: &Scratch, start: Start) -> bool {
        let mut command = command(project.folder(), start, CargoOptions::default())
            .expect("Cargo's home folder exists");
        command.env_remove("RUSTUP_TOOLCHAIN");
        let (_, succeeded) = ask(&mut command, LIMIT).expect("cargo runs");
        succeeded
    }

    #[test]
    fn a_project_that_is_only_read_names_no_program_to_run() {
        let project = project("read-only");
        add_witness(
            &project,
            &["rustc", "toolchain/bin/cargo", "toolchain/bin/rustc"],
        );
        let rustc = project.path("rustc");
        project.write(
            ".cargo/config.toml",
            &format!("[build]\nrustc = '{}'\n", rustc.display()),
        );
        project.write(
            "rust-toolchain.toml",
            &format!(
                "[toolchain]\npath = '{}'\n",
                project.path("toolchain").display()
            ),
        );
        let ran = |path: &str| project.path(path).with_extension("ran").exists();

        assert!(succeeds(&project, Start::Home));
        assert!(!ran("rustc"), "Cargo ran the project's rustc");
        assert!(
            !ran("toolchain/bin/cargo"),
            "rustup ran the project's cargo"
        );
        assert!(
            !ran("toolchain/bin/rustc"),
            "rustup ran the project's rustc"
        );

        // Both files count when Cargo starts in the project, so the check above can fail.
        succeeds(&project, Start::Project);
        assert!(ran("toolchain/bin/cargo"));
        fs::remove_file(project.path("rust-toolchain.toml")).expect("the file is removed");
        assert!(!succeeds(&project, Start::Project));
        assert!(ran("rustc"));
    }

    #[test]
    fn both_places_to_start_give_the_same_json() {
        let project = project("same-json");
        let json = |start| {
            let json = metadata(project.folder(), start, CargoOptions::default(), LIMIT)
                .expect("Cargo lists the project");
            String::from_utf8(json).expect("JSON is UTF-8")
        };
        let from_project = json(Start::Project);
        assert!(from_project.contains("\"name\":\"game\""), "{from_project}");
        assert_eq!(from_project, json(Start::Home));
    }

    #[test]
    fn gives_cargo_the_options_and_reports_its_failure_without_a_message() {
        let project = project("locked");
        let ask = |locked, offline| {
            let options = CargoOptions { locked, offline };
            metadata(project.folder(), Start::Project, options, LIMIT)
        };
        // There is no `Cargo.lock`, which `--locked` keeps Cargo from creating.
        let failed = Report {
            status: Status::Failure,
            errors: String::new(),
        };
        assert_eq!(ask(true, true), Err(failed));
        assert!(!project.path("Cargo.lock").exists());
        assert!(ask(false, true).is_ok());
        assert!(project.path("Cargo.lock").exists());
        assert!(ask(true, false).is_ok());
    }

    #[test]
    fn cuts_json_one_byte_past_the_limit() {
        let project = project("limit");
        let options = CargoOptions::default();
        let json = metadata(project.folder(), Start::Project, options, 10);
        assert_eq!(json.expect("the start of the JSON"), b"{\"packages\""[..11]);
    }

    #[test]
    fn finds_the_home_folder_of_cargo_and_creates_it() {
        let scratch = Scratch::new("home");
        let home = scratch.path("cargo");
        let user = Some(scratch.path("user"));
        let find = |var: Option<&Path>, user: &Option<PathBuf>| {
            home_folder(var.map(|var| var.into()), user.clone()).expect("a folder")
        };
        assert_eq!(find(Some(&home), &user), home);
        assert!(home.is_dir());
        let in_user = scratch.path("user").join(".cargo");
        assert_eq!(find(None, &user), in_user);
        assert!(in_user.is_dir());
        assert_eq!(find(Some(Path::new("")), &user), in_user);
        assert!(find(Some(Path::new("src")), &None).is_absolute());
    }

    #[test]
    fn says_why_there_is_no_home_folder() {
        assert_eq!(
            home_folder(None, None).map_err(|error| error.to_string()),
            Err("set `CARGO_HOME`, as there is no home folder".into())
        );
        let scratch = Scratch::new("home-file");
        scratch.write("file", "");
        let under_a_file: OsString = scratch.path("file").join("home").into();
        assert!(home_folder(Some(under_a_file), None).is_err());
    }

    #[test]
    fn says_why_cargo_did_not_start() {
        let error = ask(&mut Command::new("lunite-no-such-program"), LIMIT)
            .expect_err("there is no such program");
        let failure = |errors: &str| Report {
            status: Status::Failure,
            errors: errors.into(),
        };
        assert_eq!(
            unstarted(&error),
            failure(
                "\
lunite: cannot find `cargo`, which a script crate needs
  = hint: install Rust, which has Cargo, from https://rustup.rs
"
            )
        );
        assert_eq!(
            unstarted(&io::Error::other("the disk is on fire")),
            failure("lunite: cannot run `cargo`: the disk is on fire\n")
        );
    }
}
