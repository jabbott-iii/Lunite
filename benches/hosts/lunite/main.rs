//! Embeds Lunite. See `../shared.rs`.

#[path = "../shared.rs"]
mod shared;

use std::fs;
use std::io::{self, Write};
use std::ops::ControlFlow;
use std::path::Path;
use std::process::ExitCode;

use lunite::{Function, Lua, Options};
use shared::{Failure, LOOPS, Task};

fn main() -> ExitCode {
    shared::end(shared::task().and_then(|task| match task {
        Task::Run(path) => run(&path),
        Task::Embed => embed(),
    }))
}

/// Runs a script with every library, since one of the programs writes a file, and sends what it
/// prints to standard output.
fn run(path: &Path) -> Result<(), Failure> {
    let script = fs::read(path)?;
    let mut lua = Lua::new(Options::trusted())?;
    lua.set_output_sink(|text| match io::stdout().write_all(text) {
        Ok(()) => ControlFlow::Continue(()),
        Err(_) => ControlFlow::Break(()),
    });
    lua.load(&script).exec()?;
    Ok(())
}

/// Measures a state with the limits and libraries that Lunite gives a script by default.
fn embed() -> Result<(), Failure> {
    let make = || Ok(Lua::new(Options::default())?);
    shared::memory(make)?;
    shared::state(make)?;

    let mut lua = make()?;
    let add: Function = lua.load("return function(a, b) return a + b end").eval()?;
    shared::call(|| Ok(add.call(&mut lua, (20_i64, 22_i64))?))?;

    let host = lua.create_function(|_, (a, b): (i64, i64)| Ok(a + b))?;
    let with =
        format!("local add, sum = ..., 0 for i = 0, {LOOPS} do sum = add(sum, i) end return sum");
    let without = format!("local sum = 0 for i = 0, {LOOPS} do sum = sum + i end return sum");
    let with = lua.load(&with).into_function()?;
    let without = lua.load(&without).into_function()?;
    shared::callback(
        &mut lua,
        |lua| Ok(with.call(lua, host.clone())?),
        |lua| Ok(without.call(lua, ())?),
    )
}
