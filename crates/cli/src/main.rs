//! `lunite-cli` builds `lunite`, the command that runs Lunite scripts, and will check,
//! lint, format, and scan them and start the editor servers, as the [command-line spec] describes.
//! Its commands so far are `lunite run`, which runs a script as PUC-Rio's `lua` runs one, or the
//! program of a script crate, a Rust crate that also holds Lunite modules; `lunite test`, which
//! runs each script in `tests/` as a test; `lunite new`, `init`, and `sync`, which make a script
//! crate and keep its list of modules up to date; `lunite parse`,
//! which reports the syntax errors of a file and prints its lossless tree; `lunite explain`, which
//! prints the page of a diagnostic code; `lunite primer`, which prints a page on how Lunite differs
//! from Lua and from Python; and `lunite` with no command, which starts an interactive prompt. The
//! [roadmap] adds each later command with its milestone.
//!
//! It reads its own arguments, with no third-party parser (ADR-0002, which rules out third-party
//! code), and it is the only Lunite crate that writes to standard output and standard error, or
//! starts another program: `cargo`, to list the crates that a script crate depends on. Running a
//! script is the embedding API's, `lunite`, parsing is `lunite-syntax`'s, the graph of a project's
//! crates is `lunite-package`'s, and reading and editing a `Cargo.toml` is `lunite-toml`'s.
//!
//! # The parts
//!
//! - [`args`] reads the command line into a command, or into the usage error that says what is
//!   wrong with it, and holds the help text.
//! - [`run`] runs `lunite run`.
//! - [`test`] runs `lunite test`.
//! - [`project`] finds the script crate that a command works on, asks Cargo for its dependencies,
//!   and runs `lunite sync` and `lunite run` without a script.
//! - [`create`] runs `lunite new` and `lunite init`.
//! - [`prompt`] runs `lunite` without a command: the interactive prompt, or standard input as a
//!   script.
//! - [`parse`] runs `lunite parse`.
//! - [`explain`] runs `lunite explain`, and holds the pages of the diagnostic codes.
//! - [`primer`] runs `lunite primer`, and holds its page.
//! - [`text`] writes a diagnostic, and what follows a runtime error's message, in the text format,
//!   for people.
//! - [`json`] writes a diagnostic, and an error that stopped a script, in the JSON format, for
//!   programs.
//! - [`tree`] writes the lossless tree, one line for each node, token, and piece of trivia.
//!
//! # Output and exit status
//!
//! The command's output, such as the help text, the tree, and what a script prints, goes to
//! standard output. The diagnostics, a usage error with the help text after it, and every other
//! error go to standard error, after the command's output; a script's warnings go there as it
//! warns, and Cargo's messages as Cargo writes them. The binary exits with a [`Status`]: 0 for
//! success, 1 when a diagnostic is an error, a script raised one, a test failed, or a command on a
//! script crate was refused or Cargo failed, 2 for a usage error, a file that couldn't be read, no
//! test to run, or a file or output that couldn't be written, and the low 8 bits of the status that
//! a script gave `os.exit`.
//!
//! [command-line spec]: https://github.com/jabbott-iii/Lunite/blob/main/docs/specs/cli.md
//! [roadmap]: https://github.com/jabbott-iii/Lunite/blob/main/docs/roadmap.md

mod args;
mod create;
mod explain;
mod json;
mod parse;
mod primer;
mod project;
mod prompt;
mod run;
#[cfg(test)]
mod scratch;
mod test;
mod text;
mod tree;

