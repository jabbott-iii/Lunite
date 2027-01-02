//! Runs `cargo xtask bench` in small workspaces that each test writes, with stand-ins for `lunite`,
//! PUC-Rio Lua, and `perf`, and checks what it reports. Each workspace is in a folder of its own
//! under the target folder, so a test never builds or runs Lunite itself.
//!
//! The stand-ins are Rust programs that accept only the arguments that the task passes, and fail on
//! any others. Cargo builds the one for `lunite` in each workspace, as the task asks it to, and the
//! first test to need the other two compiles them with `rustc`.
//!
//! - The one for both interpreters reads a benchmark as a list of lines: `sleep` has it wait for a
//!   number of milliseconds, `print` has it print a text, `peak` gives its peak memory in KB,
//!   `fail` has it fail with a message, and `stop` has it fail only under the limits that a state
//!   has by default. It adds the name of each benchmark that it runs, and `lunite`'s hash seed, to
//!   the file `runs.txt`.
//! - The one for `perf` runs the program to record, and saves the file beside the benchmark whose
//!   name ends in `.samples` as the recording. It then prints that file as the samples, or fails
//!   when the file holds `fail`.

use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::OnceLock;

/// The source of the stand-in for `lunite` and for PUC-Rio Lua.
const INTERPRETER: &str = r#"
use std::io::Write;
use std::{env, fs, process, thread, time::Duration};

const STATUS: &str = "print(io.open('/proc/self/status'):read('a'))";

fn main() {
    // Only the program that `perf` records is built for it.
    let profiled = option_env!("CARGO_PROFILE_RELEASE_DEBUG") == Some("line-tables-only")
        && option_env!("RUSTFLAGS") == Some("-C force-frame-pointers=yes")
        && option_env!("CARGO_ENCODED_RUSTFLAGS").is_none();
    assert_eq!(profiled, env::var_os("FAKE_PERF").is_some(), "the build that runs");

    let args: Vec<String> = env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let (name, seed, args) = match args.as_slice() {
        ["run", "--seed", seed, args @ ..] => ("lunite", *seed, args),
        ["-E", "-v"] => return println!("{}", env::var("FAKE_LUA_VERSION").expect("a version")),
        ["-E", args @ ..] => ("lua", "", args),
        _ => panic!("unexpected arguments {args:?}"),
    };
    assert!(name == "lua" || !cfg!(debug_assertions), "a build in the release profile");
    assert_eq!(env::var_os("LUNITE_INIT"), None, "code to run before the script");
    let (script, says_its_peak, limited) = match args {
        [script] => (*script, false, false),
        ["-e", chunk, "-e", STATUS] => {
            let script = chunk.strip_prefix("dofile('").and_then(|rest| rest.strip_suffix("')"));
            (script.expect("a chunk that runs the script"), true, false)
        }
        ["--memory", "268435456", "--instructions", "1000000000", script] => (*script, false, true),
        _ => panic!("unexpected arguments {args:?}"),
    };
    let runs = env::var_os("FAKE_RUNS").expect("the file for the names");
    let runs = fs::OpenOptions::new().append(true).create(true).open(runs);
    let mut runs = runs.expect("the file opens");
    writeln!(runs, "{}", format!("{script} {seed}").trim_end()).expect("the name can be written");
    for line in fs::read_to_string(script).expect("the script can be read").lines() {
        match line.split_once(' ').expect("a word and its value") {
            ("sleep", ms) => thread::sleep(Duration::from_millis(ms.parse().expect("a number"))),
            ("print", text) => println!("{text}"),
            ("peak", peak) if says_its_peak => println!("VmPeak:\t 9999 kB\nVmHWM:\t {peak} kB"),
            ("peak", _) => {}
            ("stop", _) if !limited => {}
            ("stop" | "fail", message) => {
                eprintln!("{name}: {message}\nstack traceback:");
                process::exit(1);
            }
            _ => panic!("unexpected line `{line}`"),
        }
    }
}
"#;

/// The source of the stand-in for `perf`.
const PERF: &str = r#"
use std::io::{self, Write};
use std::path::Path;
use std::{env, fs, process};

