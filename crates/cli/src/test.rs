//! `lunite test [paths...]`: runs each script directly in `tests/`, or each path given, as a test,
//! as the [command-line spec] describes (ADR-0085: a test is one file in `tests/`). The tests run
//! one after another, in the order of their paths, each in a state of its own made as `lunite run`
//! makes one, so nothing that one test sets reaches the next. A test passes when it ends without an
//! error.
//!
//! In a script crate, the tests are those in the crate's folder, and each sees the crate as a
//! dependent does, with its dev-dependencies besides.
//!
//! The command says how each test ended on standard output once it ends, in a line of text or in
//! the JSON format of [`json`]. It shows what a test wrote only when the test failed, so what the
//! test writes goes to a [`Kept`] first.
//!
//! [command-line spec]: https://github.com/jabbott-iii/Lunite/blob/main/docs/specs/cli.md#lunite-test-adr-0085

use std::cell::RefCell;
use std::env;
use std::ffi::{OsStr, OsString};
use std::fs;
use std::io::{self, ErrorKind, Write};
use std::path::{Path, PathBuf};
use std::rc::Rc;

use lunite::Error;

use crate::args::{Format, Script, StateOptions, Tests};
use crate::project::{self, Project};
use crate::run::{self, Failure, Outcome, Output, Source, Stop};
use crate::{Report, Status, json};

/// The folder that holds the tests, in a script crate's folder or in the current one.
const FOLDER: &str = "tests";

/// The most bytes of what a test wrote that its report shows, 16 KB: the last ones, which are the
/// closest to the failure. A test that writes without end would otherwise fill the memory, or the
/// context of a program that reads the report.
const SHOWN: usize = 16 * 1024;

/// A test: a script, and what its file holds.
#[derive(Debug)]
struct Test {
    /// The file's path, as the command line gives it, or as a person in the current folder writes
    /// it.
    path: PathBuf,
    source: Vec<u8>,
}

/// Runs `tests`, which the binary, named `program` on the command line, was asked to run in
/// `folder`, the current folder, and writes to `out` how each test ended, and in the text format,
/// how many passed and failed.
///
/// The report's status is [`Status::Success`] when every test passed, and [`Status::Failure`] when
/// one failed, or when the script crate can't be used. It is [`Status::Trouble`] when there is no
/// test to run, and when a file can't be read. The command reads every test before it runs the
/// first, so a path that names no file runs nothing.
///
/// # Errors
///
/// Returns the error of a write to `out` that fails, after which no more tests run.
pub(crate) fn run(
    program: &OsStr,
    tests: &Tests,
    folder: &Path,
    out: &mut impl Write,
) -> io::Result<Report> {
    let found = project::synced(folder, tests.cargo).and_then(|project| {
        let root = project.as_ref().map_or(folder, |project| &project.folder);
        find(&tests.paths, root, folder).map(|found| (project, found))
    });
    match found {
        Ok((project, found)) => {
            let init = env::var_os(run::INIT);
            run_all(
                program,
                found,
                tests,
                project.as_ref(),
                init.as_deref(),
                out,
            )
        }
        Err(report) => Ok(report),
    }
}

/// Runs each test of `found` in turn, those of the script crate `project` when it is given, as
/// `tests` asks, with `init` as the value of `LUNITE_INIT`, and reports them as [`run`] says.
///
/// # Errors
///
/// Returns the error of a write to `out` that fails, after which no more tests run.
fn run_all(
    program: &OsStr,
    found: Vec<Test>,
    tests: &Tests,
    project: Option<&Project>,
    init: Option<&OsStr>,
    out: &mut impl Write,
) -> io::Result<Report> {
    let mut passed = 0;
    let mut failed = 0;
    for Test { path, source } in found {
        let ended = match run_test(program, &path, source, tests, project, init) {
            Ok(ended) => ended,
            Err(report) => return Ok(report),
        };
        match ended {
            None => passed += 1,
            Some(_) => failed += 1,
        }
        out.write_all(&written(&path, tests.format, ended))?;
        // A test can take long, so what it came to shows as soon as it ends.
        out.flush()?;
    }
    if tests.format == Format::Text {
        writeln!(out, "{passed} passed, {failed} failed")?;
    }
    Ok(Report {
        status: if failed == 0 {
            Status::Success
        } else {
            Status::Failure
        },
        errors: String::new(),
    })
}

/// Reads the tests at `paths`, or without any, those directly in the `tests/` of `root`, in the
/// order of their paths, as a person in `from`, the current folder, sees them.
///
/// # Errors
///
/// Returns the report of a folder or a file that can't be read, or of a folder with no tests.
fn find(paths: &[PathBuf], root: &Path, from: &Path) -> Result<Vec<Test>, Report> {
    let mut paths = if paths.is_empty() {
        in_folder(root, from)?
    } else {
        paths.to_vec()
    };
    paths.sort_unstable();
    paths
        .into_iter()
        .map(|path| {
            run::read(&path)
                .map(|source| Test { path, source })
                .map_err(Report::trouble)
        })
        .collect()
}

