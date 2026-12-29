//! Times what a Rust program does with Lunite, for the website's benchmarks.
//!
//! `cargo bench -p lunite --bench embed` prints a line for each figure, with its name and its
//! value. Each time is the median of [`ROUNDS`] rounds, and a round runs a short operation many
//! times. The programs in `benches/embed/` do the same in C with other languages.
//! `benches/compare.py` runs them all, and writes the figures into `site/index.html`.

#![expect(clippy::print_stdout, reason = "a benchmark prints what it measured")]

use std::error::Error;
use std::fs;
use std::hint::black_box;
use std::time::Instant;

use lunite::{Function, Lua, Options};

/// How many times each operation is timed. The median leaves out what other programs disturbed.
const ROUNDS: usize = 31;

fn main() -> Result<(), Box<dyn Error>> {
    // The kilobytes that a state takes. This comes first, while the process has freed no memory
    // that a state could take again.
    if let Some(bytes) = memory_of_a_state()? {
        println!("memory {:.2}", bytes / 1e3);
    }
    // The microseconds that it takes to make a state and free it.
    let created = median(1_000, || Lua::new(Options::default()))?;
    println!("state {:.2}", created / 1e3);

    // The nanoseconds of a call of a script's function from Rust.
    let mut lua = Lua::new(Options::default())?;
    let add: Function = lua.load("return function(a, b) return a + b end").eval()?;
    let called = median(100_000, || {
        add.call::<_, _, i64>(&mut lua, (20_i64, 22_i64))
    })?;
    println!("call {called:.1}");

    // The nanoseconds of a call of a Rust function from a script: what a loop that calls it to add
    // takes longer than one that adds by itself.
    let add = lua.create_function(|_, (a, b): (i64, i64)| Ok(a + b))?;
    let with = lua
        .load("local add, sum = ..., 0 for i = 0, 100000 do sum = add(sum, i) end return sum")
        .into_function()?;
    let without = lua
        .load("local sum = 0 for i = 0, 100000 do sum = sum + i end return sum")
        .into_function()?;
    let with = median(1, || with.call::<_, _, i64>(&mut lua, add.clone()))?;
    let without = median(1, || without.call::<_, _, i64>(&mut lua, ()))?;
    println!("callback {:.1}", (with - without) / 1e5);
    Ok(())
}

/// The median time in nanoseconds that one of `count` runs of `operation` takes.
fn median<T, E>(count: u32, mut operation: impl FnMut() -> Result<T, E>) -> Result<f64, E> {
    let mut rounds = Vec::with_capacity(ROUNDS);
    for _ in 0..ROUNDS {
        let start = Instant::now();
        for _ in 0..count {
            black_box(operation()?);
        }
        rounds.push(start.elapsed().as_secs_f64() * 1e9 / f64::from(count));
    }
    rounds.sort_by(f64::total_cmp);
    Ok(rounds[ROUNDS / 2])
}

/// The bytes that this process's memory grows by for each state it makes, or `None` where the
/// system isn't Linux.
fn memory_of_a_state() -> Result<Option<f64>, lunite::Error> {
    const STATES: u32 = 1_000;
    let Some(before) = resident() else {
        return Ok(None);
    };
    let states = (0..STATES)
        .map(|_| Lua::new(Options::default()))
        .collect::<Result<Vec<Lua>, _>>()?;
    let grown = resident().map(|after| (after - before) / f64::from(STATES));
    drop(states);
    Ok(grown)
}

/// The bytes of this process that are in memory, as Linux counts them.
fn resident() -> Option<f64> {
    let status = fs::read_to_string("/proc/self/status").ok()?;
    let line = status
        .lines()
        .find_map(|line| line.strip_prefix("VmRSS:"))?;
    let kib: f64 = line.trim().strip_suffix("kB")?.trim().parse().ok()?;
    Some(kib * 1024.0)
}
