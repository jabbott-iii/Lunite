//! `lunite run [options] <script> [args...]`: runs a script as PUC-Rio's `lua` runs one, as the
//! [command-line spec] describes. It sets the global `arg` to the command line, runs the code of
//! `LUNITE_INIT`, then the options `-e`, `-l`, and `-W` in the order given, and then reads the
//! file as `lua` reads a script and runs it with the arguments that `arg` holds after it as `...`.
//! The state has every library, every file, no limits, and the process's standard streams, as
//! `lua` has them (ADR-0030, ADR-0068, ADR-0075), or with `--sandbox`, the default state's safe
//! libraries and finite limits. What the script prints or writes to `io.stdout` goes to standard
//! output as it writes it, what it writes to `io.stderr` and its warnings, which `-W` turns on, to
//! standard error, and `io.stdin` reads standard input. A runtime error that stops it, or a syntax
//! error that keeps it from compiling, shows its source line, with carets under the expression or
//! the token at fault, and its hint, in the text format of [`text`], or with `--format json`, as
//! one object in the JSON format of [`json`], with the state's seed. `os.exit` ends the binary with
//! its status. The script may be a precompiled chunk, as `string.dump` writes one, and it may load
//! and dump them itself (ADR-0073).
//!
//! [`run_program`] runs the program of a script crate the same way, with the modules of the crate
//! and of those it depends on for its `require`.
//!
//! [command-line spec]: https://github.com/jabbott-iii/Lunite/blob/main/docs/specs/cli.md#lunite-run

use std::cell::{Cell, RefCell};
use std::env;
use std::ffi::OsStr;
use std::fmt;
use std::hash::{BuildHasher, RandomState};
use std::io::{self, Write};
use std::iter;
use std::mem;
use std::ops::{ControlFlow, Range};
use std::path::{Path, PathBuf};
use std::rc::Rc;

use lunite::{ChunkMode, Error, Function, Lua, ModuleGraph, Options, PackageId, Value, Variadic};
use lunite_json::Json;
use lunite_syntax::{
    Diagnostic, Limits, LineMap, Origin, SourceError, SourceId, lex, source_errors,
};

use crate::args::{Format, Script, StateOptions, Step, Trust};
use crate::json::{self, Place};
use crate::test::Kept;
use crate::{Report, Status, parse, text};

/// The byte a precompiled chunk starts with: 27, the escape character.
const CHUNK_START: u8 = 27;

/// The environment variable that holds code to run before the options and the script, or `@` and
/// the name of a file that holds it, as `LUA_INIT` holds it for PUC-Rio's `lua` (ADR-0024: `run`
/// reads `LUNITE_INIT` instead of `LUA_INIT_5_5` and `LUA_INIT`).
pub(crate) const INIT: &str = "LUNITE_INIT";

/// The most arguments a script gets: PUC-Rio Lua 5.5.1's `LUAI_MAXSTACK`, the most slots its stack
/// holds, which `lua`'s `pushargs` checks before it pushes them.
const MAX_ARGS: i64 = 1_000_000;

/// The chunk that sets the global `arg` as PUC-Rio's `lua` sets it. It gets the script's position
/// among the command-line arguments, then each argument, the program's name first, and puts each
/// argument at its position less the script's: the script at 0, the arguments after it at 1 and
/// up, and the program's name and the arguments before the script at -1 and down. Without a script,
/// the program's name is at 0, as in `lua`.
const ARG: &str = "\
local script, args, t = ..., {...}, {}
for i = 1, #args do t[i - 1 - script] = args[i] end
global arg = t
";

/// The chunk that stores the module `-l` required: it stores the value it gets in the global table
/// it gets, under the name it gets, with metamethods, as `lua`'s `dolibrary` stores it with
/// `lua_setglobal`.
const SET_GLOBAL: &str = "local globals, name, value = ...; globals[name] = value";

/// What stopped a run before its end.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Stop {
    /// A file that couldn't be read, with the text that says why, for standard error.
    Unreadable(String),
    /// A chunk that didn't compile.
    Uncompiled(Uncompiled),
    /// An error that the state gave.
    Error(Error),
}

impl From<Error> for Stop {
    fn from(error: Error) -> Self {
        Self::Error(error)
    }
}

/// How a run ended.
#[derive(Debug)]
pub(crate) struct Ended {
    /// What stopped the run before its end, if anything did.
    ran: Result<(), Stop>,
    /// Whether the code left a line on standard error without a line feed at its end.
    unfinished: bool,
}

/// How a run reports the error that stopped it.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Style {
    /// In the text format, for a person.
    Text,
    /// As an object in the JSON format, for a program.
    Json {
        /// The state's seed, which the object holds, so that the run can be repeated.
        seed: u64,
    },
}

/// Runs `script`, which the binary, named `program` on the command line, was asked to run. Without
/// `--seed`, it draws the state's seed, so that an object of `--format json` can hold it.
///
/// The report's status is [`Status::Success`] when the script ran to its end,
/// [`Status::Failure`] when a chunk didn't compile or raised an error, with the text or the object
/// that [`report`] writes, [`Status::Exit`] with the status a chunk gave `os.exit`, and
/// [`Status::Trouble`] when the script's file, or the one `LUNITE_INIT` names, couldn't be
/// read, with the reason. A file over the default [`Limits`], 16 MB, is one that couldn't be read,
/// as `parse` reads it.
///
/// What the script prints goes to standard output as each `print` ends.
///
/// # Errors
///
/// Returns the error of a write to standard output that failed, such as to a pipe whose reader
/// has closed, which stopped the script, as [`Output::write`] says.
pub(crate) fn run(program: &OsStr, script: &Script) -> io::Result<Report> {
    run_in(program, script, None)
}

