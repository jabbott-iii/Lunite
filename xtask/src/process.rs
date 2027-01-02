//! Runs the programs that the tasks drive, such as Cargo and the LLVM tools, and turns a program
//! that couldn't start, or that failed, into an [`Error`].

use std::io;
use std::process::{Child, Command, ExitStatus};

use crate::error::Error;

/// Runs `command` to completion and returns what it wrote to its standard output.
///
/// `program` names the command in an error. Its standard error is captured and dropped unless the
/// caller sets it, so each caller that runs a program for the user sets it to
/// [`Stdio::inherit`](std::process::Stdio::inherit), and the program's own messages reach the
/// terminal.
///
/// # Errors
///
/// Returns [`Error::Start`] when the program can't start, and [`Error::Failed`] when it exits with
/// a status other than success.
pub(crate) fn capture(program: &'static str, command: &mut Command) -> Result<Vec<u8>, Error> {
    let output = command
        .output()
        .map_err(|source| Error::Start { program, source })?;
    if output.status.success() {
        Ok(output.stdout)
    } else {
        Err(Error::Failed {
            program,
            status: output.status,
        })
    }
}

/// Runs `command` to completion, with its output where the caller sent it, and returns whether it
/// exited with success. `program` names the command in an error.
///
/// # Errors
///
/// Returns [`Error::Start`] when the program can't start.
pub(crate) fn succeeds(program: &'static str, command: &mut Command) -> Result<bool, Error> {
    command
        .status()
        .map(|status| status.success())
        .map_err(|source| Error::Start { program, source })
}

/// Runs `commands` at the same time, with their output where the caller sent it, and waits for them
/// all. `program` names them in an error.
///
/// # Errors
///
/// Returns [`Error::Start`] when one of them can't start, and [`Error::Failed`] when one exits with
/// a status other than success.
pub(crate) fn run_together(program: &'static str, commands: &mut [Command]) -> Result<(), Error> {
    commands
        .iter_mut()
        .map(Command::spawn)
        .collect::<io::Result<Vec<Child>>>()
        .and_then(|children| {
            children
                .into_iter()
                .map(|mut child| child.wait())
                .collect::<io::Result<Vec<ExitStatus>>>()
        })
        .map_err(|source| Error::Start { program, source })
        .and_then(
            |statuses| match statuses.into_iter().find(|status| !status.success()) {
                Some(status) => Err(Error::Failed { program, status }),
                None => Ok(()),
            },
        )
}

#[cfg(test)]
mod tests {
    use std::env;
    use std::io;
    use std::process::{Command, Stdio};

    use super::{capture, run_together, succeeds};
    use crate::error::Error;

    #[test]
    fn returns_what_the_program_printed() {
        let expected = Command::new("rustc").arg("--version").output().unwrap();
        let output = capture("rustc", Command::new("rustc").arg("--version")).unwrap();
        assert_eq!(output, expected.stdout);
    }

    #[test]
    fn fails_when_the_program_cannot_start() {
        let missing = env::temp_dir().join("lunite-xtask-no-such-program");
        let error = capture("missing", &mut Command::new(missing)).unwrap_err();
        assert!(matches!(
            error,
            Error::Start { program: "missing", source } if source.kind() == io::ErrorKind::NotFound
        ));
    }

    #[test]
    fn fails_when_the_program_exits_with_a_failure_status() {
        let error = capture(
            "rustc",
            Command::new("rustc")
                .arg("--no-such-option")
                .stderr(Stdio::null()),
        )
        .unwrap_err();
        assert!(matches!(
            error,
            Error::Failed { program: "rustc", status } if status.code() == Some(1)
        ));
    }

    #[test]
    fn says_whether_the_program_succeeded() {
        let quiet = || {
            let mut command = Command::new("rustc");
            command.stdout(Stdio::null()).stderr(Stdio::null());
            command
        };
        assert!(succeeds("rustc", quiet().arg("--version")).unwrap());
        assert!(!succeeds("rustc", quiet().arg("--no-such-option")).unwrap());
        let missing = env::temp_dir().join("lunite-xtask-no-such-program");
        let error = succeeds("missing", &mut Command::new(missing)).unwrap_err();
        assert!(matches!(
            error,
            Error::Start { program: "missing", source } if source.kind() == io::ErrorKind::NotFound
        ));
    }

    #[test]
    fn runs_programs_together_and_fails_when_one_fails_or_cannot_start() {
        let quiet = |argument: &str| {
            let mut command = Command::new("rustc");
            command
                .arg(argument)
                .stdout(Stdio::null())
                .stderr(Stdio::null());
            command
        };
        let mut good = [quiet("--version"), quiet("--version")];
        assert!(run_together("rustc", &mut good).is_ok());
        let mut one_fails = [quiet("--version"), quiet("--no-such-option")];
        assert!(matches!(
            run_together("rustc", &mut one_fails),
            Err(Error::Failed { program: "rustc", status }) if status.code() == Some(1)
        ));
        let missing = env::temp_dir().join("lunite-xtask-no-such-program");
        let mut one_is_missing = [quiet("--version"), Command::new(missing)];
        assert!(matches!(
            run_together("missing", &mut one_is_missing),
            Err(Error::Start { program: "missing", source })
                if source.kind() == io::ErrorKind::NotFound
        ));
    }
}
