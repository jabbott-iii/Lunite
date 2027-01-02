//! `cargo xtask bench`: runs each benchmark script in `benches/lua/` on `lunite`, and its Lua 5.5
//! twin in `benches/lua/reference/` on PUC-Rio Lua 5.5.1, and prints the time and the memory that
//! each takes, and how much of `lunite`'s time goes to reference counting and to loop collections.
//! The [quality document] describes the report, and the [overview] holds the budgets for these
//! numbers.
//!
//! The steps:
//!
//! 1. It finds the scripts, the `.lit` files in the folder, and checks that the interpreter for the
//!    twins is Lua 5.5.1, as `cargo xtask record` does.
//! 2. [`Lunite::build`] builds `lunite` twice: as users get it, and so that `perf` can name its
//!    functions.
//! 3. It runs each script in the second build under `perf`, one after another, because scripts that
//!    run at the same time slow each other down. [`profile::read`] then reads the samples. The
//!    recordings stay in `bench/profiles/` in the target folder, where `perf report` can show them.
//! 4. It runs each script and its twin once more, for the memory that the process had at its peak,
//!    which the process reads in `/proc/self/status` at its end.
//! 5. It runs each script under the limits that a state has by default (ADR-0030: finite limits
//!    unless the host asks for others), because a benchmark that reaches one says that the limit is
//!    too low, or that something takes more than it should.
//! 6. It runs each script and its twin [`RUNS`] times, and takes the median of the times. The two
//!    interpreters take turns, so that a change in the machine's speed meets both. A script and its
//!    twin have to print the same.
//!
//! The hash seed decides where a table keeps its fields. When two of them share a place, finding
//! one takes a step more, so three of the scripts take 21% to 27% longer with some seeds than with
//! others. Each of the timed runs of a script in `lunite` therefore has a seed of its own, the
//! number of the round, and the median is the time with a usual seed. The other runs have the seed
//! 0. PUC-Rio Lua picks a random seed for each run.
//!
//! Each program reads an empty standard input, and its standard error goes to the terminal.
//!
//! It needs Linux, where `/proc` and `perf` are. Keep the machine free of other work while it runs.
//!
//! [quality document]: https://github.com/jabbott-iii/Lunite/blob/main/docs/04-quality.md#xtask
//! [overview]: https://github.com/jabbott-iii/Lunite/blob/main/docs/00-overview.md#budgets

use std::env;
use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::time::{Duration, Instant};

use crate::cargo::{Lunite, Workspace};
use crate::error::Error;
use crate::profile::{self, Profile};
use crate::record;

/// The folder of the scripts, from the workspace's root.
const SCRIPTS: &str = "benches/lua";

/// How often each script and each twin runs for its time. The number is odd, so that one of the
/// times is the median. On the machine that the overview names, this many runs gave mean ratios
/// about 2% apart when the task ran twice.
const RUNS: usize = 11;

/// The limits that a state has by default, as arguments of `lunite run`.
const DEFAULT_LIMITS: [&str; 4] = ["--memory", "268435456", "--instructions", "1000000000"];

/// A chunk that both interpreters run after a script, and that prints what Linux says about the
/// process.
const STATUS: &str = "print(io.open('/proc/self/status'):read('a'))";