/// The program of a script crate, `src/main.lit`, and the crates whose modules it can require.
#[derive(Debug)]
pub(crate) struct Program {
    /// The crate and all it depends on.
    pub(crate) graph: ModuleGraph,
    /// The crate, one of `graph`'s.
    pub(crate) package: PackageId,
    /// What the program's file holds.
    pub(crate) source: Vec<u8>,
}

/// Runs `main`, the program of a script crate, as [`run`] runs a script, with `script.path` as the
/// path of its file. The state has the crate's modules and those of the crates it depends on, and
/// the program is code of its crate, so it requires what the crate's own modules can.
///
/// # Errors
///
/// Returns the errors that [`run`] returns.
pub(crate) fn run_program(program: &OsStr, script: &Script, main: Program) -> io::Result<Report> {
    run_in(program, script, Some(main))
}

/// Runs `script`, whose code `main` holds when it is the program of a script crate, as [`run`] and
/// [`run_program`] say.
fn run_in(program: &OsStr, script: &Script, main: Option<Program>) -> io::Result<Report> {
    let init = env::var_os(INIT);
    let (state, style) = seeded(script.state, script.format);
    let package = main.as_ref().map(|main| main.package);
    let (graph, mut source) = main.map(|main| (main.graph, main.source)).unzip();
    let ended = execute(state, |lua, output| {
        graph
            .map_or(Ok(()), |graph| lua.add_packages(graph))
            .map_err(Stop::Error)
            .and_then(|()| prepare(lua, output, program, script, init.as_deref()))
            .and_then(|()| match &script.path {
                Some(path) => run_script(lua, path, package, mode(script.state.trust), &mut source),
                None => Ok(()),
            })
    })?;
    let chunk = script.path.as_deref().map(chunk_name);
    let source = script
        .path
        .as_deref()
        .zip(chunk.as_deref())
        .zip(source.as_deref())
        .map(|((name, chunk), file)| Source::script(name, chunk, file));
    Ok(report(ended, style, source))
}

/// Returns `state` with a seed, which it draws when `state` has none, and how a command that was
/// asked for `format` reports an error in it.
pub(crate) fn seeded(state: StateOptions, format: Format) -> (StateOptions, Style) {
    let seed = state.seed.unwrap_or_else(draw_seed);
    let state = StateOptions {
        seed: Some(seed),
        ..state
    };
    let style = match format {
        Format::Text => Style::Text,
        Format::Json => Style::Json { seed },
    };
    (state, style)
}

/// Returns a random seed for a state, from the standard library's `RandomState`, whose keys the
/// operating system gives, as a state without a seed draws its own.
fn draw_seed() -> u64 {
    RandomState::new().hash_one(())
}

/// What a run came to, for the command that started it to report.
#[derive(Debug)]
pub(crate) enum Outcome {
    /// It ran to its end.
    Finished,
    /// It needed a file that couldn't be read, with the text that says why, for standard error.
    Unreadable(String),
    /// The code gave `os.exit` this status.
    Exit(i32),
    /// An error stopped it.
    Failed(Failure),
}

/// The report of an error that stopped a run, in the [`Style`] asked for.
#[derive(Debug)]
pub(crate) enum Failure {
    /// Lines for a person, each of which ends with a line break.
    Text(String),
    /// An object for a program.
    Object(Json),
}

/// Returns the report of a run that `ended` says how it ended, as [`run`] describes it. For an
/// error that stopped it, the report holds the text or the object that [`outcome`] gives.
///
/// An object starts on a line of its own, so when the code left a line unfinished on standard
/// error, a line feed comes first. A program that the code started writes there too, and nothing
/// tells `run` whether it finished its last line.
pub(crate) fn report(ended: Ended, style: Style, script: Option<Source<'_>>) -> Report {
    let unfinished = ended.unfinished;
    let errors = match outcome(ended, style, script) {
        Outcome::Finished => return Report::success(),
        Outcome::Unreadable(errors) => return Report::trouble(errors),
        Outcome::Exit(status) => {
            return Report {
                status: Status::Exit(status),
                errors: String::new(),
            };
        }
        Outcome::Failed(Failure::Text(text)) => text,
        Outcome::Failed(Failure::Object(object)) => {
            let line = json::line(&object);
            if unfinished {
                format!("\n{line}")
            } else {
                line
            }
        }
    };
    Report {
        status: Status::Failure,
        errors,
    }
}

/// Returns what the run that `ended` says how it ended came to. For an error that stopped it, that
/// is the text or the object that `style` asks for, with `script` as the source that a runtime
/// error may point into, once the run has read it.
///
/// A location points into the script only when its chunk is the script's own, so an error in a
/// chunk that the script loaded with `load`, or in the code of `-e`, `-l`, or `LUNITE_INIT`, shows
/// its hint without a source line, and its object has no place. A chunk loaded under the script's
/// own name can't be told apart, so its error shows the script's line at its offsets. A precompiled
/// script holds no source, so its errors show no source line either.
pub(crate) fn outcome(ended: Ended, style: Style, script: Option<Source<'_>>) -> Outcome {
    match ended.ran {
        Ok(()) => Outcome::Finished,
        Err(Stop::Unreadable(errors)) => Outcome::Unreadable(errors),
        Err(Stop::Error(Error::Exit { status, .. })) => Outcome::Exit(status),
        Err(Stop::Uncompiled(chunk)) => Outcome::Failed(match style {
            Style::Text => Failure::Text(format!("lunite: {}", chunk.text)),
            Style::Json { seed } => Failure::Object(
                chunk
                    .object
                    .unwrap_or_else(|| json::error(&chunk.error, None, seed)),
            ),
        }),
        Err(Stop::Error(error)) => Outcome::Failed(failure(&error, style, script)),
    }
}

