//! Runs the `lunite` binary the way a user would, and checks how it reads its command line:
//! the help, each usage error, a closed standard output, and that no argument list makes it
//! panic. `tests/parse.rs` and `tests/run.rs` check the `parse` and `run` commands themselves,
//! `tests/crates.rs` checks the commands that work on a script crate, and `tests/explain.rs` and
//! `tests/primer.rs` check the pages that `explain` and `primer` print.
//!
//! Every test starts its processes, and closes the reading end of a pipe, under one lock,
//! [`SPAWNING`], so that a pipe a test closes is closed in every process.

use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Output, Stdio};
use std::sync::{Mutex, MutexGuard, PoisonError};

use lunite_testkit::{Config, Source};

/// The help text the binary prints.
const USAGE: &str = "\
usage: lunite [options]
       lunite run [options] [<script> [args...]]
       lunite test [options] [<path>...]
       lunite parse [--tree] [--format <format>] <file>
       lunite new <path>
       lunite init
       lunite sync [--locked] [--offline]
       lunite explain <code>
       lunite primer
       lunite --help

Without a command, lunite starts a prompt when standard input is a terminal,
and otherwise runs standard input as a script.

commands:
  run <script>   run a Lunite script, which gets the arguments after it
  run            in a script crate, run its program, src/main.lit
  test           run each .lit file directly in tests/, or at each path, as a test
  parse <file>   report the syntax errors in a Lunite file
  new <path>     create a script crate, a Rust crate that holds Lunite modules
  init           make the current folder a script crate, keeping its files
  sync           update src/scripts.rs, the crate's list of its modules
  explain <code> print what a diagnostic code means, and how to fix the code
                 that gives it
  primer         print a page on how Lunite differs from Lua and from Python

options:
  -i             without a command, start the prompt whatever standard input is
  -e <code>      with run, run the code first; with -e, the script may be left out
  -l <mod>       with run, set the global mod to require('mod') first
  -l <g>=<mod>   with run, set the global g to require('mod') first
  -W             with run, turn warnings on
  --sandbox      with run or no command, give the code only the safe libraries,
                 under limits
  --seed <n>     with run, test, or no command, fix the order of a table's keys
                 and the numbers of math.random, so that a run can be repeated
  --memory <bytes>
                 with run, test, or no command, stop code that would hold more
                 memory
  --instructions <n>
                 with run, test, or no command, stop code that runs more
                 instructions in one call, such as the one that runs the script
  --format <format>
                 with run or parse, report errors as text, the default, or as
                 json, one object on a line of standard error for each error;
                 with test, report each test, on standard output
  --locked       with run, test, or sync, fail instead of changing Cargo.lock
                 or src/scripts.rs
  --offline      with run, test, or sync, keep Cargo off the network
  --tree         with parse, also print the file's lossless syntax tree
  -h, --help     print this help
";

/// An empty folder of the test's own.
fn folder(name: &str) -> PathBuf {
    let folder = Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join("cli")
        .join(name);
    if folder.exists() {
        fs::remove_dir_all(&folder).expect("the folder of an earlier run can be removed");
    }
    fs::create_dir_all(&folder).expect("the test's folder can be made");
    folder
}

/// A command that runs the binary with `args`, without the `LUNITE_INIT` of the environment
/// the tests run in.
fn lunite(args: &[&str]) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_lunite"));
    command
        .args(args)
        .env_remove("RUST_BACKTRACE")
        .env_remove("LUNITE_INIT");
    command
}

/// Held while a test starts a process, and while a test makes a pipe and closes its reading end.
///
/// On Unix, a child process holds a copy of every file descriptor of this process from the moment
/// it is forked until it starts its program, which closes the copies. The tests run on several
/// threads, so without this lock a child that one test is starting could hold the reading end of
/// a pipe that another test has just closed, and a write to that pipe would then succeed instead
/// of failing. `Command::spawn` returns only once the child has started its program, so holding
/// the lock until then is enough.
static SPAWNING: Mutex<()> = Mutex::new(());

/// Takes [`SPAWNING`]. It guards no data, so a test that panicked while holding it left nothing
/// broken, and its poisoning is ignored.
fn lock_spawning() -> MutexGuard<'static, ()> {
    SPAWNING.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Starts `command` while no other test starts a process or closes a pipe.