use std::env;
use std::ffi::{OsStr, OsString};
use std::fmt;
use std::io::{self, BufWriter, IsTerminal, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use crate::args::{Command, CrateCommand, USAGE, Usage};

fn main() -> ExitCode {
    let mut args = env::args_os();
    let program = args.next().unwrap_or_default();
    let args: Vec<OsString> = args.collect();
    let mut out = BufWriter::new(io::stdout().lock());
    let status = run(&program, &args, &mut out, &mut io::stderr().lock());
    // `run` has flushed `out`, and the return from `main` flushes standard output's own buffer.
    // Returning, rather than calling `process::exit`, ends the binary through the C runtime's
    // `exit`, which runs the functions registered with `atexit`, such as the one that writes the
    // profile of a coverage build. On Windows, `process::exit` calls `ExitProcess`, which runs
    // none of them.
    ExitCode::from(status.code())
}

/// The status the binary exits with, as the [command-line spec's table] gives them.
///
/// [command-line spec's table]: https://github.com/jabbott-iii/Lunite/blob/main/docs/specs/cli.md#exit-status
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Status {
    /// 0: the command did what it was asked, and found no error in the source.
    Success,
    /// 1: a diagnostic is an error, a script raised one, a test failed, or a command on a script
    /// crate was refused or Cargo failed.
    Failure,
    /// 2: a usage error, a file that couldn't be read, no test to run, or a file or output that
    /// couldn't be written.
    Trouble,
    /// The status a script gave `os.exit`, of which the binary passes on the low 8 bits on every
    /// system, as Unix keeps of C's `exit`'s (ADR-0078).
    Exit(i32),
}

impl Status {
    /// Returns the number the binary exits with: for [`Status::Exit`], the low 8 bits of the
    /// script's status, as Unix keeps them, so that -1 gives 255 and 263 gives 7. Rust's
    /// `ExitCode` holds only these 8 bits on Windows too (ADR-0078).
    const fn code(self) -> u8 {
        match self {
            Self::Success => 0,
            Self::Failure => 1,
            Self::Trouble => 2,
            Self::Exit(status) => {
                let [low, ..] = status.to_le_bytes();
                low
            }
        }
    }
}

/// What a command reports once it has written its output: the status, and the text for
/// standard error.
#[derive(Debug, PartialEq, Eq)]
struct Report {
    /// The status the binary exits with.
    status: Status,
    /// The text for standard error, such as the diagnostics: each line ends with a line break.
    errors: String,
}

impl Report {
    /// Returns a report of [`Status::Success`] with nothing to say.
    fn success() -> Self {
        Self {
            status: Status::Success,
            errors: String::new(),
        }
    }

    /// Returns a report of [`Status::Trouble`] with `errors`.
    fn trouble(errors: String) -> Self {
        Self {
            status: Status::Trouble,
            errors,
        }
    }

    /// Returns a report of [`Status::Trouble`] that says what is wrong with the command line, with
    /// the help text after it.
    fn usage(usage: &Usage) -> Self {
        Self::trouble(format!("lunite: {usage}\n\n{USAGE}"))
    }

    /// Returns a report of [`Status::Failure`] that says why a command did nothing, with `hint`,
    /// which says what to do instead, on a line of its own.
    fn refused(message: impl fmt::Display, hint: Option<&str>) -> Self {
        let hint: Vec<String> = hint.map(str::to_owned).into_iter().collect();
        let details = text::render_details(Path::new(""), b"", None, &hint);
        Self {
            status: Status::Failure,
            errors: format!("lunite: {message}\n{details}"),
        }
    }
}

/// Runs the command that `args` ask for, the arguments after `program`, the program's name as the
/// command line gives it, with `out` as standard output and `err` as standard error, and returns
/// the status to exit with.
///
/// It flushes `out` before it writes the report to `err`. When a write to `out` or `err` fails,
/// it tries to say so on `err`, and returns [`Status::Trouble`]. A script that `run` or the prompt
/// runs writes to the process's standard output and standard error themselves, as [`run::run`]
/// says, and a write to standard output that fails ends the command as one to `out` does.
fn run(program: &OsStr, args: &[OsString], out: &mut impl Write, err: &mut impl Write) -> Status {
    let reported = command(program, args, out)
        .and_then(|report| out.flush().map(|()| report))
        .and_then(|report| {
            err.write_all(report.errors.as_bytes())
                .map(|()| report.status)
        });
    match reported {
        Ok(status) => status,
        Err(error) => {
            // Standard error is the last place to report a failure, so a failure to write this
            // there too goes unreported, and the status alone tells of it.
            let _ = writeln!(err, "lunite: cannot write the output: {error}");
            Status::Trouble
        }
    }
}

/// Runs the command that `args` ask for, writing its output to `out`.
///
/// # Errors
///
/// Returns the error of the first write to `out` that fails, or to standard output by a script
/// that `run` or the prompt runs.
fn command(program: &OsStr, args: &[OsString], out: &mut impl Write) -> io::Result<Report> {
    match args::parse(args) {
        Ok(Command::Help) => {
            out.write_all(USAGE.as_bytes())?;
            Ok(Report::success())
        }
        Ok(Command::Run(script)) => run::run(program, &script),
        Ok(Command::Prompt(prompt)) => prompt::run(program, &prompt, io::stdin().is_terminal()),
        Ok(Command::Parse { path, tree, format }) => parse::run(&path, tree, format, out),
        Ok(Command::Crate(command)) => current_folder(env::current_dir())
            .map_or_else(Ok, |folder| in_folder(program, command, &folder, out)),
        Ok(Command::Explain(code)) => explain::run(&code, out),
        Ok(Command::Primer) => primer::run(out),
        Err(usage) => Ok(Report::usage(&usage)),
    }
}

/// Runs `command`, which `folder`, the current folder, decides, writing its output to `out`.
///
/// # Errors
///
/// Returns the errors that [`command`] returns.
fn in_folder(
    program: &OsStr,
    command: CrateCommand,
    folder: &Path,
    out: &mut impl Write,
) -> io::Result<Report> {
    match command {
        CrateCommand::Run { script, cargo } => project::run(program, script, folder, cargo),
        CrateCommand::Test(tests) => test::run(program, &tests, folder, out),
        CrateCommand::New(path) => create::new(&path, folder, out),
        CrateCommand::Init => create::init(folder, out),
        CrateCommand::Sync(cargo) => project::sync(folder, cargo, out),
    }
}

/// Returns the current folder, or a report of why the system doesn't give it, such as that another
/// program removed it.
fn current_folder(folder: io::Result<PathBuf>) -> Result<PathBuf, Report> {
    folder.map_err(|error| {
        Report::trouble(format!("lunite: cannot find the current folder: {error}\n"))
    })
}

#[cfg(test)]
mod tests {
    use std::ffi::{OsStr, OsString};
    use std::io;
    use std::path::PathBuf;

    use super::{Report, Status, current_folder, run};
    use crate::args::USAGE;

    /// Runs `args` with standard output and standard error in memory, and returns the status,
    /// what went to standard output, and what went to standard error.
    fn run_args(args: &[&str]) -> (Status, String, String) {
        let args: Vec<OsString> = args.iter().map(OsString::from).collect();
        let mut out = Vec::new();
        let mut err = Vec::new();
        let status = run(OsStr::new("lunite"), &args, &mut out, &mut err);
        (
            status,
            String::from_utf8(out).unwrap(),
            String::from_utf8(err).unwrap(),
        )
    }

    #[test]
    fn gives_each_status_its_number() {
        assert_eq!(Status::Success.code(), 0);
        assert_eq!(Status::Failure.code(), 1);
        assert_eq!(Status::Trouble.code(), 2);
    }

    #[test]
    fn keeps_the_low_8_bits_of_the_status_of_os_exit() {
        let codes = [0, 3, 255, 256, 256 + 7, -1, -256, i32::MAX, i32::MIN]
            .map(|status| Status::Exit(status).code());
        assert_eq!(codes, [0, 3, 255, 0, 7, 255, 0, 255, 0]);
    }

    #[test]
    fn prints_the_help_to_standard_output() {
        assert_eq!(
            run_args(&["--help"]),
            (Status::Success, USAGE.to_owned(), String::new())
        );
    }

    #[test]
    fn prints_a_usage_error_and_the_help_to_standard_error() {
        assert_eq!(
            run_args(&["run"]),
            (
                Status::Trouble,
                String::new(),
                format!("lunite: no script to run\n\n{USAGE}")
            )
        );
    }

    #[test]
    fn says_why_there_is_no_current_folder() {
        assert_eq!(
            current_folder(Ok(PathBuf::from("game"))),
            Ok(PathBuf::from("game"))
        );
        assert_eq!(
            current_folder(Err(io::Error::other("it was removed"))),
            Err(Report::trouble(
                "lunite: cannot find the current folder: it was removed\n".into()
            ))
        );
    }

    #[test]
    fn reports_on_standard_error_that_standard_output_failed() {
        // A full buffer takes no byte, so every write to it fails.
        let mut full: &mut [u8] = &mut [];
        let mut err = Vec::new();
        let status = run(
            OsStr::new("lunite"),
            &[OsString::from("--help")],
            &mut full,
            &mut err,
        );
        assert_eq!(status, Status::Trouble);
        assert_eq!(
            String::from_utf8(err).unwrap(),
            "lunite: cannot write the output: failed to write whole buffer\n"
        );
    }

    #[test]
    fn returns_trouble_when_standard_error_fails_too() {
        let mut out = Vec::new();
        let mut buffer = [0; 8];
        let mut err: &mut [u8] = &mut buffer;
        let status = run(
            OsStr::new("lunite"),
            &[OsString::from("start")],
            &mut out,
            &mut err,
        );
        assert_eq!(status, Status::Trouble);
        assert_eq!(out, b"");
        // The usage error fills the buffer, and the report that the write failed finds no room.
        assert_eq!(&buffer, b"lunite: ");
    }
}