/// Returns the report of `error`, which stopped a run, as [`outcome`] says.
pub(crate) fn failure(error: &Error, style: Style, script: Option<Source<'_>>) -> Failure {
    match style {
        Style::Text => Failure::Text(format!("lunite: {}", describe(error, script))),
        Style::Json { seed } => Failure::Object(error_object(error, script, seed)),
    }
}

/// The source of a chunk that a runtime error's location may point into, which [`describe`] shows
/// the line of.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Source<'a> {
    /// The chunk's name, as [`lunite::Chunk::name`] gave it, such as `@main.lit`.
    pub(crate) chunk: &'a [u8],
    /// The name that the line after the message shows, such as `main.lit`.
    pub(crate) name: &'a Path,
    /// Everything that the chunk's file holds, which ends with `code`.
    pub(crate) file: &'a [u8],
    /// The code to show.
    pub(crate) code: &'a [u8],
    /// How many bytes the chunk held before `code`, such as the `return ` the prompt adds before
    /// an expression, which a location's offsets count.
    pub(crate) skip: usize,
}

impl<'a> Source<'a> {
    /// Returns the source of the script at `name`, whose chunk is named `chunk` and whose file
    /// holds `file`.
    pub(crate) fn script(name: &'a Path, chunk: &'a [u8], file: &'a [u8]) -> Self {
        Self {
            chunk,
            name,
            file,
            code: code(file),
            skip: 0,
        }
    }
}

/// Returns the one of `sources` that `error` points into, with its span there, a range of offsets
/// in the source's code. It returns `None` when the error has no location, when its location's
/// chunk is none of them, and for a precompiled chunk, which holds no source.
fn pointed<'a>(
    error: &Error,
    sources: impl IntoIterator<Item = Source<'a>>,
) -> Option<(Source<'a>, Range<u32>)> {
    let Error::Runtime(error) = error else {
        return None;
    };
    error.location.as_ref().and_then(|location| {
        sources
            .into_iter()
            .find(|source| source.chunk == location.chunk)
            .filter(|source| source.code.first() != Some(&CHUNK_START))
            .map(|source| {
                let span = offset(location.start.saturating_sub(source.skip))
                    ..offset(location.end.saturating_sub(source.skip));
                (source, span)
            })
    })
}

/// Returns the text that reports `error`: its message, as `lua` writes it, and for a runtime error,
/// where it points in the one of `sources` that [`pointed`] finds, and its hint, as
/// [`text::render_details`] writes them, each line ending with a line break.
///
/// A syntax error has no location, and shows its message alone: [`Uncompiled`] holds the text of
/// one whose code is at hand.
pub(crate) fn describe<'a>(error: &Error, sources: impl IntoIterator<Item = Source<'a>>) -> String {
    let hints = match error {
        Error::Runtime(error) => error.hint.as_slice(),
        _ => &[],
    };
    // Without a span, `render_details` reads neither the name nor the code.
    let (name, code, span) = pointed(error, sources)
        .map_or((Path::new(""), &b""[..], None), |(source, span)| {
            (source.name, source.code, Some(span))
        });
    format!("{error}\n{}", text::render_details(name, code, span, hints))
}

/// Returns the object that reports `error` in the JSON format, as [`json::error`] writes it, with
/// its place in the file of `script` when [`pointed`] finds one. The state's seed was `seed`.
fn error_object(error: &Error, script: Option<Source<'_>>, seed: u64) -> Json {
    let found = pointed(error, script).and_then(|(source, span)| {
        let start = span.start.saturating_add(skipped(source.file, source.code));
        // Only a source too long for `run` to read has no line map.
        LineMap::new(source.file)
            .ok()
            .map(|lines| Place::new(source.name, &lines, start))
    });
    json::error(error, found, seed)
}

/// Returns how many bytes `file` holds before `code`, its end: those of a byte order mark and of a
/// first line that starts with `#`, as [`code`] skips them.
fn skipped(file: &[u8], code: &[u8]) -> u32 {
    offset(file.len().saturating_sub(code.len()))
}

/// A chunk that didn't compile, with what each format reports of it.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Uncompiled {
    /// The error that compiling it gave.
    error: Error,
    /// The text format's report: the error's message, as `lua` writes it, and for a syntax error,
    /// its place in the chunk, its source line with carets, and its notes, as
    /// [`text::render_details`] writes them, each line ending with a line break.
    pub(crate) text: String,
    /// The JSON format's object of the syntax error's diagnostic, or `None` for an error that has
    /// none.
    object: Option<Json>,
}