fn main() {
    let args: Vec<String> = env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    match args.as_slice() {
        [
            "record", "--quiet", "--no-buildid-cache", "--all-user", "--user-callchains",
            "--call-graph", "fp", "--freq", "4000", "--output", data, "--", program, args @ ..,
        ] => {
            let status = process::Command::new(program)
                .args(args)
                .env("FAKE_PERF", "1")
                .status()
                .expect("the program to record starts");
            let script = Path::new(args.last().expect("the program runs a script"));
            fs::copy(script.with_extension("samples"), data).expect("the recording can be saved");
            process::exit(status.code().expect("the program exits"));
        }
        ["script", "--fields", "time,ip,sym", "--ns", "--input", data] => {
            let samples = fs::read(data).expect("the recording can be read");
            if samples == b"fail" {
                eprintln!("fake perf: a broken recording");
                process::exit(1);
            }
            io::stdout().write_all(&samples).expect("the samples can be printed");
        }
        _ => panic!("unexpected arguments {args:?}"),
    }
}
"#;

/// The version line that PUC-Rio Lua 5.5.1 prints.
const LUA_5_5_1: &str = "Lua 5.5.1  Copyright (C) 1994-2026 Lua.org, PUC-Rio";

/// How the task tells the user to fix an interpreter it can't use.
const INSTALL_LUA: &str = "install PUC-Rio Lua 5.5.1, or set `LUNITE_PUC_LUA` to its path";

/// The folder of the stand-ins for `lua` and `perf`, compiled once for all the tests.
fn stand_ins() -> &'static Path {
    static FOLDER: OnceLock<PathBuf> = OnceLock::new();
    FOLDER.get_or_init(|| {
        let folder = Path::new(env!("CARGO_TARGET_TMPDIR"))
            .join("bench")
            .join("bin");
        fs::create_dir_all(&folder).expect("the stand-ins' folder can be made");
        for (name, text) in [("lua", INTERPRETER), ("perf", PERF)] {
            let source = folder.join(name).with_extension("rs");
            fs::write(&source, text).expect("the stand-in's source can be written");
            let status = Command::new("rustc")
                .args(["--edition", "2024", "-o"])
                .arg(folder.join(format!("{name}{}", env::consts::EXE_SUFFIX)))
                .arg(&source)
                .status()
                .expect("`rustc` runs");
            assert!(status.success(), "the stand-in for `{name}` compiles");
        }
        folder
    })
}

/// Writes samples as `perf script` prints them: 1 ms apart, each with the functions on its stack,
/// from the innermost out.
fn samples(stacks: &[&[&str]]) -> String {
    let mut text = String::new();
    for (number, stack) in stacks.iter().enumerate() {
        text.push_str(&format!("5000.{number:03}000000: \n"));
        for function in *stack {
            text.push_str(&format!("\t    55d0c0a1b2c3 {function}\n"));
        }
        text.push('\n');
    }
    text
}

/// A workspace that a test writes into a folder of its own.
struct Workspace {
    dir: PathBuf,
}

impl Workspace {
    /// Makes a workspace named `name` that holds the stand-in for `lunite` and no benchmarks.
    fn new(name: &str) -> Workspace {
        let dir = Path::new(env!("CARGO_TARGET_TMPDIR"))
            .join("bench")
            .join(name);
        if dir.exists() {
            fs::remove_dir_all(&dir).expect("the folder of an earlier run can be removed");
        }
        let workspace = Workspace { dir };
        workspace.write(
            "Cargo.toml",
            "[workspace]\nresolver = \"3\"\nmembers = [\"cli\"]\n",
        );
        workspace.write(
            "Cargo.lock",
            "version = 4\n\n[[package]]\nname = \"lunite-cli\"\nversion = \"0.0.0\"\n",
        );
        workspace.write(
            "cli/Cargo.toml",
            "[package]\nname = \"lunite-cli\"\nversion = \"0.0.0\"\nedition = \"2024\"\n\n\
             [[bin]]\nname = \"lunite\"\npath = \"main.rs\"\n",
        );
        workspace.write("cli/main.rs", INTERPRETER);
        workspace
    }