fn spawn(command: &mut Command) -> io::Result<Child> {
    let _spawning = lock_spawning();
    command.spawn()
}

/// Runs `command` as `Command::output` does, with no input and its output and errors captured.
fn output(command: &mut Command) -> io::Result<Output> {
    spawn(
        command
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped()),
    )?
    .wait_with_output()
}

fn run(command: &mut Command) -> Output {
    output(command).expect("the binary runs")
}

/// Runs `command` with no input, its errors captured, and its standard output a pipe whose
/// reading end is closed.
fn run_with_closed_output(command: &mut Command) -> Output {
    let child = {
        let _spawning = lock_spawning();
        let (reader, writer) = io::pipe().expect("a pipe can be made");
        drop(reader);
        command
            .stdin(Stdio::null())
            .stdout(writer)
            .stderr(Stdio::piped())
            .spawn()
    };
    child
        .expect("the binary runs")
        .wait_with_output()
        .expect("the binary runs")
}

fn stdout(output: &Output) -> &str {
    std::str::from_utf8(&output.stdout).expect("the output is UTF-8")
}

fn stderr(output: &Output) -> &str {
    std::str::from_utf8(&output.stderr).expect("the errors are UTF-8")
}

/// The error that a write to a pipe whose reading end is closed gives on this system.
fn closed_pipe_error() -> io::Error {
    let mut writer = {
        let _spawning = lock_spawning();
        let (reader, writer) = io::pipe().expect("a pipe can be made");
        drop(reader);
        writer
    };
    writer
        .write_all(b"x")
        .expect_err("a write to a closed pipe fails")
}

#[test]
fn runs_empty_standard_input_as_a_script_without_a_command() {
    // The binary's standard input is empty and isn't a terminal, so it runs as a script, which
    // does nothing; `tests/prompt.rs` tests the input that does something.
    let output = run(&mut lunite(&[]));
    assert_eq!(
        (stdout(&output), stderr(&output), output.status.code()),
        ("", "", Some(0))
    );
}

#[test]
fn prints_a_usage_error_and_the_help_for_an_argument_or_unknown_option_without_a_command() {
    for (args, error) in [
        (
            &["-i", "script.lit"][..],
            "unexpected argument 'script.lit': the prompt takes no file",
        ),
        (&["--sandbox", "-W"][..], "unknown option '-W'"),
        (&["-i", "--seed"][..], "option '--seed' needs an argument"),
        (
            &["--memory", "1 MB"][..],
            "option '--memory' needs a whole number from 0 to 18446744073709551615, not '1 MB'",
        ),
    ] {
        let output = run(&mut lunite(args));
        assert_eq!(
            (stdout(&output), stderr(&output), output.status.code()),
            ("", format!("lunite: {error}\n\n{USAGE}").as_str(), Some(2)),
            "{args:?}"
        );
    }
}

#[test]
fn prints_the_help_with_help() {
    for flag in ["--help", "-h"] {
        let output = run(&mut lunite(&[flag]));
        assert_eq!(stdout(&output), USAGE);
        assert_eq!(stderr(&output), "");
        assert_eq!(output.status.code(), Some(0));
    }
}

#[test]
fn prints_the_help_with_help_after_parse() {
    let output = run(&mut lunite(&["parse", "missing.lit", "--help"]));
    assert_eq!(stdout(&output), USAGE);
    assert_eq!(stderr(&output), "");
    assert_eq!(output.status.code(), Some(0));
}

#[test]
fn prints_the_help_with_help_before_the_script_of_run() {
    let output = run(&mut lunite(&["run", "-W", "--help", "missing.lit"]));
    assert_eq!(stdout(&output), USAGE);
    assert_eq!(stderr(&output), "");
    assert_eq!(output.status.code(), Some(0));
}

#[test]
fn rejects_an_unknown_command_with_status_2() {
    let output = run(&mut lunite(&["start", "script.lit"]));
    assert_eq!(stdout(&output), "");
    assert_eq!(
        stderr(&output),
        format!("lunite: unknown command 'start'\n\n{USAGE}")
    );
    assert_eq!(output.status.code(), Some(2));
}