impl Uncompiled {
    /// Returns the reports of `error`, which `code`, the end of `file`, shown as `name`, gave
    /// instead of a function.
    ///
    /// The error holds only its message, so the code is read again for the rest, under the default
    /// [`Limits`], which every chunk the binary reads is within. A precompiled chunk holds no
    /// source, and an error of the compiler's own, such as a `goto` with no label, isn't one the
    /// parser finds, so each shows its message alone, as does an error of a limit.
    pub(crate) fn new(error: Error, name: &Path, file: &[u8], code: &[u8]) -> Self {
        let is_source = matches!(error, Error::Syntax(_)) && code.first() != Some(&CHUNK_START);
        let found = is_source.then(|| first_error(code)).flatten();
        let (span, notes) = found.as_ref().map_or((None, &[][..]), |found| {
            (Some(found.span.start..found.span.end), &found.notes)
        });
        let details = text::render_details(name, code, span, notes);
        let object = found.zip(LineMap::new(file).ok()).map(|(found, lines)| {
            let skipped = skipped(file, code);
            let start = found.span.start.saturating_add(skipped);
            json::diagnostic(Place::new(name, &lines, start), &found, skipped)
        });
        Self {
            text: format!("{error}\n{details}"),
            error,
            object,
        }
    }
}

/// Returns the diagnostic of the first error of `code`, source text, or `None` when it has none.
fn first_error(code: &[u8]) -> Option<Diagnostic> {
    lex(code, SourceId::new(0), Origin::String, &Limits::default())
        .and_then(|lexed| {
            lunite_syntax::parse(code, &lexed).map(|events| {
                source_errors(&lexed, &events)
                    .first()
                    .map(SourceError::diagnostic)
            })
        })
        .ok()
        .flatten()
}

/// Returns how `error`, which stopped the chunk `code`, the end of `file`, shown as `name`, stops
/// the run: one that kept the chunk from compiling with the reports of [`Uncompiled`], and any
/// other as it is.
pub(crate) fn stopped(error: Error, name: &Path, file: &[u8], code: &[u8]) -> Stop {
    match error {
        Error::Syntax(_) => Stop::Uncompiled(Uncompiled::new(error, name, file, code)),
        other => Stop::Error(other),
    }
}

/// Converts an offset in a script's code to a `u32`, which holds every offset of a script that
/// `run` reads, as those are at most 16 MB long.
fn offset(offset: usize) -> u32 {
    u32::try_from(offset).unwrap_or(u32::MAX)
}

/// Returns the options of the state that `state` asks for: [`Options::trusted`], every library,
/// every file, and no limits, as `lua` has them, because a person runs their own code here
/// (ADR-0030), or [`Options::default`] for `--sandbox`. `--seed` sets the hash seed, and `--memory`
/// and `--instructions` each set their own limit and leave the others as they are (ADR-0084: flags
/// for the seed and the limits of `run`).
fn options(state: StateOptions) -> Options {
    let mut options = match state.trust {
        Trust::Trusted => Options::trusted(),
        Trust::Sandboxed => Options::default(),
    };
    options.hash_seed = state.seed;
    options.limits.memory = state.memory.or(options.limits.memory);
    options.limits.instructions = state.instructions.or(options.limits.instructions);
    options
}

/// Makes the state that `state` asks for, as [`options`] says, and runs `body` in it, which [`run`]
/// and the prompt give. What the state prints goes to standard output through the [`Output`] that
/// `body` gets too, what it writes to `io.stderr` and its warnings to standard error, and
/// `io.stdin` reads standard input. Dropping the state at the end runs the finalizers still
/// waiting, which may print too, unless a chunk called `os.exit` without asking to close the state,
/// or the output stopped the script: the binary then ends with no finalizer run, as `exit` ends
/// `lua`, and as `SIGPIPE` ends it.
///
/// # Errors
///
/// Returns the error of the write to standard output that failed and stopped the script, even
/// one in a finalizer at the end, in place of how the run ended.
pub(crate) fn execute(
    state: StateOptions,
    body: impl FnOnce(&mut Lua, &Output) -> Result<(), Stop>,
) -> io::Result<Ended> {
    let output = Output::default();
    let ended = execute_to(&output, state, body);
    output.take_error().map_or(Ok(ended), Err)
}

/// Does what [`execute`] does, with `output` as where the state writes, which keeps the error of a
/// write that failed. An output that [`Output::keeping`] made has none.
pub(crate) fn execute_to(
    output: &Output,
    state: StateOptions,
    body: impl FnOnce(&mut Lua, &Output) -> Result<(), Stop>,
) -> Ended {
    let options = options(state);
    let ran = Lua::new(options).map_err(Stop::Error).and_then(|mut lua| {
        let sink = output.clone();
        lua.set_output_sink(move |text| sink.write(text));
        let sink = output.clone();
        lua.set_error_sink(move |text| sink.write_error(text));
        lua.set_input_source(io::stdin());
        lua.set_warning_sink(output.warning_sink(false));
        let ran = body(&mut lua, output);
        if let Err(Stop::Error(Error::Exit { close: false, .. } | Error::Stopped)) = ran {
            // The binary ends next, and the process's end frees the state, so its finalizers
            // don't run. `os.exit` wrote what the open files' buffers held already. After a test
            // of `lunite test`, more tests can run first, and the process holds the state's memory
            // until they end.
            mem::forget(lua);
        } else {
            // The finalizers still waiting run now, and may write to the output too.
            drop(lua);
        }
        ran
    });
    Ended {
        ran,
        unfinished: output.unfinished.get(),
    }
}

/// Does in `lua`, whose sinks write to `output`, what comes before the script, in the order of
/// `lua`'s `pmain`: sets `arg`, runs `init`, the value of `LUNITE_INIT`, and takes the options as
/// [`run_options`] says. The first that fails stops the rest. [`run`] then runs the script, and the
/// prompt reads standard input.
pub(crate) fn prepare(
    lua: &mut Lua,
    output: &Output,
    program: &OsStr,
    script: &Script,
    init: Option<&OsStr>,
) -> Result<(), Stop> {
    lua.load(ARG)
        .name("=arg")
        .args(arg_values(program, script))
        .exec()
        .map_err(Stop::Error)
        .and_then(|()| init.map_or(Ok(()), |init| run_init(lua, init, mode(script.state.trust))))
        .and_then(|()| run_options(lua, output, &script.steps))
}