/// Returns the path of each `.lit` file directly in the `tests/` of `root`, as `from` shows it, in
/// no order. The folders there hold what the tests share, and a link that leads to no file is no
/// test.
fn in_folder(root: &Path, from: &Path) -> Result<Vec<PathBuf>, Report> {
    let folder = root.join(FOLDER);
    let name = project::shown(from, &folder);
    let entries = fs::read_dir(&folder).and_then(|entries| {
        entries
            .map(|entry| entry.map(|entry| entry.path()))
            .collect::<io::Result<Vec<PathBuf>>>()
    });
    let entries = match entries {
        Ok(entries) => entries,
        Err(error) if error.kind() == ErrorKind::NotFound => Vec::new(),
        Err(error) => return Err(project::unreadable(&name, &error)),
    };
    let tests: Vec<PathBuf> = entries
        .into_iter()
        .filter(|path| path.extension().is_some_and(|end| end == "lit") && path.is_file())
        .map(|path| project::shown(from, &path))
        .collect();
    if tests.is_empty() {
        return Err(Report {
            status: Status::Trouble,
            ..Report::refused(
                format!("found no tests in '{}'", name.display()),
                Some("a test is a `.lit` file directly in that folder, or a path after `test`"),
            )
        });
    }
    Ok(tests)
}

/// Why a test failed, and what it wrote.
#[derive(Debug)]
struct Failed {
    failure: Failure,
    wrote: Vec<u8>,
}

/// Runs the test at `path`, whose file holds `source`, in a new state, as `lunite run` runs a
/// script, with `init` as the value of `LUNITE_INIT`, and returns why it failed, or `None` when it
/// passed. A test that ends itself with `os.exit` fails when the status isn't 0. When the file that
/// `init` names can't be read, no test can run, and it returns the report that says why.
fn run_test(
    program: &OsStr,
    path: &Path,
    source: Vec<u8>,
    tests: &Tests,
    project: Option<&Project>,
    init: Option<&OsStr>,
) -> Result<Option<Failed>, Report> {
    let (state, style) = run::seeded(tests.state, tests.format);
    let script = script(path, state, tests.format);
    let kept = Rc::new(RefCell::new(Kept::default()));
    let mut source = Some(source);
    let ended = run::execute_to(&Output::keeping(&kept), state, |lua, output| {
        project
            .map_or(Ok(()), |project| {
                lua.add_packages_for_tests(project.graph.clone(), project.package)
            })
            .map_err(Stop::Error)
            .and_then(|()| run::prepare(lua, output, program, &script, init))
            .and_then(|()| run::run_script(lua, path, None, run::mode(state.trust), &mut source))
    });
    let chunk = run::chunk_name(path);
    let source = source
        .as_deref()
        .map(|file| Source::script(path, &chunk, file));
    let failure = match run::outcome(ended, style, source) {
        Outcome::Finished => None,
        Outcome::Unreadable(errors) => return Err(Report::trouble(errors)),
        Outcome::Exit(status) => match Status::Exit(status).code() {
            0 => None,
            code => {
                let error = Error::runtime(format!("the test called os.exit with status {code}"));
                Some(run::failure(&error, style, None))
            }
        },
        Outcome::Failed(failure) => Some(failure),
    };
    Ok(failure.map(|failure| Failed {
        failure,
        wrote: kept.take().into_text(),
    }))
}

/// Returns the command line that the test at `path` sees in `arg`, as if it were the only test, so
/// that a test runs the same alone and among others.
fn script(path: &Path, state: StateOptions, format: Format) -> Script {
    Script {
        steps: Vec::new(),
        state,
        format,
        before: vec![OsString::from("test")],
        path: Some(path.to_owned()),
        args: Vec::new(),
    }
}

/// Returns what the command writes in `format` for the test at `path`, which passed, or failed as
/// `failed` says. In the text format, what the test wrote comes last, after a line that says so,
/// and ends with a line feed.
fn written(path: &Path, format: Format, failed: Option<Failed>) -> Vec<u8> {
    match (failed, format) {
        (None, Format::Text) => format!("ok {}\n", path.display()).into_bytes(),
        (None, Format::Json) => json::line(&json::test(path, None)).into_bytes(),
        (Some(Failed { failure, wrote }), _) => match failure {
            Failure::Text(error) => {
                let mut text = format!("FAILED {}\n{error}", path.display()).into_bytes();
                if !wrote.is_empty() {
                    text.extend_from_slice(b"output:\n");
                    text.extend_from_slice(&wrote);
                    if !wrote.ends_with(b"\n") {
                        text.push(b'\n');
                    }
                }
                text
            }
            Failure::Object(error) => {
                json::line(&json::test(path, Some((error, &wrote)))).into_bytes()
            }
        },
    }
}