/// Runs the benchmarks of the workspace that holds the current folder, and returns the report.
///
/// It runs Cargo from `CARGO`, which Cargo sets when it runs `xtask`, and Lua from
/// `LUNITE_PUC_LUA`, each found on the `PATH`, as `cargo` and `lua`, when the variable isn't set.
/// It finds `perf` on the `PATH`.
///
/// # Errors
///
/// Returns an error when the workspace can't be located or `lunite` doesn't build, when the
/// scripts' folder can't be read or holds none ([`Error::Read`] or [`Error::NoScripts`]), when Lua
/// can't start or isn't Lua 5.5.1 ([`Error::NoLua`] or [`Error::WrongLua`]), when `perf` can't
/// start or its samples can't be saved and read ([`Error::Start`], [`Error::Save`], and the errors
/// of [`profile::read`]), when a script fails or `perf` can't record it ([`Error::ScriptFailed`]),
/// when a process doesn't say its peak memory ([`Error::Output`]), and when a script and its twin
/// print different output ([`Error::OutputDiffers`]).
pub(crate) fn run() -> Result<String, Error> {
    let cargo = env::var_os("CARGO").unwrap_or_else(|| OsString::from("cargo"));
    let lua = env::var_os("LUNITE_PUC_LUA").unwrap_or_else(|| OsString::from("lua"));
    let workspace = Workspace::locate(&cargo)?;
    let folder = workspace.root.join(SCRIPTS);
    let names = names(&folder)?;
    let lua = Interpreter::lua(lua, folder.join("reference"));
    record::check_version(&lua.program, &lua.folder)?;
    let built = Lunite::build(&cargo, &workspace)?;
    let recordings = workspace.target.join("bench").join("profiles");
    let lunite = Interpreter::lunite(&built.profiled, &folder, 0);
    let profiles = profiles(&lunite, &names, &recordings)?;
    let lunite = Interpreter::lunite(&built.release, &folder, 0);
    let sizes = names
        .iter()
        .map(|name| size(&lunite, &lua, name))
        .collect::<Result<Vec<_>, _>>()?;
    let lunite = |seed| Interpreter::lunite(&built.release, &folder, seed);
    let rows: Vec<Row> = times(lunite, &lua, &names)?
        .into_iter()
        .zip(names)
        .zip(sizes)
        .zip(profiles)
        .map(|(((time, name), (memory, stop)), profile)| Row {
            name,
            time,
            memory,
            profile,
            stop,
        })
        .collect();
    Ok(render(&rows))
}

/// The names of the scripts in `folder`, without their extension, in order.
fn names(folder: &Path) -> Result<Vec<String>, Error> {
    record::scripts_in(folder, "lit").and_then(|files| {
        if files.is_empty() {
            return Err(Error::NoScripts {
                folder: folder.to_owned(),
                extension: "lit",
            });
        }
        Ok(files
            .iter()
            .map(|file| Path::new(file).with_extension("").display().to_string())
            .collect())
    })
}

/// A program that runs scripts, and how it runs them.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Interpreter {
    /// What an error calls it.
    title: &'static str,
    /// The program.
    program: OsString,
    /// The arguments before those that say what to run.
    options: Vec<OsString>,
    /// The folder of its scripts, in which it runs.
    folder: PathBuf,
    /// The extension of its scripts.
    extension: &'static str,
}

impl Interpreter {
    /// Lunite, as `program`, for the scripts in `folder`, with the hash seed `seed`.
    fn lunite(program: &Path, folder: &Path, seed: usize) -> Interpreter {
        Interpreter {
            title: "lunite",
            program: program.into(),
            options: ["run", "--seed", &seed.to_string()]
                .map(OsString::from)
                .into(),
            folder: folder.to_owned(),
            extension: "lit",
        }
    }

    /// PUC-Rio Lua, as `program`, for the twins in `folder`.
    fn lua(program: OsString, folder: PathBuf) -> Interpreter {
        Interpreter {
            title: "lua",
            program,
            options: vec![OsString::from("-E")],
            folder,
            extension: "lua",
        }
    }

    /// The same interpreter run by `perf`, which saves its samples in `data`.
    fn recorded(&self, data: &Path) -> Interpreter {
        let mut options = profile::recorder(data);
        options.push(self.program.clone());
        options.extend_from_slice(&self.options);
        Interpreter {
            title: "perf record",
            program: OsString::from("perf"),
            options,
            ..self.clone()
        }
    }

    /// The name of the file that holds the script `name`.
    fn file(&self, name: &str) -> String {
        format!("{name}.{}", self.extension)
    }

    /// Where the script `name` is.
    fn path(&self, name: &str) -> PathBuf {
        self.folder.join(self.file(name))
    }

    /// Runs the program with `args` after its options, and returns what it printed and how it
    /// ended. Its standard error goes to `stderr`.
    fn output(&self, args: &[&str], stderr: Stdio) -> Result<Output, Error> {
        Command::new(&self.program)
            .args(&self.options)
            .args(args)
            .current_dir(&self.folder)
            .env_remove("LUNITE_INIT")
            .stderr(stderr)
            .output()
            .map_err(|source| Error::Start {
                program: self.title,
                source,
            })
    }