/// Returns the kinds of chunk that a state of `trust` reads from a file or standard input: as text
/// or as a precompiled chunk in a trusted state, as `lua` reads them, and as text only in a
/// sandboxed one, as a state made with [`Options::default`] reads every chunk. The code of `-e`
/// and `LUNITE_INIT` is always text, as `lua` reads it.
pub(crate) const fn mode(trust: Trust) -> ChunkMode {
    match trust {
        Trust::Trusted => ChunkMode::TextOrBinary,
        Trust::Sandboxed => ChunkMode::Text,
    }
}

/// Takes the options `-e`, `-l`, and `-W` in turn, as `lua`'s `runargs` does, after it turns
/// warnings off, whatever `LUNITE_INIT` did with them: `-e` runs its code in a chunk named
/// `=(command line)`, `-l` requires its module as [`require`] says, and `-W` turns warnings on.
fn run_options(lua: &mut Lua, output: &Output, steps: &[Step]) -> Result<(), Stop> {
    lua.set_warning_sink(output.warning_sink(false));
    for step in steps {
        match step {
            Step::Execute(code) => run_code(lua, code, "(command line)")?,
            Step::Require(name) => require(lua, name)?,
            Step::Warnings => lua.set_warning_sink(output.warning_sink(true)),
        }
    }
    Ok(())
}

/// Runs `code`, from the command line or the environment, in a chunk named `=` and `name`, as text.
fn run_code(lua: &mut Lua, code: &[u8], name: &str) -> Result<(), Stop> {
    lua.load(code)
        .name(format!("={name}"))
        .exec()
        .map_err(|error| stopped(error, Path::new(name), code, code))
}

/// Reads the script at `path` into `source`, unless that holds it already, compiles it in `mode`,
/// as code of the script crate `package` when it is given, and only then reads its arguments from
/// `arg`, as [`script_args`] says, and runs it with them, as `lua`'s `handle_script` does.
pub(crate) fn run_script(
    lua: &mut Lua,
    path: &Path,
    package: Option<PackageId>,
    mode: ChunkMode,
    source: &mut Option<Vec<u8>>,
) -> Result<(), Stop> {
    let file = source
        .take()
        .map_or_else(|| read(path), Ok)
        .map_err(Stop::Unreadable)?;
    let file = source.insert(file);
    let chunk = lua.load(code(file)).name(chunk_name(path)).mode(mode);
    let chunk = match package {
        Some(package) => chunk.package(package),
        None => chunk,
    };
    let function = chunk
        .into_function()
        .map_err(|error| stopped(error, path, file, code(file)))?;
    let args = script_args(lua)?;
    function
        .call::<_, _, ()>(lua, Variadic(args))
        .map_err(Stop::Error)
}

/// Runs `init`, the value of `LUNITE_INIT`, in `lua`, as `lua`'s `handle_luainit` runs
/// `LUA_INIT`: `@` and a file's name runs the file, read as `run` reads a script, in `mode`, and
/// any other value is code, whose chunk is named `=LUNITE_INIT`.
fn run_init(lua: &mut Lua, init: &OsStr, mode: ChunkMode) -> Result<(), Stop> {
    let init = init.as_encoded_bytes();
    match init.strip_prefix(b"@") {
        Some(name) => {
            let path = path_of(name);
            let file = read(&path).map_err(Stop::Unreadable)?;
            lua.load(code(&file))
                .name(chunk_name(&path))
                .mode(mode)
                .exec()
                .map_err(|error| stopped(error, &path, &file, code(&file)))
        }
        None => run_code(lua, init, "LUNITE_INIT"),
    }
}

/// Runs `-l name` in `lua`, as `lua`'s `dolibrary` does: calls the global `require`, which every
/// state has and no script changes (ADR-0098), from the host with the module's name, so that an
/// error it raises names no place in the code, and stores its first result in the global that
/// [`library_names`] names. A global that holds the result already stays as it is, so that
/// `-l string` runs, though no script may set `string`.
///
/// # Errors
///
/// Returns the errors of `require` and of the metamethods of the global table, and an error when
/// the global names a part of the standard library and the module is another value.
fn require(lua: &mut Lua, name: &[u8]) -> Result<(), Error> {
    let (global, module) = library_names(name);
    lua.globals().and_then(|globals| {
        let value: Value = globals
            .raw_get(lua, "require")
            .and_then(|require: Function| require.call(lua, bytes(module)))?;
        let held = globals.raw_get(lua, bytes(global));
        if held.as_ref() == Ok(&value) {
            return Ok(());
        }
        lua.load(SET_GLOBAL)
            .name("=(command line)")
            .args([Value::Table(globals), bytes(global), value])
            .exec()
    })
}

/// Returns the path that `name`, bytes of an environment variable's value, names: on Unix, the
/// bytes as they are.
#[cfg(unix)]
fn path_of(name: &[u8]) -> PathBuf {
    use std::os::unix::ffi::OsStrExt;
    PathBuf::from(OsStr::from_bytes(name))
}

/// Returns the path that `name`, bytes of an environment variable's value, names: on the targets
/// other than Unix, which give a value that isn't valid Unicode as WTF-8, the bytes read as UTF-8,
/// each that isn't valid as U+FFFD, so that a name that isn't valid Unicode names no file.
#[cfg(not(unix))]
fn path_of(name: &[u8]) -> PathBuf {
    PathBuf::from(String::from_utf8_lossy(name).into_owned())
}