#[test]
fn rejects_an_unknown_option_with_status_2() {
    let output = run(&mut lunite(&["parse", "--json", "script.lit"]));
    assert_eq!(stdout(&output), "");
    assert_eq!(
        stderr(&output),
        format!("lunite: unknown option '--json'\n\n{USAGE}")
    );
    assert_eq!(output.status.code(), Some(2));
}

#[test]
fn rejects_an_unknown_option_of_run_with_status_2() {
    let output = run(&mut lunite(&["run", "-w", "script.lit"]));
    assert_eq!(stdout(&output), "");
    assert_eq!(
        stderr(&output),
        format!("lunite: unknown option '-w'\n\n{USAGE}")
    );
    assert_eq!(output.status.code(), Some(2));
}

#[test]
fn rejects_run_without_a_script_with_status_2() {
    let output = run(&mut lunite(&["run", "-W", "--"]));
    assert_eq!(stdout(&output), "");
    assert_eq!(
        stderr(&output),
        format!("lunite: no script to run\n\n{USAGE}")
    );
    assert_eq!(output.status.code(), Some(2));
}

#[test]
fn rejects_e_and_l_without_an_argument_with_status_2() {
    for (args, option) in [
        (&["run", "-e"][..], "-e"),
        (&["run", "-e", "-W", "script.lit"], "-e"),
        (&["run", "-l", "--sandbox", "script.lit"], "-l"),
    ] {
        let output = run(&mut lunite(args));
        assert_eq!(stdout(&output), "", "{args:?}");
        assert_eq!(
            stderr(&output),
            format!("lunite: option '{option}' needs an argument\n\n{USAGE}"),
            "{args:?}"
        );
        assert_eq!(output.status.code(), Some(2), "{args:?}");
    }
}

#[test]
fn rejects_a_missing_or_malformed_number_of_run_with_status_2() {
    for option in ["--seed", "--memory", "--instructions"] {
        let output = run(&mut lunite(&["run", option]));
        assert_eq!(
            (stdout(&output), stderr(&output), output.status.code()),
            (
                "",
                format!("lunite: option '{option}' needs an argument\n\n{USAGE}").as_str(),
                Some(2)
            )
        );
        for number in ["", "-1", "1.5", "1e3", "x", "18446744073709551616"] {
            let output = run(&mut lunite(&["run", option, number, "script.lit"]));
            assert_eq!(
                (stdout(&output), stderr(&output), output.status.code()),
                (
                    "",
                    format!(
                        "lunite: option '{option}' needs a whole number from 0 to \
                         18446744073709551615, not '{number}'\n\n{USAGE}"
                    )
                    .as_str(),
                    Some(2)
                )
            );
        }
    }
}

#[test]
fn rejects_a_missing_or_unknown_format_with_status_2() {
    for command in ["run", "parse"] {
        for (args, error) in [
            (
                &[command, "--format"][..],
                "option '--format' needs an argument",
            ),
            (
                &[command, "--format", "xml", "script.lit"],
                "option '--format' needs 'text' or 'json', not 'xml'",
            ),
            // The usage error is text, whatever format an earlier option asked for.
            (
                &[command, "--format", "json", "--format", "", "script.lit"],
                "option '--format' needs 'text' or 'json', not ''",
            ),
        ] {
            let output = run(&mut lunite(args));
            assert_eq!(
                (stdout(&output), stderr(&output), output.status.code()),
                ("", format!("lunite: {error}\n\n{USAGE}").as_str(), Some(2)),
                "{args:?}"
            );
        }
    }
}