/// The end of what a test wrote to standard output and standard error, in the order it wrote them.
/// It never holds more than three times [`SHOWN`] bytes, whatever the test writes.
#[derive(Debug, Default)]
pub(crate) struct Kept {
    /// The last bytes that the test wrote: all of them, or at least [`SHOWN`].
    end: Vec<u8>,
    /// How many bytes came before `end`.
    dropped: usize,
}

impl Kept {
    /// Adds `text`, which the test wrote after all the rest.
    pub(crate) fn add(&mut self, text: &[u8]) {
        for piece in text.chunks(SHOWN) {
            self.end.extend_from_slice(piece);
            // Waiting until there is twice as much as shows makes the time that all the moves take
            // proportional to what the test wrote.
            if self.end.len() > 2 * SHOWN {
                self.cut();
            }
        }
    }

    /// Drops every byte but the last [`SHOWN`].
    fn cut(&mut self) {
        let before = self.end.len().saturating_sub(SHOWN);
        self.end.drain(..before);
        self.dropped = self.dropped.saturating_add(before);
    }

    /// Returns the last [`SHOWN`] bytes that the test wrote, after a line that says how many came
    /// before them, or everything it wrote when that isn't more.
    fn into_text(mut self) -> Vec<u8> {
        self.cut();
        if self.dropped == 0 {
            return self.end;
        }
        let mut text = format!("... ({} bytes left out)\n", self.dropped).into_bytes();
        text.append(&mut self.end);
        text
    }
}

#[cfg(test)]
mod tests {
    use std::ffi::OsStr;
    use std::io::{self, ErrorKind};
    use std::path::PathBuf;

    use super::{Kept, SHOWN, Test, run_all};
    use crate::args::{CargoOptions, Format, StateOptions, Tests};
    use crate::{Report, Status};

    /// Runs one test that passes and one that fails, with what they come to written to `out`.
    fn run_two(mut out: &mut [u8]) -> io::Result<Report> {
        let test = |path: &str, source: &[u8]| Test {
            path: PathBuf::from(path),
            source: source.to_vec(),
        };
        let found = vec![test("a.lit", b""), test("b.lit", b"error('stop', 0)")];
        let tests = Tests {
            paths: Vec::new(),
            state: StateOptions::default(),
            format: Format::Text,
            cargo: CargoOptions::default(),
        };
        run_all(OsStr::new("lunite"), found, &tests, None, None, &mut out)
    }

    #[test]
    fn stops_at_the_first_write_that_fails() {
        let text = b"ok a.lit\nFAILED b.lit\nlunite: stop\n1 passed, 1 failed\n";
        let mut out = vec![0; text.len()];
        let report = run_two(&mut out).expect("the output has room");
        assert_eq!(report.status, Status::Failure);
        assert_eq!(out, text);
        // With less room, a write fails: that of a test's line, or that of the last line.
        for room in 0..text.len() {
            let mut out = vec![0; room];
            let error = run_two(&mut out).expect_err("the output is full");
            assert_eq!(error.kind(), ErrorKind::WriteZero, "{room} bytes");
            assert_eq!(out, text[..room], "{room} bytes");
        }
    }

    /// `len` bytes that differ from their neighbors, so that a cut in the wrong place shows.
    fn bytes(len: usize) -> Vec<u8> {
        (0..=250).cycle().take(len).collect()
    }

    /// What is kept of `text`, written in pieces of `piece` bytes.
    fn kept(text: &[u8], piece: usize) -> Vec<u8> {
        let mut kept = Kept::default();
        for piece in text.chunks(piece) {
            kept.add(piece);
            assert!(kept.end.len() <= 2 * SHOWN, "{} bytes", kept.end.len());
        }
        kept.into_text()
    }

    #[test]
    fn keeps_all_of_a_text_up_to_the_limit() {
        for len in [0, 1, SHOWN - 1, SHOWN] {
            for piece in [1, 100, SHOWN, 3 * SHOWN] {
                let text = bytes(len);
                assert_eq!(kept(&text, piece), text, "{len} in {piece}");
            }
        }
    }

    #[test]
    fn keeps_the_end_of_a_longer_text_however_it_was_written() {
        for len in [
            SHOWN + 1,
            2 * SHOWN,
            2 * SHOWN + 1,
            3 * SHOWN,
            10 * SHOWN + 7,
        ] {
            let text = bytes(len);
            let left_out = len - SHOWN;
            let mut expected = format!("... ({left_out} bytes left out)\n").into_bytes();
            expected.extend_from_slice(&text[left_out..]);
            for piece in [1, 100, SHOWN - 1, SHOWN, SHOWN + 1, 11 * SHOWN] {
                assert_eq!(kept(&text, piece), expected, "{len} in {piece}");
            }
        }
    }
}