/// Reads the file at `path`, a script or the file `LUNITE_INIT` names, as `parse` reads one: at
/// most the default source length of `lunite_syntax`'s [`Limits`], 16 MB.
///
/// # Errors
///
/// Returns the text that says why the file couldn't be read, or that it is longer than the limit,
/// as [`Stop::Unreadable`] holds it.
pub(crate) fn read(path: &Path) -> Result<Vec<u8>, String> {
    let limit = Limits::default().source_len;
    let name = format!("'{}'", path.display());
    within(parse::read(path, limit), &name, "file", limit)
}

/// Reads standard input to its end, as [`read`] reads a file: at most 16 MB.
///
/// # Errors
///
/// Returns [`Stop::Unreadable`] with the text that says why standard input couldn't be read, or
/// that it is longer than the limit.
pub(crate) fn read_stdin() -> Result<Vec<u8>, Stop> {
    let limit = Limits::default().source_len;
    within(
        parse::read_limited(io::stdin().lock(), limit),
        "standard input",
        "input",
        limit,
    )
    .map_err(Stop::Unreadable)
}

/// Returns the bytes that `read` read from `name`, a file or standard input, which is a `kind`,
/// when there are at most `limit` of them.
///
/// # Errors
///
/// Returns the text that says why `name` couldn't be read, or that it is longer than the limit.
fn within(
    read: io::Result<Vec<u8>>,
    name: &str,
    kind: &str,
    limit: u32,
) -> Result<Vec<u8>, String> {
    let source = read.map_err(|error| format!("lunite: cannot read {name}: {error}\n"))?;
    if source.len() > usize::try_from(limit).unwrap_or(usize::MAX) {
        return Err(longer(name, kind, limit));
    }
    Ok(source)
}

/// Returns the text that says that `name`, a file or standard input, which is a `kind`, is longer
/// than `limit` bytes.
pub(crate) fn longer(name: &str, kind: &str, limit: impl fmt::Display) -> String {
    format!("lunite: cannot read {name}: the {kind} is longer than the limit of {limit} bytes\n")
}

/// Returns the arguments the script gets, read back from the global `arg` as `lua`'s `pushargs`
/// reads them, since `LUNITE_INIT`, `-e`, and `-l` may have changed it: the values at 1 up to
/// `#arg`, without it, as `#` counts from 0 (ADR-0023), read raw.
///
/// # Errors
///
/// Returns `pushargs`'s errors, `'arg' is not a table` when `arg` isn't a table,
/// `object length is not an integer` when its `__len` gives something else, and
/// `stack overflow (too many arguments to script)` for more than [`MAX_ARGS`] arguments, and the
/// error of a `__len` or a `__index` of the global table that fails.
fn script_args(lua: &mut Lua) -> Result<Vec<Value>, Error> {
    let Value::Table(arg) = lua.load("return arg").name("=arg").eval()? else {
        return Err(Error::runtime("'arg' is not a table"));
    };
    let length = lua
        .load("return #...")
        .name("=arg")
        .args([Value::Table(arg.clone())])
        .eval()?;
    let Value::Integer(length) = length else {
        return Err(Error::runtime("object length is not an integer"));
    };
    if length.saturating_sub(1) > MAX_ARGS {
        return Err(Error::runtime(
            "stack overflow (too many arguments to script)",
        ));
    }
    (1..length).map(|key| arg.raw_get(lua, key)).collect()
}

/// Returns the global and the module that `name`, the argument of `-l`, names, as `lua`'s
/// `dolibrary` reads it: `g=mod` names the global `g` and the module `mod`, and `mod` names both,
/// less a version after its first `-` in the global's name, so `-l mod-v1` stores
/// `require("mod-v1")` in `mod`.
fn library_names(name: &[u8]) -> (&[u8], &[u8]) {
    match name.iter().position(|&byte| byte == b'=') {
        Some(end) => (&name[..end], &name[end + 1..]),
        None => {
            let global = name
                .iter()
                .position(|&byte| byte == b'-')
                .map_or(name, |end| &name[..end]);
            (global, name)
        }
    }
}

/// Returns the part of `source`, a script's file, that is code, as PUC-Rio's `luaL_loadfilex`
/// reads a file: after a UTF-8 byte order mark, and after a first line that starts with `#`, such
/// as a `#!` line. Source text starts at the line feed that ends that line, which keeps each line's
/// number, as the lexer's `Origin::File` reads a file for `parse`, and a precompiled chunk after
/// it, which starts with the byte 27.
pub(crate) fn code(source: &[u8]) -> &[u8] {
    let code = source.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(source);
    if code.first() == Some(&b'#') {
        let end = code
            .iter()
            .position(|&byte| byte == b'\n')
            .unwrap_or(code.len());
        let rest = &code[end..];
        match rest.get(1) {
            Some(&CHUNK_START) => &rest[1..],
            _ => rest,
        }
    } else {
        code
    }
}

/// Returns what the chunk [`ARG`] gets: the script's position among the command-line arguments,
/// counted from the program's name at 0, or 0 without a script, then each argument, the program's
/// name first.
fn arg_values(program: &OsStr, script: &Script) -> Vec<Value> {
    let position = match script.path {
        Some(_) => i64::try_from(script.before.len()).map_or(i64::MAX, |before| before + 1),
        None => 0,
    };
    iter::once(Value::Integer(position))
        .chain(iter::once(string(program)))
        .chain(script.before.iter().map(string))
        .chain(script.path.iter().map(string))
        .chain(script.args.iter().map(string))
        .collect()
}