#[test]
fn rejects_explain_without_one_code_that_exists_with_status_2() {
    for (args, error) in [
        (&["explain"][..], "no code to explain"),
        (&["explain", "P0000"], "unknown code 'P0000'"),
        (&["explain", "P0029"], "unknown code 'P0029'"),
        (&["explain", "P00260"], "unknown code 'P00260'"),
        (&["explain", "P"], "unknown code 'P'"),
        (&["explain", "0026"], "unknown code '0026'"),
        (&["explain", ""], "unknown code ''"),
        (
            &["explain", "lua-not-equal"],
            "unknown code 'lua-not-equal'",
        ),
        (
            &["explain", "../codes/P0026"],
            "unknown code '../codes/P0026'",
        ),
        (&["explain", "é0026"], "unknown code 'é0026'"),
        (
            &["explain", "P0026", "P0027"],
            "unexpected argument 'P0027': explain prints the page of one code",
        ),
    ] {
        let output = run(&mut lunite(args));
        assert_eq!(
            (stdout(&output), stderr(&output), output.status.code()),
            ("", format!("lunite: {error}\n\n{USAGE}").as_str(), Some(2)),
            "{args:?}"
        );
    }
}

#[test]
fn rejects_an_argument_of_primer_with_status_2() {
    for (args, error) in [
        (
            &["primer", "lua"][..],
            "unexpected argument 'lua': primer prints one page",
        ),
        (
            &["primer", ""],
            "unexpected argument '': primer prints one page",
        ),
        (&["primer", "--lua"], "unknown option '--lua'"),
    ] {
        let output = run(&mut lunite(args));
        assert_eq!(
            (stdout(&output), stderr(&output), output.status.code()),
            ("", format!("lunite: {error}\n\n{USAGE}").as_str(), Some(2)),
            "{args:?}"
        );
    }
}

#[test]
fn rejects_parse_without_a_file_with_status_2() {
    let output = run(&mut lunite(&["parse", "--tree"]));
    assert_eq!(stdout(&output), "");
    assert_eq!(
        stderr(&output),
        format!("lunite: no file to parse\n\n{USAGE}")
    );
    assert_eq!(output.status.code(), Some(2));
}

#[test]
fn rejects_a_second_file_with_status_2() {
    let output = run(&mut lunite(&["parse", "a.lit", "b.lit"]));
    assert_eq!(stdout(&output), "");
    assert_eq!(
        stderr(&output),
        format!("lunite: unexpected argument 'b.lit': parse reads one file\n\n{USAGE}")
    );
    assert_eq!(output.status.code(), Some(2));
}

#[test]
fn reports_with_status_2_that_the_help_could_not_be_written() {
    let output = run_with_closed_output(&mut lunite(&["--help"]));
    assert_eq!(
        stderr(&output),
        format!("lunite: cannot write the output: {}\n", closed_pipe_error())
    );
    assert_eq!(output.status.code(), Some(2));
}

#[test]
fn stops_with_status_2_when_the_tree_cannot_be_written() {
    // The tree of a long file fills the binary's output buffer, so the write fails while the
    // tree is being written, not only when the buffer is flushed at the end.
    let folder = folder("closed-output");
    let path = folder.join("long.lit");
    fs::write(&path, "x = 1\n".repeat(1000)).expect("the file can be written");
    let output = run_with_closed_output(&mut lunite(&[
        "parse",
        "--tree",
        path.to_str().expect("UTF-8"),
    ]));
    assert_eq!(
        stderr(&output),
        format!("lunite: cannot write the output: {}\n", closed_pipe_error())
    );
    assert_eq!(output.status.code(), Some(2));
}

#[test]
fn stops_with_status_2_when_a_tests_line_cannot_be_written() {
    let folder = folder("closed-output-test");
    let first = folder.join("a.lit");
    fs::write(&first, "").expect("the file can be written");
    let second = folder.join("b.lit");
    fs::write(&second, "io.open(arg[0] + '.ran', 'w'):close()").expect("the file can be written");
    let output = run_with_closed_output(&mut lunite(&[
        "test",
        first.to_str().expect("UTF-8"),
        second.to_str().expect("UTF-8"),
    ]));
    assert_eq!(
        stderr(&output),
        format!("lunite: cannot write the output: {}\n", closed_pipe_error())
    );
    assert_eq!(output.status.code(), Some(2));
    // No more tests run when nothing can show what they come to.
    assert!(!folder.join("b.lit.ran").exists());
}

