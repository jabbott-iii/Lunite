//! What the programs in this folder share: what they are asked to do, and how they measure.
//!
//! Each program embeds one language in Rust, in its own package outside Lunite's workspace, because
//! three of them need third-party crates (ADR-0113: measure Lunite against Monty, Rhai, and mlua in
//! packages outside the workspace). `benches/compare.py` builds and runs them all.
//!
//! - `host <script>` makes a state, runs the script, and ends.
//! - `host --embed` prints a line for each figure of what embedding costs, with its name and value.

use std::error::Error;
use std::hint::black_box;
use std::path::PathBuf;
use std::process::ExitCode;
use std::time::Instant;
use std::{env, fs};

/// How many times each operation is timed. The median leaves out what other programs disturbed.
const ROUNDS: usize = 31;

/// How many states stay in memory at once, to measure the memory of one.
const STATES: u32 = 1_000;

/// How many times a script's loop calls the program's function.
pub const LOOPS: i64 = 20_000;

/// What adding the numbers below [`LOOPS`] gives.
pub const SUM: i64 = LOOPS * (LOOPS - 1) / 2;

/// What can go wrong in a program that only measures.
pub type Failure = Box<dyn Error>;

/// What the program does.
pub enum Task {
    /// Runs the script at this path.
    Run(PathBuf),
    /// Measures what embedding the language costs.
    Embed,
}

/// Ends the program: an error goes to standard error in the language's own words.
pub fn end(done: Result<(), Failure>) -> ExitCode {
    match done {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("{error}");
            ExitCode::FAILURE
        }
    }
}

/// Reads what to do from the command line.
pub fn task() -> Result<Task, Failure> {
    let mut arguments = env::args_os().skip(1);
    match (arguments.next(), arguments.next()) {
        (Some(word), None) if word == "--embed" => Ok(Task::Embed),
        (Some(path), None) => Ok(Task::Run(path.into())),
        _ => Err("usage: host <script>, or host --embed".into()),
    }
}

/// Prints the kilobytes that the process grows by for each state that `make` makes.
///
/// It comes first, while the process has freed no memory that a state could take again.
pub fn memory<T>(make: impl Fn() -> Result<T, Failure>) -> Result<(), Failure> {
    let before = resident()?;
    let states = (0..STATES).map(|_| make()).collect::<Result<Vec<T>, _>>()?;
    let grown = resident()? - before;
    println!("memory {:.2}", grown / f64::from(STATES) / 1e3);
    drop(states);
    Ok(())
}

/// Prints the microseconds that it takes to make a state and free it.
pub fn state<T>(make: impl Fn() -> Result<T, Failure>) -> Result<(), Failure> {
    println!("state {:.2}", median(200, || make().map(drop))? / 1e3);
    Ok(())
}

/// Prints the nanoseconds of a call of a script's function, which adds 20 and 22.
///
/// A round has only 1,000 calls, because Monty's state keeps an entry for each call, so that later
/// ones take longer.
pub fn call(mut add: impl FnMut() -> Result<i64, Failure>) -> Result<(), Failure> {
    let time = median(1_000, || check(add()?, 42))?;
    println!("call {time:.1}");
    Ok(())
}

/// Prints the nanoseconds of a call of the program's function from a script: what a loop that calls
/// it to add takes longer than one that adds by itself. Both loops run in `state`.
pub fn callback<T>(
    state: &mut T,
    mut with: impl FnMut(&mut T) -> Result<i64, Failure>,
    mut without: impl FnMut(&mut T) -> Result<i64, Failure>,
) -> Result<(), Failure> {
    let with = median(1, || check(with(state)?, SUM))?;
    let without = median(1, || check(without(state)?, SUM))?;
    println!("callback {:.1}", (with - without) / LOOPS as f64);
    Ok(())
}

/// Refuses a wrong sum, so that no figure comes from a script that did something else.
fn check(sum: i64, expected: i64) -> Result<(), Failure> {
    if black_box(sum) == expected {
        Ok(())
    } else {
        Err(format!("the script gave {sum}, and not {expected}").into())
    }
}

/// The median time in nanoseconds that one of `count` runs of `operation` takes.
fn median(count: u32, mut operation: impl FnMut() -> Result<(), Failure>) -> Result<f64, Failure> {
    let mut rounds = Vec::with_capacity(ROUNDS);
    for _ in 0..ROUNDS {
        let start = Instant::now();
        for _ in 0..count {
            operation()?;
        }
        rounds.push(start.elapsed().as_secs_f64() * 1e9 / f64::from(count));
    }
    rounds.sort_by(f64::total_cmp);
    Ok(rounds[ROUNDS / 2])
}

/// The bytes of this process that are in memory, as Linux counts them.
fn resident() -> Result<f64, Failure> {
    let status = fs::read_to_string("/proc/self/status")?;
    let kib = status
        .lines()
        .find_map(|line| line.strip_prefix("VmRSS:"))
        .and_then(|rest| rest.trim().strip_suffix("kB"))
        .ok_or("Linux doesn't say how much memory this process takes")?;
    Ok(kib.trim().parse::<f64>()? * 1024.0)
}