/// Returns `arg` as a Lua string of its bytes as the operating system gives them: on Unix, the
/// bytes themselves, and on Windows, WTF-8, which is UTF-8 for any name that is valid Unicode.
fn string(arg: impl AsRef<OsStr>) -> Value {
    bytes(arg.as_ref().as_encoded_bytes())
}

/// Returns `bytes` as a Lua string.
fn bytes(bytes: &[u8]) -> Value {
    Value::String(bytes.to_vec())
}

/// Returns the chunk name of the script at `path`: `@` and the path, as `lua` names a script, so
/// messages name it as the command line does, such as `main.lit:3:`.
pub(crate) fn chunk_name(path: &Path) -> Vec<u8> {
    [b"@", path.as_os_str().as_encoded_bytes()].concat()
}

/// The process's standard output and standard error, as the state's sinks and the prompt write to
/// them, or what takes their place for a test. It keeps the error of a write to standard output that
/// failed, and whether the last line on standard error is finished.
#[derive(Clone, Debug, Default)]
pub(crate) struct Output {
    /// The error of the write to standard output that failed, if one did.
    error: Rc<RefCell<Option<io::Error>>>,
    /// Whether the last byte that the state wrote to standard error isn't a line feed.
    unfinished: Rc<Cell<bool>>,
    /// What keeps the text for both streams, in the order that the state writes it, when it doesn't
    /// go to the process's own.
    kept: Option<Rc<RefCell<Kept>>>,
}

impl Output {
    /// Returns an output that writes to neither stream and adds to `kept` instead.
    pub(crate) fn keeping(kept: &Rc<RefCell<Kept>>) -> Self {
        Self {
            kept: Some(Rc::clone(kept)),
            ..Self::default()
        }
    }

    /// Writes `text`, a piece of what `print` writes, to standard output, and returns whether the
    /// script goes on. Standard output writes each line once it ends, and `print` ends each call
    /// with a line feed, so each `print` shows at once, as `lua` flushes after each.
    ///
    /// A write that fails, such as to a pipe whose reader has closed, keeps its error, which
    /// [`execute`] returns, and stops the script with [`Error::Stopped`], as `SIGPIPE` ends `lua`
    /// when its reader closes: a script that went on would print to no one, or loop forever
    /// (ADR-0079).
    pub(crate) fn write(&self, text: &[u8]) -> ControlFlow<()> {
        if let Some(kept) = &self.kept {
            kept.borrow_mut().add(text);
            return ControlFlow::Continue(());
        }
        match io::stdout().write_all(text) {
            Ok(()) => ControlFlow::Continue(()),
            Err(error) => {
                *self.error.borrow_mut() = Some(error);
                ControlFlow::Break(())
            }
        }
    }

    /// Returns the error of the write to standard output that failed, if one did.
    fn take_error(&self) -> Option<io::Error> {
        self.error.take()
    }

    /// Writes `text`, what the script writes to `io.stderr` or a warning, to standard error, which
    /// is the last place to report anything, so what can't be written there is lost, as C's
    /// `stderr` loses it.
    fn write_error(&self, text: &[u8]) {
        if let Some(kept) = &self.kept {
            kept.borrow_mut().add(text);
            return;
        }
        let _ = io::stderr().write_all(text);
        if let Some(last) = text.last() {
            self.unfinished.set(*last != b'\n');
        }
    }

    /// Returns a warning sink that writes to standard error as [`Warnings`] says, with warnings on
    /// when `on` says so. `-W` sets a new sink with warnings on, as `lua`'s `-W` warns `@on`.
    fn warning_sink(&self, on: bool) -> impl FnMut(&[u8]) + use<> {
        let output = self.clone();
        let mut warnings = Warnings { on };
        move |warning| {
            // A list takes any bytes, so writing to it can't fail.
            let mut text = Vec::new();
            let _ = warnings.warn(warning, &mut text);
            output.write_error(&text);
        }
    }
}

/// Whether warnings are on, which `-W` and the warnings `@on` and `@off` decide, as `lua` decides.
#[derive(Debug)]
struct Warnings {
    on: bool,
}

