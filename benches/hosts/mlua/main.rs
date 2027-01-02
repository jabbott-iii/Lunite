//! Embeds Lua 5.5 through mlua. See `../shared.rs`.

#[path = "../shared.rs"]
mod shared;

use std::path::Path;
use std::process::ExitCode;

use mlua::{Function, Lua};
use shared::{Failure, LOOPS, Task};

fn main() -> ExitCode {
    shared::end(shared::task().and_then(|task| match task {
        Task::Run(path) => run(&path),
        Task::Embed => embed(),
    }))
}

/// Runs a script with the libraries that `Lua::new` loads, which are all but the unsafe ones.
fn run(path: &Path) -> Result<(), Failure> {
    Lua::new().load(path).exec()?;
    Ok(())
}

fn embed() -> Result<(), Failure> {
    let make = || Ok(Lua::new());
    shared::memory(make)?;
    shared::state(make)?;

    let mut lua = Lua::new();
    let add: Function = lua.load("return function(a, b) return a + b end").eval()?;
    shared::call(|| Ok(add.call((20_i64, 22_i64))?))?;

    let host = lua.create_function(|_, (a, b): (i64, i64)| Ok(a + b))?;
    let with = format!(
        "local add, sum = ..., 0 for i = 0, {LOOPS} - 1 do sum = add(sum, i) end return sum"
    );
    let without = format!("local sum = 0 for i = 0, {LOOPS} - 1 do sum = sum + i end return sum");
    let with = lua.load(with).into_function()?;
    let without = lua.load(without).into_function()?;
    shared::callback(
        &mut lua,
        |_| Ok(with.call(&host)?),
        |_| Ok(without.call(())?),
    )
}