    /// Makes a workspace named `name` with two benchmarks. `a` takes at least 20 ms in `lunite`,
    /// and a fifth of its samples are in reference counting. Half of those of `b` are in a loop
    /// collection of 2 ms, and the default limits stop it.
    fn with_benchmarks(name: &str) -> Workspace {
        let workspace = Workspace::new(name);
        let main: &[&str] = &["<lunite_vm::vm::Vm>::run_quickly", "main"];
        let counting: &[&str] = &["increment (inlined)", "retain (inlined)", "main"];
        let collecting: &[&str] = &["collect_loops (inlined)", "main"];
        for (path, text) in [
            ("a.lit", "sleep 20\nprint 1\npeak 3072\n"),
            ("a.samples", &samples(&[main, counting, main, main, main])),
            ("reference/a.lua", "print 1\npeak 2048\n"),
            ("b.lit", "stop too much memory\nprint 2\npeak 8192\n"),
            ("b.samples", &samples(&[main, collecting, collecting, main])),
            ("reference/b.lua", "print 2\npeak 1024\n"),
            ("notes.txt", "not a benchmark\n"),
        ] {
            workspace.write(&format!("benches/lua/{path}"), text);
        }
        workspace
    }

    fn write(&self, path: &str, text: impl AsRef<[u8]>) {
        let path = self.dir.join(path);
        fs::create_dir_all(path.parent().expect("a file is in a folder"))
            .expect("the file's folder can be made");
        fs::write(path, text).expect("the file can be written");
    }

    /// The folder of the benchmarks, as the task names it in its errors.
    fn benchmarks(&self) -> PathBuf {
        self.dir.join("benches/lua")
    }

    /// The folder of the recordings, as the task names it in its errors.
    fn recordings(&self) -> PathBuf {
        self.dir.join("target").join("bench").join("profiles")
    }

    /// A `cargo xtask bench` command, run in this workspace with the stand-ins first on the `PATH`.
    /// It finds Cargo and Lua there too.
    fn bench(&self) -> Command {
        let path = env::var_os("PATH").unwrap_or_default();
        let folders = std::iter::once(stand_ins().to_owned()).chain(env::split_paths(&path));
        let mut command = Command::new(env!("CARGO_BIN_EXE_xtask"));
        command
            .arg("bench")
            .current_dir(&self.dir)
            .env(
                "PATH",
                env::join_paths(folders).expect("the folders join into a `PATH`"),
            )
            .env("CARGO_TARGET_DIR", self.dir.join("target"))
            // No flags, which Cargo would take instead of those in `RUSTFLAGS`.
            .env("CARGO_ENCODED_RUSTFLAGS", "")
            .env("FAKE_LUA_VERSION", LUA_5_5_1)
            .env("FAKE_RUNS", self.dir.join("runs.txt"))
            .env("LUNITE_INIT", "error('a benchmark runs without this')")
            .env_remove("LUNITE_PUC_LUA")
            .env_remove("CARGO")
            .env_remove("RUSTC");
        command
    }
}

fn run(command: &mut Command) -> Output {
    command.output().expect("`cargo xtask` runs")
}

/// How Rust prints the exit status `code`.
fn status(code: i32) -> String {
    format!(
        "exit {}: {code}",
        if cfg!(windows) { "code" } else { "status" }
    )
}

fn stdout(output: &Output) -> &str {
    std::str::from_utf8(&output.stdout).expect("the report is UTF-8")
}

fn stderr(output: &Output) -> &str {
    std::str::from_utf8(&output.stderr).expect("the errors are UTF-8")
}

/// Checks that the task printed no report and stopped with the error `message`, which follows what
/// the programs that it ran wrote to standard error.
#[track_caller]
fn assert_stops(output: &Output, message: &str) {
    assert_eq!(
        stderr(output).lines().last(),
        Some(format!("error: {message}").as_str()),
        "{}",
        stderr(output)
    );
    assert_eq!(stdout(output), "");
    assert_eq!(output.status.code(), Some(1));
}