impl Warnings {
    /// Takes `warning` as `lua` does: `@on` and `@off` turn warnings on and off, any other warning
    /// that starts with `@` is ignored, and the rest go to `err` while warnings are on, after
    /// `Lua warning: ` and before a line feed, in one write.
    ///
    /// # Errors
    ///
    /// Returns the error of a write to `err` that fails.
    fn warn(&mut self, warning: &[u8], err: &mut impl Write) -> io::Result<()> {
        match warning {
            b"@on" => self.on = true,
            b"@off" => self.on = false,
            [b'@', ..] => {}
            _ if self.on => err.write_all(&[b"Lua warning: ", warning, b"\n"].concat())?,
            _ => {}
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use std::ffi::{OsStr, OsString};
    use std::path::PathBuf;

    use lunite::{Libraries, Limits, Value};

    use super::{
        Format, Script, StateOptions, Step, Trust, Warnings, arg_values, chunk_name, code,
        library_names, options,
    };

    #[test]
    fn sets_the_seed_and_only_the_limits_that_the_options_give() {
        for (trust, libraries, limits) in [
            (Trust::Trusted, Libraries::ALL, Limits::none()),
            (Trust::Sandboxed, Libraries::SAFE, Limits::default()),
        ] {
            let state = StateOptions {
                trust,
                ..StateOptions::default()
            };
            for (state, seed, limits) in [
                (state, None, limits),
                (
                    StateOptions {
                        seed: Some(7),
                        ..state
                    },
                    Some(7),
                    limits,
                ),
                (
                    StateOptions {
                        memory: Some(1_000_000),
                        ..state
                    },
                    None,
                    limits.memory(1_000_000),
                ),
                (
                    StateOptions {
                        instructions: Some(1000),
                        ..state
                    },
                    None,
                    limits.instructions(1000),
                ),
            ] {
                let options = options(state);
                assert_eq!(
                    (options.libraries, options.hash_seed, options.limits),
                    (libraries, seed, limits),
                    "{state:?}"
                );
            }
        }
    }

    #[test]
    fn reads_a_file_without_a_first_line_or_mark_whole() {
        assert_eq!(code(b"print(1)\n"), b"print(1)\n");
        assert_eq!(code(b""), b"");
        assert_eq!(code(b" #x\n"), b" #x\n");
    }

    #[test]
    fn skips_a_first_line_that_starts_with_a_hash_but_keeps_its_line_feed() {
        assert_eq!(code(b"#!/usr/bin/env lunite\nprint(1)\n"), b"\nprint(1)\n");
        assert_eq!(code(b"#\r\nprint(1)"), b"\nprint(1)");
        assert_eq!(code(b"# no line feed"), b"");
    }

    #[test]
    fn skips_the_line_feed_of_a_first_line_that_a_precompiled_chunk_follows() {
        assert_eq!(code(b"#!x\n\x1bLunite\x01"), b"\x1bLunite\x01");
        assert_eq!(code(b"#!x\n\x1b"), b"\x1b");
        assert_eq!(code(b"#!x\n"), b"\n");
        assert_eq!(code(b"\x1bLunite"), b"\x1bLunite");
    }

    #[test]
    fn skips_a_byte_order_mark_and_then_a_first_line() {
        assert_eq!(code(b"\xEF\xBB\xBFprint(1)"), b"print(1)");
        assert_eq!(code(b"\xEF\xBB\xBF#!x\nprint(1)"), b"\nprint(1)");
        assert_eq!(code(b"\xEF\xBB#x\n"), b"\xEF\xBB#x\n");
    }

    fn string(text: &str) -> Value {
        Value::String(text.as_bytes().to_vec())
    }

    #[test]
    fn gives_the_arg_chunk_the_script_s_position_and_every_argument() {
        let script = Script {
            steps: vec![Step::Warnings],
            state: StateOptions::default(),
            format: Format::Text,
            before: vec![OsString::from("run"), OsString::from("-W")],
            path: Some(PathBuf::from("main.lit")),
            args: vec![OsString::from("a"), OsString::from("")],
        };
        assert_eq!(
            arg_values(OsStr::new("lunite"), &script),
            [
                Value::Integer(3),
                string("lunite"),
                string("run"),
                string("-W"),
                string("main.lit"),
                string("a"),
                string(""),
            ]
        );
    }

    #[test]
    fn puts_the_program_s_name_at_0_without_a_script() {
        let script = Script {
            steps: vec![Step::Execute(b"print(1)".to_vec())],
            state: StateOptions {
                trust: Trust::Sandboxed,
                ..StateOptions::default()
            },
            format: Format::Text,
            before: vec![
                OsString::from("run"),
                OsString::from("-e"),
                OsString::from("print(1)"),
            ],
            path: None,
            args: vec![],
        };
        assert_eq!(
            arg_values(OsStr::new("lunite"), &script),
            [
                Value::Integer(0),
                string("lunite"),
                string("run"),
                string("-e"),
                string("print(1)"),
            ]
        );
    }

    #[test]
    fn reads_the_global_and_the_module_of_l_as_lua_does() {
        for (name, global, module) in [
            ("m", "m", "m"),
            ("g=m", "g", "m"),
            ("m-v1.2", "m", "m-v1.2"),
            ("m-a-b", "m", "m-a-b"),
            ("g-1=m-2", "g-1", "m-2"),
            ("g=m=n", "g", "m=n"),
            ("=m", "", "m"),
            ("-m", "", "-m"),
            ("", "", ""),
        ] {
            assert_eq!(
                library_names(name.as_bytes()),
                (global.as_bytes(), module.as_bytes()),
                "{name:?}"
            );
        }
    }

    #[test]
    fn names_a_script_s_chunk_by_its_path() {
        assert_eq!(chunk_name(&PathBuf::from("dir/main.lit")), b"@dir/main.lit");
    }

    #[test]
    fn writes_warnings_as_lua_does() {
        let mut err = Vec::new();
        let mut warnings = Warnings { on: false };
        for warning in [
            &b"hidden"[..],
            b"@on",
            b"first",
            b"@off",
            b"hidden",
            b"@on",
            b"@other",
            b"@",
            b"second",
        ] {
            warnings
                .warn(warning, &mut err)
                .expect("a list takes any bytes");
        }
        assert_eq!(
            String::from_utf8_lossy(&err),
            "Lua warning: first\nLua warning: second\n"
        );
    }

    #[test]
    fn returns_the_error_of_a_warning_that_cannot_be_written() {
        let mut full: &mut [u8] = &mut [];
        let mut warnings = Warnings { on: true };
        assert_eq!(
            warnings
                .warn(b"lost", &mut full)
                .map_err(|error| error.kind()),
            Err(std::io::ErrorKind::WriteZero)
        );
    }
}
