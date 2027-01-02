//! Embeds Rhai. See `../shared.rs`.

#[path = "../shared.rs"]
mod shared;

use std::cell::RefCell;
use std::fs::{self, File};
use std::io::{self, BufRead, BufReader, BufWriter, Write};
use std::path::Path;
use std::process::ExitCode;
use std::rc::Rc;

use rhai::{AST, Dynamic, Engine, EvalAltResult, NativeCallContext, Scope};
use shared::{Failure, LOOPS, Task};

fn main() -> ExitCode {
    shared::end(shared::task().and_then(|task| match task {
        Task::Run(path) => run(&path),
        Task::Embed => embed(),
    }))
}

/// What a function of this program gives a script: a value, or an error for it.
type Answer<T> = Result<T, Box<EvalAltResult>>;

/// Runs a script in an engine as `Engine::new` makes it, with functions for what Rhai can't do by
/// itself.
fn run(path: &Path) -> Result<(), Failure> {
    let mut engine = Engine::new();
    give_files(&mut engine);
    engine.register_fn("load", load);
    let script = engine.compile_file(path.to_path_buf())?;
    evaluate(&engine, &script)?.as_unit()?;
    Ok(())
}

/// Runs a compiled script, and gives its result.
#[cfg(not(feature = "grain"))]
fn evaluate(engine: &Engine, script: &AST) -> Answer<Dynamic> {
    engine.eval_ast(script)
}

/// Runs a compiled script as bytecode, and gives its result.
#[cfg(feature = "grain")]
fn evaluate(engine: &Engine, script: &AST) -> Answer<Dynamic> {
    use rhai::grain::{Compiler, Vm};

    let program = Compiler::new().compile(script).into_shared();
    Vm::new(engine).eval_with_callbacks(&mut Scope::new(), &program)
}

/// A file that a script writes. Rhai copies a value when it is assigned, so this is a handle.
#[derive(Clone)]
struct Output(Rc<RefCell<BufWriter<File>>>);

/// The lines of a file that a script reads.
#[derive(Clone)]
struct Lines(Rc<RefCell<io::Lines<BufReader<File>>>>);

impl Iterator for Lines {
    type Item = String;

    fn next(&mut self) -> Option<String> {
        self.0.borrow_mut().next()?.ok()
    }
}

/// Compiles the text of a script, runs it, and gives its result. Rhai's own `eval` refuses text that
/// defines functions.
fn load(context: NativeCallContext, text: &str) -> Answer<Dynamic> {
    let script = context.engine().compile(text)?;
    evaluate(context.engine(), &script)
}

/// Gives scripts the functions for files that Rhai doesn't have.
fn give_files(engine: &mut Engine) {
    fn told<T>(result: io::Result<T>) -> Answer<T> {
        result.map_err(|error| error.to_string().into())
    }
    engine.register_type_with_name::<Output>("File");
    engine.register_iterator::<Lines>();
    engine.register_fn("create_file", |path: &str| -> Answer<Output> {
        let file = told(File::create(path))?;
        Ok(Output(Rc::new(RefCell::new(BufWriter::new(file)))))
    });
    engine.register_fn("write", |file: &mut Output, text: &str| -> Answer<()> {
        told(file.0.borrow_mut().write_all(text.as_bytes()))
    });
    engine.register_fn("close", |file: &mut Output| -> Answer<()> {
        told(file.0.borrow_mut().flush())
    });
    engine.register_fn("read_lines", |path: &str| -> Answer<Lines> {
        let file = told(File::open(path))?;
        Ok(Lines(Rc::new(RefCell::new(BufReader::new(file).lines()))))
    });
    engine.register_fn("remove_file", |path: &str| -> Answer<()> {
        told(fs::remove_file(path))
    });
}

fn embed() -> Result<(), Failure> {
    let make = || Ok((Engine::new(), Scope::new()));
    shared::memory(make)?;
    shared::state(make)?;

    let (mut engine, mut scope) = make()?;
    let script = engine.compile("fn add(a, b) { a + b }")?;
    shared::call(|| Ok(engine.call_fn(&mut scope, &script, "add", (20_i64, 22_i64))?))?;

    engine.register_fn("host_add", |a: i64, b: i64| a + b);
    let with = format!("let sum = 0; for i in 0..{LOOPS} {{ sum = host_add(sum, i); }} sum");
    let without = format!("let sum = 0; for i in 0..{LOOPS} {{ sum = sum + i; }} sum");
    let with = engine.compile(with)?;
    let without = engine.compile(without)?;
    shared::callback(
        &mut engine,
        |engine| Ok(evaluate(engine, &with)?.as_int()?),
        |engine| Ok(evaluate(engine, &without)?.as_int()?),
    )
}