/// Returns the row of the table in `line`, with one space between its cells, and a `?` in place of
/// each of its first `timed` numbers, which depend on the machine's speed. The first of those has
/// to be at least `least`, and the others above 0.
#[track_caller]
fn row(line: &str, timed: usize, least: f64) -> String {
    let mut cells: Vec<&str> = line.split_whitespace().collect();
    let numbers: Vec<f64> = cells[1..=timed]
        .iter()
        .map(|cell| cell.parse().expect("the cell holds a number"))
        .collect();
    assert!(numbers.iter().all(|number| *number > 0.0), "{line}");
    assert!(
        numbers.first().is_none_or(|first| *first >= least),
        "{line}"
    );
    cells[1..=timed].fill("?");
    cells.join(" ")
}

#[test]
fn reports_each_benchmark_and_all_of_them() {
    let workspace = Workspace::with_benchmarks("report");
    let output = run(&mut workspace.bench());
    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    let (table, rest) = stdout(&output)
        .split_once("\n\n")
        .expect("an empty line follows the table");
    let lines: Vec<&str> = table.lines().collect();
    let [heads, a, b, all] = lines.as_slice() else {
        panic!("a table with other rows:\n{table}");
    };
    assert_eq!(
        row(heads, 0, 0.0),
        "script lunite ms lua ms ratio lunite MB lua MB ratio counting collecting longest ms"
    );
    assert_eq!(row(a, 3, 20.0), "a ? ? ? 3.0 2.0 1.50 20.0% 0.0% 0.0");
    assert_eq!(row(b, 3, 0.0), "b ? ? ? 8.0 1.0 8.00 0.0% 50.0% 2.0");
    assert_eq!(row(all, 1, 0.0), "all ? 3.46 10.0% 25.0% 2.0");
    assert_eq!(
        rest.lines().last(),
        Some("under the default limits, b stops: too much memory")
    );
}

#[test]
fn runs_each_benchmark_and_its_twin_in_turn() {
    let workspace = Workspace::with_benchmarks("turns");
    let output = run(&mut workspace.bench());
    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    let recorded = "a.lit 0\nb.lit 0\n";
    let sized_and_limited = "a.lit 0\na.lua\na.lit 0\nb.lit 0\nb.lua\nb.lit 0\n";
    let timed: String = (0..11)
        .map(|seed| format!("a.lit {seed}\na.lua\nb.lit {seed}\nb.lua\n"))
        .collect();
    let runs = fs::read_to_string(workspace.dir.join("runs.txt")).expect("the names can be read");
    assert_eq!(runs, format!("{recorded}{sized_and_limited}{timed}"));
}

#[test]
fn stops_when_lua_cannot_start() {
    let workspace = Workspace::with_benchmarks("no-lua");
    let source = Command::new("no-such-lua")
        .output()
        .expect_err("the program doesn't exist");
    assert_stops(
        &run(workspace.bench().env("LUNITE_PUC_LUA", "no-such-lua")),
        &format!("couldn't start `no-such-lua`: {source}: {INSTALL_LUA}"),
    );
}

#[test]
fn refuses_another_version_of_lua() {
    let workspace = Workspace::with_benchmarks("lua-5.4");
    assert_stops(
        &run(workspace.bench().env("FAKE_LUA_VERSION", "Lua 5.4.7")),
        &format!("`lua` reports `Lua 5.4.7` as its version, not Lua 5.5.1: {INSTALL_LUA}"),
    );
}

#[test]
fn stops_when_a_benchmark_and_its_twin_print_different_output() {
    let workspace = Workspace::with_benchmarks("other-output");
    workspace.write("benches/lua/reference/b.lua", "print 3\npeak 1024\n");
    assert_stops(
        &run(&mut workspace.bench()),
        &format!(
            "`{}` and its twin `{}` print different output",
            workspace.benchmarks().join("b.lit").display(),
            workspace
                .benchmarks()
                .join("reference")
                .join("b.lua")
                .display()
        ),
    );
}

#[test]
fn stops_when_a_benchmark_fails() {
    let workspace = Workspace::with_benchmarks("benchmark-fails");
    workspace.write("benches/lua/a.lit", "fail boom\n");
    let output = run(&mut workspace.bench());
    assert!(stderr(&output).contains("lunite: boom\n"));
    let script = workspace.benchmarks().join("a.lit");
    assert_stops(
        &output,
        &format!("`perf` failed on `{}`: {}", script.display(), status(1)),
    );
}