    /// Runs the program with `args`, which run the script `name`, and returns what it printed.
    fn print(&self, name: &str, args: &[&str]) -> Result<Vec<u8>, Error> {
        self.output(args, Stdio::inherit()).and_then(|output| {
            if output.status.success() {
                Ok(output.stdout)
            } else {
                Err(Error::ScriptFailed {
                    interpreter: PathBuf::from(&self.program),
                    script: self.path(name),
                    status: output.status,
                })
            }
        })
    }

    /// Runs the script `name`, and returns what it printed.
    fn run(&self, name: &str) -> Result<Vec<u8>, Error> {
        self.print(name, &[&self.file(name)])
    }

    /// Runs the script `name`, and returns how long its process took and what it printed.
    fn time(&self, name: &str) -> Result<(Duration, Vec<u8>), Error> {
        let start = Instant::now();
        self.run(name).map(|printed| (start.elapsed(), printed))
    }

    /// Runs the script `name`, and returns the most memory in MB that its process had at once.
    fn peak_memory(&self, name: &str) -> Result<f64, Error> {
        let script = format!("dofile('{}')", self.file(name));
        self.print(name, &["-e", &script, "-e", STATUS])
            .and_then(|printed| {
                String::from_utf8_lossy(&printed)
                    .lines()
                    .filter_map(|line| line.strip_prefix("VmHWM:"))
                    .find_map(|peak| peak.trim().trim_end_matches(" kB").parse().ok())
                    .map(|peak: f64| peak / 1_024.0)
                    .ok_or_else(|| Error::Output {
                        program: self.title,
                        problem: "no `VmHWM` line from `/proc/self/status`".to_owned(),
                    })
            })
    }

    /// Runs the script `name` under the limits that a state has by default, and returns the error
    /// that stops it, or `None` when it runs to its end.
    fn stop_by_default(&self, name: &str) -> Result<Option<String>, Error> {
        let file = self.file(name);
        let args = [&DEFAULT_LIMITS[..], &[&file]].concat();
        self.output(&args, Stdio::piped()).map(|output| {
            let errors = String::from_utf8_lossy(&output.stderr);
            let error = errors.lines().next().unwrap_or_default();
            let error = error.strip_prefix("lunite: ").unwrap_or(error);
            (!output.status.success()).then(|| error.to_owned())
        })
    }
}

/// A measurement of a script in `lunite`, and of its twin in PUC-Rio Lua.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Pair {
    lunite: f64,
    lua: f64,
}

impl Pair {
    /// How many times PUC-Rio Lua's number `lunite`'s is.
    fn ratio(self) -> f64 {
        self.lunite / self.lua
    }
}

/// Records the script of each of `names` in `lunite`, and returns their profiles. The recordings go
/// into `folder`.
fn profiles(lunite: &Interpreter, names: &[String], folder: &Path) -> Result<Vec<Profile>, Error> {
    fs::create_dir_all(folder).map_err(|source| Error::Save {
        path: folder.to_owned(),
        source,
    })?;
    names
        .iter()
        .map(|name| {
            let data = folder.join(format!("{name}.data"));
            lunite.recorded(&data).run(name).map(|_| data)
        })
        .collect::<Result<Vec<_>, _>>()
        .and_then(|recordings| profile::read(&recordings))
}

/// Returns the peak memory in MB of the script `name` and of its twin, and the error that stops the
/// script under the default limits, if one does.
fn size(
    lunite: &Interpreter,
    lua: &Interpreter,
    name: &str,
) -> Result<(Pair, Option<String>), Error> {
    lunite.peak_memory(name).and_then(|in_lunite| {
        lua.peak_memory(name).and_then(|in_lua| {
            let memory = Pair {
                lunite: in_lunite,
                lua: in_lua,
            };
            lunite.stop_by_default(name).map(|stop| (memory, stop))
        })
    })
}

/// Returns the median times in milliseconds of each of `names` and of its twin, from [`RUNS`] runs.
/// `lunite` gives the interpreter for the hash seed of each round.
fn times(
    lunite: impl Fn(usize) -> Interpreter,
    lua: &Interpreter,
    names: &[String],
) -> Result<Vec<Pair>, Error> {
    let mut times = vec![Vec::with_capacity(RUNS); names.len()];
    for seed in 0..RUNS {
        let lunite = lunite(seed);
        for (name, times) in names.iter().zip(&mut times) {
            times.push(race(&lunite, lua, name)?);
        }
    }
    Ok(times
        .iter()
        .map(|times| Pair {
            lunite: median(times.iter().map(|&(in_lunite, _)| in_lunite)),
            lua: median(times.iter().map(|&(_, in_lua)| in_lua)),
        })
        .collect())
}