/// Writes a script crate in `folder`, the current folder of the property test's commands. Cargo
/// needs no network for it: its one dependency is in this repository.
fn write_crate(folder: &Path) {
    let package = Path::new(env!("CARGO_MANIFEST_DIR")).with_file_name("package");
    let manifest = format!(
        "\
[package]
name = \"game\"
version = \"0.1.0\"
edition = \"2024\"

[package.metadata.lunite]
exports = []

[dependencies]
lunite-package = {{ path = '{}' }}

# The folder is under Lunite's own workspace, which this table keeps it out of.
[workspace]
",
        package.display()
    );
    for inside in ["src", "tests"] {
        fs::create_dir_all(folder.join(inside)).expect("the folder can be made");
    }
    for (path, text) in [
        ("Cargo.toml", manifest.as_str()),
        ("src/lib.rs", "mod scripts;\n\npub use scripts::PACKAGE;\n"),
        ("src/init.lit", "return 'game'\n"),
        ("src/main.lit", "print((require('game')))\nwarn('x')\n"),
        ("tests/a.lit", "assert(require('game') == 'game')\n"),
        ("tests/b.lit", "print('b')\nassert(1 == 2)\n"),
    ] {
        fs::write(folder.join(path), text).expect("the file can be written");
    }
}

/// The pieces that the property test builds argument lists from: every command and option, and
/// files of each kind the `parse` and `run` commands meet.
fn pieces(folder: &Path) -> Vec<String> {
    let valid = folder.join("valid.lit");
    let broken = folder.join("broken.lit");
    let raising = folder.join("raising.lit");
    fs::write(&valid, "local x = 1\nprint(x)\nwarn('x')\n").expect("the file can be written");
    fs::write(&broken, "if x\nprint(x ~= 1\n").expect("the file can be written");
    fs::write(&raising, "print(arg[1], ...)\nerror('stop')\n").expect("the file can be written");
    let path = |path: &Path| {
        path.to_str()
            .expect("the test's paths are UTF-8")
            .to_owned()
    };
    vec![
        String::from("parse"),
        String::from("--tree"),
        String::from("--help"),
        String::from("-h"),
        String::from("--"),
        String::from("-"),
        String::from("-x"),
        String::from("--tree=1"),
        String::new(),
        String::from("run"),
        String::from("test"),
        String::from("-W"),
        String::from("-e"),
        String::from("-l"),
        String::from("--sandbox"),
        String::from("-i"),
        String::from("--seed"),
        String::from("--memory"),
        String::from("--instructions"),
        String::from("1000"),
        String::from("--format"),
        String::from("json"),
        String::from("text"),
        String::from("new"),
        String::from("init"),
        String::from("sync"),
        String::from("explain"),
        String::from("P0026"),
        String::from("primer"),
        String::from("--locked"),
        String::from("--offline"),
        path(&valid),
        path(&broken),
        path(&raising),
        path(folder),
        path(&folder.join("missing.lit")),
    ]
}

#[test]
fn exits_with_a_status_from_the_table_for_every_argument_list() {
    // Invariants 1 and 2 of the command-line spec: every command exits with 0, 1, or 2, and no
    // argument list makes the binary panic, which would exit with 101. The commands run in a
    // script crate, where `new` may leave crates of its own.
    let folder = folder("argument-lists");
    let game = folder.join("game");
    write_crate(&game);
    let pieces = pieces(&folder);
    let count = u64::try_from(pieces.len()).expect("the count fits");
    Config::default().assert(
        |source: &mut Source| {
            let len = source.below(6);
            (0..len)
                .map(|_| {
                    let piece = usize::try_from(source.below(count)).expect("the index fits");
                    pieces[piece].clone()
                })
                .collect::<Vec<String>>()
        },
        |args: &Vec<String>| {
            let output = output(
                Command::new(env!("CARGO_BIN_EXE_lunite"))
                    .args(args)
                    .current_dir(&game)
                    .env("CARGO_HOME", folder.join("home"))
                    .env("CARGO_NET_OFFLINE", "true")
                    .env_remove("LUNITE_INIT"),
            )
            .map_err(|error| format!("the binary didn't run: {error}"))?;
            match output.status.code() {
                Some(0..=2) if !stderr(&output).contains("panicked") => Ok(()),
                status => Err(format!(
                    "exited with {status:?}: {}",
                    String::from_utf8_lossy(&output.stderr)
                )),
            }
        },
    );
}