#[test]
fn stops_when_a_twin_fails() {
    let workspace = Workspace::with_benchmarks("twin-fails");
    workspace.write("benches/lua/reference/a.lua", "fail boom\n");
    let output = run(&mut workspace.bench());
    assert!(stderr(&output).contains("lua: boom\n"));
    let twin = workspace.benchmarks().join("reference").join("a.lua");
    assert_stops(
        &output,
        &format!("`lua` failed on `{}`: {}", twin.display(), status(1)),
    );
}

#[test]
fn stops_when_a_process_does_not_say_its_peak_memory() {
    let workspace = Workspace::with_benchmarks("no-peak");
    workspace.write("benches/lua/a.lit", "print 1\n");
    assert_stops(
        &run(&mut workspace.bench()),
        "unexpected output from `lunite`: no `VmHWM` line from `/proc/self/status`",
    );
}

#[test]
fn stops_when_the_recordings_have_no_folder() {
    let workspace = Workspace::with_benchmarks("no-recordings");
    workspace.write("target/bench/profiles", "a file, not a folder");
    let folder = workspace.recordings();
    let source = fs::create_dir_all(&folder).expect_err("a file is in the way");
    assert_stops(
        &run(&mut workspace.bench()),
        &format!("couldn't save `{}`: {source}", folder.display()),
    );
}

#[test]
fn stops_when_the_samples_cannot_be_saved() {
    let workspace = Workspace::with_benchmarks("no-samples");
    let text = workspace.recordings().join("b.txt");
    fs::create_dir_all(&text).expect("the folder can be made");
    let source = fs::File::create(&text).expect_err("a folder is in the way");
    assert_stops(
        &run(&mut workspace.bench()),
        &format!("couldn't save `{}`: {source}", text.display()),
    );
}

#[test]
fn stops_when_perf_cannot_read_a_recording() {
    let workspace = Workspace::with_benchmarks("broken-recording");
    workspace.write("benches/lua/b.samples", "fail");
    let output = run(&mut workspace.bench());
    assert!(stderr(&output).contains("fake perf: a broken recording\n"));
    assert_stops(&output, &format!("`perf script` failed: {}", status(1)));
}

#[test]
fn stops_when_the_samples_are_not_text() {
    let workspace = Workspace::with_benchmarks("not-text");
    workspace.write("benches/lua/a.samples", b"\xff");
    assert_stops(
        &run(&mut workspace.bench()),
        &format!(
            "couldn't read `{}`: stream did not contain valid UTF-8",
            workspace.recordings().join("a.txt").display()
        ),
    );
}

#[test]
fn stops_when_lunite_does_not_build() {
    let workspace = Workspace::with_benchmarks("no-build");
    workspace.write("cli/main.rs", "fn main() { let n: u32 = \"1\"; }\n");
    let output = run(&mut workspace.bench());
    assert!(stderr(&output).contains("mismatched types"));
    assert_stops(&output, &format!("`cargo build` failed: {}", status(101)));
}

#[test]
fn stops_when_the_folder_of_the_benchmarks_is_missing() {
    let workspace = Workspace::new("no-folder");
    let folder = workspace.benchmarks();
    let source = fs::read_dir(&folder).expect_err("the folder is missing");
    assert_stops(
        &run(&mut workspace.bench()),
        &format!("couldn't read `{}`: {source}", folder.display()),
    );
}

#[test]
fn stops_when_there_are_no_benchmarks() {
    let workspace = Workspace::new("no-benchmarks");
    workspace.write("benches/lua/notes.txt", "not a benchmark\n");
    assert_stops(
        &run(&mut workspace.bench()),
        &format!(
            "`{}` holds no `.lit` scripts",
            workspace.benchmarks().display()
        ),
    );
}

#[test]
fn stops_when_cargo_cannot_start() {
    let workspace = Workspace::with_benchmarks("no-cargo");
    let source = Command::new("no-such-cargo")
        .output()
        .expect_err("the program doesn't exist");
    assert_stops(
        &run(workspace.bench().env("CARGO", "no-such-cargo")),
        &format!("couldn't start `cargo metadata`: {source}"),
    );
}