/// Times one run of the script `name` and one of its twin, which have to print the same.
fn race(
    lunite: &Interpreter,
    lua: &Interpreter,
    name: &str,
) -> Result<(Duration, Duration), Error> {
    lunite.time(name).and_then(|(in_lunite, printed)| {
        lua.time(name).and_then(|(in_lua, expected)| {
            if printed == expected {
                Ok((in_lunite, in_lua))
            } else {
                Err(Error::OutputDiffers {
                    script: lunite.path(name),
                    twin: lua.path(name),
                })
            }
        })
    })
}

/// Returns the median of `times`, an odd number of them, in milliseconds.
fn median(times: impl Iterator<Item = Duration>) -> f64 {
    let mut times: Vec<Duration> = times.collect();
    times.sort_unstable();
    times[times.len() / 2].as_secs_f64() * 1_000.0
}

/// What the runner found out about one script.
#[derive(Debug, Clone, PartialEq)]
struct Row {
    name: String,
    /// The times in milliseconds.
    time: Pair,
    /// The peak memory in MB.
    memory: Pair,
    profile: Profile,
    /// The error that stops the script under the default limits, if one does.
    stop: Option<String>,
}

/// The heads of the report's columns.
const HEADS: [&str; 10] = [
    "script",
    "lunite ms",
    "lua ms",
    "ratio",
    "lunite MB",
    "lua MB",
    "ratio",
    "counting",
    "collecting",
    "longest ms",
];

/// Writes the report: a table with a row for each script and one for all of them, what its columns
/// hold, and the scripts that the default limits stop.
fn render(rows: &[Row]) -> String {
    let all = [
        "all".to_owned(),
        String::new(),
        String::new(),
        format!("{:.2}", geometric_mean(rows.iter().map(|row| row.time))),
        String::new(),
        String::new(),
        format!("{:.2}", geometric_mean(rows.iter().map(|row| row.memory))),
        percent(mean(rows.iter().map(|row| row.profile.counting))),
        percent(mean(rows.iter().map(|row| row.profile.collecting))),
        format!(
            "{:.1}",
            rows.iter()
                .map(|row| row.profile.longest)
                .fold(0.0, f64::max)
        ),
    ];
    let mut cells = vec![HEADS.map(str::to_owned)];
    cells.extend(rows.iter().map(Row::cells));
    cells.push(all);
    let widths: Vec<usize> = (0..HEADS.len())
        .map(|column| {
            let lengths = cells.iter().map(|row| row[column].len());
            lengths.max().unwrap_or_default()
        })
        .collect();
    let mut report = String::new();
    for row in &cells {
        let [name, numbers @ ..] = row;
        report.push_str(&format!("{name:<width$}", width = widths[0]));
        for (number, width) in numbers.iter().zip(&widths[1..]) {
            report.push_str(&format!("  {number:>width$}"));
        }
        report.push('\n');
    }
    report.push_str(&format!(
        "
ms: the median time of {RUNS} runs of the whole process, each of lunite's with another hash seed
MB: the most memory that the process had at once
counting: the share of lunite's time that updating reference counts and recording candidates took
collecting: the share that loop collections took, the longest of which took `longest ms`
all: the geometric means of the ratios, the means of the shares, and the longest loop collection

"
    ));
    let stops: Vec<String> = rows
        .iter()
        .filter_map(|row| row.stop.as_ref().map(|stop| (&row.name, stop)))
        .map(|(name, stop)| format!("under the default limits, {name} stops: {stop}\n"))
        .collect();
    if stops.is_empty() {
        report.push_str("under the default limits, every script runs to its end\n");
    }
    report + &stops.concat()
}

impl Row {
    /// The row of the table.
    fn cells(&self) -> [String; HEADS.len()] {
        [
            self.name.clone(),
            format!("{:.1}", self.time.lunite),
            format!("{:.1}", self.time.lua),
            format!("{:.2}", self.time.ratio()),
            format!("{:.1}", self.memory.lunite),
            format!("{:.1}", self.memory.lua),
            format!("{:.2}", self.memory.ratio()),
            percent(self.profile.counting),
            percent(self.profile.collecting),
            format!("{:.1}", self.profile.longest),
        ]
    }
}

