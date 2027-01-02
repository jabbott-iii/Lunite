//! Embeds Monty, an interpreter for a part of Python. See `../shared.rs`.

#[path = "../shared.rs"]
mod shared;

use std::fs::{self, File, OpenOptions};
use std::io::{self, BufWriter, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use monty::{MontyRepl, MontyRun, RunProgress};
use monty_types::{
    CompileOptions, ExtFunctionResult, MontyFileHandle, MontyObject, MontyPath, NameLookupResult,
    OsFunctionCall, PrintWriter, ResourceTracker,
};
use shared::{Failure, LOOPS, Task};

/// What a script gets to see of its own name.
const NAME: &str = "main.py";

fn main() -> ExitCode {
    shared::end(shared::task().and_then(|task| match task {
        Task::Run(path) => run(&path),
        Task::Embed => embed(),
    }))
}

/// Runs a script, and answers what it asks the program for: files, and no to all else, so that a
/// script gets Python's error for a name or a module that doesn't exist.
fn run(path: &Path) -> Result<(), Failure> {
    let script = MontyRun::new(
        fs::read_to_string(path)?,
        NAME,
        Vec::new(),
        CompileOptions::default(),
    )?;
    let mut files = Files::default();
    let mut progress = script.start(Vec::new(), ResourceTracker::default(), PrintWriter::Stdout)?;
    loop {
        progress = match progress {
            RunProgress::Complete(_) => return Ok(files.close()?),
            RunProgress::OsCall(call) => {
                let answer = files.answer(&call.function_call)?;
                call.resume(answer, PrintWriter::Stdout)?
            }
            RunProgress::NameLookup(lookup) => {
                lookup.resume(NameLookupResult::Undefined, PrintWriter::Stdout)?
            }
            RunProgress::FunctionCall(call) => {
                let unknown = ExtFunctionResult::NotFound(call.function_name.clone());
                call.resume(unknown, PrintWriter::Stdout)?
            }
            RunProgress::ResolveFutures(_) => {
                return Err("the script waits for what nothing gives it".into());
            }
        };
    }
}

/// The files that a script uses. A script sees the program's current folder as `/`.
///
/// Monty itself never touches a file. It asks the program that embeds it, once for each `write`, so
/// the file that a script adds to stays open here between two of them.
#[derive(Default)]
struct Files {
    added_to: Option<(PathBuf, BufWriter<File>)>,
}

impl Files {
    /// Does what a script asks of a file.
    fn answer(&mut self, asked: &OsFunctionCall) -> Result<ExtFunctionResult, Failure> {
        let answer = match asked {
            OsFunctionCall::Open(open) => {
                if open.mode.truncate() {
                    fs::write(real(&open.path), "")?;
                }
                MontyObject::file_handle(MontyFileHandle {
                    path: open.path.to_string(),
                    mode: open.mode,
                    position: 0,
                })
            }
            OsFunctionCall::AppendText(write) => {
                self.add(real(&write.path), &write.data)?;
                let characters = write.data.chars().count();
                MontyObject::int(i64::try_from(characters)?)
            }
            OsFunctionCall::ReadText(path) => {
                self.close()?;
                MontyObject::string(fs::read_to_string(real(path))?)
            }
            OsFunctionCall::Unlink(path) => {
                self.close()?;
                fs::remove_file(real(path))?;
                MontyObject::none()
            }
            other => return Ok(other.no_handler_result()),
        };
        Ok(answer.into())
    }

    /// Adds text to the end of a file.
    fn add(&mut self, path: PathBuf, text: &str) -> io::Result<()> {
        if self.added_to.as_ref().is_none_or(|(open, _)| *open != path) {
            self.close()?;
            let file = OpenOptions::new().append(true).open(&path)?;
            self.added_to = Some((path, BufWriter::new(file)));
        }
        match &mut self.added_to {
            Some((_, file)) => file.write_all(text.as_bytes()),
            None => Ok(()),
        }
    }

    /// Writes what is still to be written.
    fn close(&mut self) -> io::Result<()> {
        match self.added_to.take() {
            Some((_, mut file)) => file.flush(),
            None => Ok(()),
        }
    }
}

/// Where a file of a script is.
fn real(path: &MontyPath) -> PathBuf {
    Path::new(".").join(path.to_string().trim_start_matches('/'))
}

fn embed() -> Result<(), Failure> {
    let make = || {
        Ok(MontyRepl::new(
            NAME,
            ResourceTracker::default(),
            CompileOptions::default(),
        ))
    };
    shared::memory(make)?;
    shared::state(make)?;

    let mut state = make()?;
    state.feed_run(
        "def add(a, b): return a + b",
        Vec::new(),
        PrintWriter::Disabled,
    )?;
    shared::call(|| {
        let numbers = vec![MontyObject::int(20), MontyObject::int(22)];
        integer(&state.call_function("add", numbers, PrintWriter::Disabled)?)
    })?;

    let with = adding("host_add(total, i)")?;
    let without = adding("total + i")?;
    shared::callback(
        &mut (),
        |()| answering(with.clone()),
        |()| answering(without.clone()),
    )
}

/// Compiles a script that gives the sum of the numbers below [`LOOPS`], by working out `next` for
/// each.
fn adding(next: &str) -> Result<MontyRun, Failure> {
    let script = format!(
        "def f():\n    total = 0\n    for i in range({LOOPS}): total = {next}\n    return total\nf()"
    );
    let inputs = vec!["host_add".to_owned()];
    Ok(MontyRun::new(
        script,
        NAME,
        inputs,
        CompileOptions::default(),
    )?)
}

/// Runs a script, and answers each call of `host_add`.
fn answering(script: MontyRun) -> Result<i64, Failure> {
    let host_add = MontyObject::function("host_add", None);
    let mut progress = script.start(
        vec![host_add],
        ResourceTracker::default(),
        PrintWriter::Disabled,
    )?;
    loop {
        progress = match progress {
            RunProgress::Complete(sum) => return integer(&sum),
            RunProgress::FunctionCall(call) => {
                let argument = |place| -> Result<i64, Failure> {
                    let value = call.args.arg(place).ok_or("an argument is missing")?;
                    Ok(i64::try_from(value)?)
                };
                let sum = argument(0)? + argument(1)?;
                call.resume(MontyObject::int(sum), PrintWriter::Disabled)?
            }
            _ => return Err("the script asks for more than a sum".into()),
        };
    }
}

/// The integer in a value that a script gave.
fn integer(value: &MontyObject) -> Result<i64, Failure> {
    Ok(i64::try_from(value)?)
}