fn percent(share: f64) -> String {
    format!("{:.1}%", share * 100.0)
}

/// The geometric mean of the ratios of `pairs`, the mean that treats twice as slow and twice as
/// fast as opposites.
fn geometric_mean(pairs: impl Iterator<Item = Pair>) -> f64 {
    mean(pairs.map(|pair| pair.ratio().ln())).exp()
}

fn mean(numbers: impl Iterator<Item = f64>) -> f64 {
    let (sum, count) = numbers.fold((0.0, 0.0), |(sum, count), number| {
        (sum + number, count + 1.0)
    });
    sum / count
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::{Path, PathBuf};
    use std::time::Duration;

    use super::{DEFAULT_LIMITS, Interpreter, Pair, RUNS, Row, median, render};
    use crate::error::Error;
    use crate::profile::Profile;

    fn row(name: &str, time: (f64, f64), memory: (f64, f64), profile: Profile) -> Row {
        let pair = |(lunite, lua)| Pair { lunite, lua };
        Row {
            name: name.to_owned(),
            time: pair(time),
            memory: pair(memory),
            profile,
            stop: None,
        }
    }

    /// Two scripts: one twice as slow as its twin, and one eight times.
    fn rows() -> [Row; 2] {
        let profile = |counting, collecting, longest| Profile {
            counting,
            collecting,
            longest,
        };
        [
            row("fib", (110.8, 55.4), (2.5, 2.5), profile(0.08, 0.0, 0.0)),
            row(
                "sort",
                (800.0, 100.0),
                (56.4, 14.1),
                profile(0.072, 0.126, 14.04),
            ),
        ]
    }

    #[test]
    fn reports_each_script_and_all_of_them() {
        assert_eq!(
            render(&rows()),
            "\
script  lunite ms  lua ms  ratio  lunite MB  lua MB  ratio  counting  collecting  longest ms
fib         110.8    55.4   2.00        2.5     2.5   1.00      8.0%        0.0%         0.0
sort        800.0   100.0   8.00       56.4    14.1   4.00      7.2%       12.6%        14.0
all                         4.00                      2.00      7.6%        6.3%        14.0

ms: the median time of 11 runs of the whole process, each of lunite's with another hash seed
MB: the most memory that the process had at once
counting: the share of lunite's time that updating reference counts and recording candidates took
collecting: the share that loop collections took, the longest of which took `longest ms`
all: the geometric means of the ratios, the means of the shares, and the longest loop collection

under the default limits, every script runs to its end
"
        );
    }

    #[test]
    fn reports_each_script_that_the_default_limits_stop() {
        let mut rows = rows();
        rows[1].stop = Some("memory limit of 268435456 bytes reached (Limits::memory)".to_owned());
        let report = render(&rows);
        assert_eq!(
            report.lines().last(),
            Some(
                "under the default limits, sort stops: memory limit of 268435456 bytes reached \
                 (Limits::memory)"
            )
        );
        assert!(!report.contains("every script"));
    }

    #[test]
    fn the_median_is_the_time_in_the_middle() {
        let times = [5, 1, 9].map(Duration::from_millis);
        assert_eq!(median(times.into_iter()), 5.0);
        assert_eq!(RUNS % 2, 1);
    }

    #[test]
    fn says_which_program_cannot_start() {
        let missing = Path::new("lunite-xtask-no-such-program");
        let lunite = Interpreter::lunite(missing, Path::new("."), 0);
        let lua = Interpreter::lua(missing.into(), PathBuf::from("."));
        for (interpreter, title) in [(lunite, "lunite"), (lua, "lua")] {
            assert!(matches!(
                interpreter.time("fib"),
                Err(Error::Start { program, .. }) if program == title
            ));
        }
    }

    #[test]
    fn the_limits_are_those_of_the_vm() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../crates/vm/src/limits.rs");
        let source = fs::read_to_string(path).unwrap();
        assert!(source.contains("memory: Some(256 * 1024 * 1024),"));
        assert!(source.contains("instructions: Some(1_000_000_000),"));
        let memory = (256 * 1024 * 1024).to_string();
        assert_eq!(
            DEFAULT_LIMITS,
            ["--memory", &memory, "--instructions", "1000000000"]
        );
    }
}
