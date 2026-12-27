//! The command line: [`parse`] reads the arguments into the [`Command`] they ask for, or into the
//! [`Usage`] error that says what is wrong with them, and [`USAGE`] is the help text. A command
//! that runs a script reads it into a [`Script`], and `lunite` without a command reads its
//! options into a [`Prompt`].
//!
//! Lunite uses no third-party argument parser (ADR-0002), so this module is the binary's
//! own. It reads `OsString`s, because an argument, such as a file's name, need not be valid
//! UTF-8.

use std::ffi::{OsStr, OsString};
use std::fmt;
use std::path::PathBuf;

/// The help text, which `--help` prints, and a usage error prints after its message.
pub(crate) const USAGE: &str = "\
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

/// What the command line asks for.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Command {
    /// Print the help text.
    Help,
    /// Start the interactive prompt, or run standard input as a script, as `lunite` without a
    /// command does (ADR-0033: an interactive prompt in M3).
    Prompt(Prompt),
    /// Run a script, as PUC-Rio's `lua` runs one.
    Run(Script),
    /// Report the syntax errors of a file, and print its lossless tree when asked.
    Parse {
        /// The file to read.
        path: PathBuf,
        /// Whether to print the file's lossless tree before its errors.
        tree: bool,
        /// How to report the errors.
        format: Format,
    },
    /// Do something that the current folder decides, such as with the script crate it is in.
    Crate(CrateCommand),
    /// Print the page of a diagnostic code, which this is, as the command line gives it.
    Explain(OsString),
    /// Print the page on how Lunite differs from Lua and from Python.
    Primer,
}

/// What the command line asks for that the current folder decides: something of the script crate
/// that is there or will be, or the tests, which are in the crate or in the folder itself.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum CrateCommand {
    /// Run the program of the crate that the current folder is in, `src/main.lit`.
    Run {
        /// The command line, whose `path` is `None`, because the crate gives the script.
        script: Script,
        /// How to ask Cargo for the crate.
        cargo: CargoOptions,
    },
    /// Run tests, those of the crate that the current folder is in, those in the folder itself, or
    /// those that the command line names.
    Test(Tests),
    /// Create a crate in a new folder, whose path this is.
    New(PathBuf),
    /// Make the current folder a crate.
    Init,
    /// Write the `src/scripts.rs` of the crate that the current folder is in.
    Sync(CargoOptions),
}

/// A script to run, and the command line around it, which `arg` holds.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Script {
    /// The options `-e`, `-l`, and `-W`, which take effect before the script, in the order the
    /// command line gives them, as PUC-Rio's `lua` handles them.
    pub(crate) steps: Vec<Step>,
    /// The state the script runs in.
    pub(crate) state: StateOptions,
    /// How to report the error that stops the script.
    pub(crate) format: Format,
    /// The arguments before the script, from the command's name on, such as `run` and `-W`, or
    /// every argument when there is no script.
    pub(crate) before: Vec<OsString>,
    /// The script, as the command line names it, or `None` when `-e` gives code to run without
    /// one, or when the script is the program of a script crate.
    pub(crate) path: Option<PathBuf>,
    /// The arguments after the script, which the script gets.
    pub(crate) args: Vec<OsString>,
}

/// The tests to run, and how.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Tests {
    /// The files that the command line names, or none, for those directly in `tests/`.
    pub(crate) paths: Vec<PathBuf>,
    /// The state that each test runs in. It is a trusted one, as `lunite run` gives a script, since
    /// no option of `test` chooses another.
    pub(crate) state: StateOptions,
    /// How to report each test.
    pub(crate) format: Format,
    /// How to ask Cargo for the crate, when there is one.
    pub(crate) cargo: CargoOptions,
}

/// How `run` and `parse` report errors, and `test` how each test ended, which `--format` chooses (ADR-0084: the errors of `run` as
/// JSON on standard error).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Format {
    /// `text`: lines for a person to read.
    #[default]
    Text,
    /// `json`: one JSON object on a line of its own for each error, for a program to read.
    Json,
}

/// How a command asks Cargo for the crates of a project. Both options go to Cargo as they are.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct CargoOptions {
    /// `--locked`: fail instead of changing `Cargo.lock`, or the crate's `src/scripts.rs`.
    pub(crate) locked: bool,
    /// `--offline`: start no network operation.
    pub(crate) offline: bool,
}

/// What `lunite` without a command runs, which its options choose.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Prompt {
    /// When the prompt starts, which `-i` chooses.
    pub(crate) start: Start,
    /// The state the code runs in.
    pub(crate) state: StateOptions,
    /// Every argument, which `arg` holds after the program's name, as `lua` puts them when it
    /// runs no script.
    pub(crate) args: Vec<OsString>,
}

/// When `lunite` without a command starts the prompt.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Start {
    /// When standard input is a terminal; otherwise it runs standard input as a script, as
    /// PUC-Rio's `lua` does.
    OnTerminal,
    /// Whatever standard input is, as `-i` asks, as `lua -i` does.
    Always,
}

/// An option of `run` that takes effect before the script.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Step {
    /// `-e`: run this code, the bytes after `-e` or the next argument.
    Execute(Vec<u8>),
    /// `-l`: require a module into a global, as `mod` or `g=mod` names them.
    Require(Vec<u8>),
    /// `-W`: turn warnings on.
    Warnings,
}

/// The state that code runs in, which options of `run`, and of `lunite` without a command, choose.
/// Without them, it is a trusted state with a random seed and no limits.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct StateOptions {
    /// What the state grants, and its limits, which `--sandbox` chooses.
    pub(crate) trust: Trust,
    /// `--seed`: the seed of the state's string hashes, which fixes the order of a table's keys and
    /// the numbers of `math.random`, or `None` for a random one.
    pub(crate) seed: Option<u64>,
    /// `--memory`: the most bytes the state may hold, or `None` for the limit that `trust` gives.
    pub(crate) memory: Option<u64>,
    /// `--instructions`: the most instructions and work units of each call into the state, or
    /// `None` for the limit that `trust` gives.
    pub(crate) instructions: Option<u64>,
}

/// The state a script runs in (ADR-0030: finite limits by default, with `Options::trusted()` for
/// `run`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Trust {
    /// A state made with `Options::trusted()`: every library, every file, and no limits, as `lua`
    /// has them, because a person runs their own script.
    #[default]
    Trusted,
    /// A state made with `Options::default()`, which `--sandbox` asks for: the safe libraries, no
    /// file, and finite limits.
    Sandboxed,
}

/// What is wrong with a command line.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Usage {
    /// The first argument names no command.
    UnknownCommand(OsString),
    /// An argument that starts with `-` names no option of its command.
    UnknownOption(OsString),
    /// An option of `run` that takes an argument, which the enum holds, has none after it, or for
    /// `-e` or `-l`, one that starts with `-`.
    MissingArgument(&'static str),
    /// The argument of `--seed`, `--memory`, or `--instructions`, which the enum holds, isn't a
    /// whole number in decimal that a `u64` holds.
    NotANumber(&'static str, OsString),
    /// The argument of `--format`, which the enum holds, names no format.
    UnknownFormat(OsString),
    /// `parse` has no file to read.
    NoFile,
    /// `run` has no script to run, and the current folder is in no script crate.
    NoScript,
    /// `new` has no path for the crate.
    NoPath,
    /// `explain` has no code.
    NoCode,
    /// The argument of `explain`, which the enum holds, is no diagnostic code.
    UnknownCode(OsString),
    /// An argument comes after the file that `parse` reads.
    ExtraArgument(OsString),
    /// An argument comes after the path that `new` creates.
    ExtraPath(OsString),
    /// An argument comes after the code that `explain` prints the page of.
    ExtraCode(OsString),
    /// An argument that isn't an option comes after `primer`.
    PrimerArgument(OsString),
    /// An argument that isn't an option comes after `init` or `sync`, which the enum holds.
    CrateArgument(&'static str, OsString),
    /// An argument that isn't an option comes among the options of the prompt.
    PromptArgument(OsString),
}

impl fmt::Display for Usage {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnknownCommand(name) => write!(f, "unknown command '{}'", name.display()),
            Self::UnknownOption(name) => write!(f, "unknown option '{}'", name.display()),
            Self::MissingArgument(option) => write!(f, "option '{option}' needs an argument"),
            Self::NotANumber(option, argument) => write!(
                f,
                "option '{option}' needs a whole number from 0 to {}, not '{}'",
                u64::MAX,
                argument.display()
            ),
            Self::UnknownFormat(argument) => write!(
                f,
                "option '--format' needs 'text' or 'json', not '{}'",
                argument.display()
            ),
            Self::NoFile => f.write_str("no file to parse"),
            Self::NoScript => f.write_str("no script to run"),
            Self::NoPath => f.write_str("no path for the new crate"),
            Self::NoCode => f.write_str("no code to explain"),
            Self::UnknownCode(code) => write!(f, "unknown code '{}'", code.display()),
            Self::ExtraArgument(argument) => write!(
                f,
                "unexpected argument '{}': parse reads one file",
                argument.display()
            ),
            Self::ExtraPath(argument) => write!(
                f,
                "unexpected argument '{}': new creates one crate",
                argument.display()
            ),
            Self::ExtraCode(argument) => write!(
                f,
                "unexpected argument '{}': explain prints the page of one code",
                argument.display()
            ),
            Self::PrimerArgument(argument) => write!(
                f,
                "unexpected argument '{}': primer prints one page",
                argument.display()
            ),
            Self::CrateArgument(command, argument) => write!(
                f,
                "unexpected argument '{}': {command} works on the crate of the current folder",
                argument.display()
            ),
            Self::PromptArgument(argument) => write!(
                f,
                "unexpected argument '{}': the prompt takes no file",
                argument.display()
            ),
        }
    }
}

/// Reads the command from `args`, the arguments after the program's name.
///
/// # Errors
///
/// Returns the [`Usage`] error that says what is wrong when `args` ask for no command this
/// binary has.
pub(crate) fn parse(args: &[OsString]) -> Result<Command, Usage> {
    let Some((first, rest)) = args.split_first() else {
        return prompt_command(args);
    };
    match first.to_str() {
        Some("run") => run_command(args),
        Some("test") => test_command(rest),
        Some("parse") => parse_command(rest),
        Some("new") => new_command(rest),
        Some("init") => init_command(rest),
        Some("sync") => sync_command(rest),
        Some("explain") => explain_command(rest),
        Some("primer") => primer_command(rest),
        Some("-h" | "--help") => Ok(Command::Help),
        Some("-i" | "--sandbox" | "--seed" | "--memory" | "--instructions") => prompt_command(args),
        _ if is_option(first) => Err(Usage::UnknownOption(first.clone())),
        _ => Err(Usage::UnknownCommand(first.clone())),
    }
}

/// Reads the arguments of `lunite` without a command, which are all options: `-i` and those that
/// choose the state, in any order, each as often as given, or `--help`.
fn prompt_command(args: &[OsString]) -> Result<Command, Usage> {
    let mut start = Start::OnTerminal;
    let mut state = StateOptions::default();
    let mut position = 0;
    while let Some(arg) = args.get(position) {
        match arg.to_str() {
            Some("-i") => start = Start::Always,
            Some("--sandbox") => state.trust = Trust::Sandboxed,
            Some("--seed") => state.seed = Some(number(args, &mut position, "--seed")?),
            Some("--memory") => state.memory = Some(number(args, &mut position, "--memory")?),
            Some("--instructions") => {
                state.instructions = Some(number(args, &mut position, "--instructions")?);
            }
            Some("-h" | "--help") => return Ok(Command::Help),
            _ if is_option(arg) => return Err(Usage::UnknownOption(arg.clone())),
            _ => return Err(Usage::PromptArgument(arg.clone())),
        }
        position += 1;
    }
    Ok(Command::Prompt(Prompt {
        start,
        state,
        args: args.to_vec(),
    }))
}

/// Reads the arguments of `parse`: `--tree`, `--format`, and the file, in any order. After `--`,
/// every argument is a file, so `parse -- --tree` reads a file named `--tree`.
fn parse_command(args: &[OsString]) -> Result<Command, Usage> {
    let mut tree = false;
    let mut format = Format::default();
    let mut path = None;
    let mut options = true;
    let mut position = 0;
    while let Some(arg) = args.get(position) {
        match arg.to_str() {
            Some("--") if options => options = false,
            Some("--tree") if options => tree = true,
            Some("--format") if options => format = format_argument(args, &mut position)?,
            Some("-h" | "--help") if options => return Ok(Command::Help),
            _ if options && is_option(arg) => return Err(Usage::UnknownOption(arg.clone())),
            _ if path.is_none() => path = Some(PathBuf::from(arg)),
            _ => return Err(Usage::ExtraArgument(arg.clone())),
        }
        position += 1;
    }
    path.map(|path| Command::Parse { path, tree, format })
        .ok_or(Usage::NoFile)
}

/// Reads the arguments of `test`: its options and the paths of the tests, in any order. After `--`,
/// every argument is a path, so `test -- --seed` runs a file named `--seed`.
fn test_command(args: &[OsString]) -> Result<Command, Usage> {
    let mut tests = Tests {
        paths: Vec::new(),
        state: StateOptions::default(),
        format: Format::default(),
        cargo: CargoOptions::default(),
    };
    let mut options = true;
    let mut position = 0;
    while let Some(arg) = args.get(position) {
        match arg.to_str() {
            Some("--") if options => options = false,
            Some("--seed") if options => {
                tests.state.seed = Some(number(args, &mut position, "--seed")?);
            }
            Some("--memory") if options => {
                tests.state.memory = Some(number(args, &mut position, "--memory")?);
            }
            Some("--instructions") if options => {
                tests.state.instructions = Some(number(args, &mut position, "--instructions")?);
            }
            Some("--format") if options => tests.format = format_argument(args, &mut position)?,
            Some("--locked") if options => tests.cargo.locked = true,
            Some("--offline") if options => tests.cargo.offline = true,
            Some("-h" | "--help") if options => return Ok(Command::Help),
            _ if options && is_option(arg) => return Err(Usage::UnknownOption(arg.clone())),
            _ => tests.paths.push(PathBuf::from(arg)),
        }
        position += 1;
    }
    Ok(Command::Crate(CrateCommand::Test(tests)))
}

/// Reads the arguments of `new`: the path of the crate to create. After `--`, every argument is a
/// path.
fn new_command(args: &[OsString]) -> Result<Command, Usage> {
    let mut path = None;
    let mut options = true;
    for arg in args {
        match arg.to_str() {
            Some("--") if options => options = false,
            Some("-h" | "--help") if options => return Ok(Command::Help),
            _ if options && is_option(arg) => return Err(Usage::UnknownOption(arg.clone())),
            _ if path.is_none() => path = Some(PathBuf::from(arg)),
            _ => return Err(Usage::ExtraPath(arg.clone())),
        }
    }
    path.map(|path| Command::Crate(CrateCommand::New(path)))
        .ok_or(Usage::NoPath)
}

/// Reads the arguments of `init`, which takes none but `--help`.
fn init_command(args: &[OsString]) -> Result<Command, Usage> {
    match args.first() {
        None => Ok(Command::Crate(CrateCommand::Init)),
        Some(arg) if arg == "-h" || arg == "--help" => Ok(Command::Help),
        Some(arg) if is_option(arg) => Err(Usage::UnknownOption(arg.clone())),
        Some(arg) => Err(Usage::CrateArgument("init", arg.clone())),
    }
}

/// Reads the arguments of `sync`, which are all options: `--locked` and `--offline`, in any order,
/// each as often as given, or `--help`.
fn sync_command(args: &[OsString]) -> Result<Command, Usage> {
    let mut cargo = CargoOptions::default();
    for arg in args {
        match arg.to_str() {
            Some("--locked") => cargo.locked = true,
            Some("--offline") => cargo.offline = true,
            Some("-h" | "--help") => return Ok(Command::Help),
            _ if is_option(arg) => return Err(Usage::UnknownOption(arg.clone())),
            _ => return Err(Usage::CrateArgument("sync", arg.clone())),
        }
    }
    Ok(Command::Crate(CrateCommand::Sync(cargo)))
}

/// Reads the arguments of `explain`: one diagnostic code, or `--help`. No code starts with `-`.
fn explain_command(args: &[OsString]) -> Result<Command, Usage> {
    let mut code = None;
    for arg in args {
        match arg.to_str() {
            Some("-h" | "--help") => return Ok(Command::Help),
            _ if is_option(arg) => return Err(Usage::UnknownOption(arg.clone())),
            _ if code.is_none() => code = Some(arg.clone()),
            _ => return Err(Usage::ExtraCode(arg.clone())),
        }
    }
    code.map(Command::Explain).ok_or(Usage::NoCode)
}

/// Reads the arguments of `primer`, which takes none but `--help`.
fn primer_command(args: &[OsString]) -> Result<Command, Usage> {
    match args.first() {
        None => Ok(Command::Primer),
        Some(arg) if arg == "-h" || arg == "--help" => Ok(Command::Help),
        Some(arg) if is_option(arg) => Err(Usage::UnknownOption(arg.clone())),
        Some(arg) => Err(Usage::PrimerArgument(arg.clone())),
    }
}

/// Reads the arguments of `run`, which `args` starts with: its options, then the script, then the
/// arguments the script gets, whatever they look like. After `--`, the next argument is the
/// script, so `run -- -W` runs a script named `-W`.
///
/// `-e` and `-l` take the rest of their argument, as in `-eprint(1)`, or else the next argument,
/// which must not start with `-`, as PUC-Rio's `lua` reads them. `--seed`, `--memory`, and
/// `--instructions` take the next argument, a number, and `--format` takes it as a format's name.
/// Of an option given twice, the last counts.
///
/// Without a script, an `-e` runs its code alone, as in `lua`, and without either, `run` runs the
/// program of a script crate. Only that asks Cargo for anything, so `--locked` and `--offline`
/// change nothing elsewhere.
fn run_command(args: &[OsString]) -> Result<Command, Usage> {
    let mut steps = Vec::new();
    let mut state = StateOptions::default();
    let mut format = Format::default();
    let mut cargo = CargoOptions::default();
    let mut position = 1;
    let script = loop {
        let Some(arg) = args.get(position) else {
            break None;
        };
        match arg.as_encoded_bytes() {
            b"--" => break args.get(position + 1).map(|_| position + 1),
            b"-W" => steps.push(Step::Warnings),
            b"--sandbox" => state.trust = Trust::Sandboxed,
            b"--seed" => state.seed = Some(number(args, &mut position, "--seed")?),
            b"--memory" => state.memory = Some(number(args, &mut position, "--memory")?),
            b"--instructions" => {
                state.instructions = Some(number(args, &mut position, "--instructions")?);
            }
            b"--format" => format = format_argument(args, &mut position)?,
            b"--locked" => cargo.locked = true,
            b"--offline" => cargo.offline = true,
            b"-h" | b"--help" => return Ok(Command::Help),
            [b'-', b'e', rest @ ..] => {
                let code = option_argument(args, &mut position, rest)
                    .ok_or(Usage::MissingArgument("-e"))?;
                steps.push(Step::Execute(code.to_vec()));
            }
            [b'-', b'l', rest @ ..] => {
                let name = option_argument(args, &mut position, rest)
                    .ok_or(Usage::MissingArgument("-l"))?;
                steps.push(Step::Require(name.to_vec()));
            }
            _ if is_option(arg) => return Err(Usage::UnknownOption(arg.clone())),
            _ => break Some(position),
        }
        position += 1;
    };
    let runs_code = steps.iter().any(|step| matches!(step, Step::Execute(_)));
    let (before, rest) = args.split_at(script.unwrap_or(args.len()));
    let (path, args) = match rest.split_first() {
        Some((path, args)) => (Some(PathBuf::from(path)), args.to_vec()),
        None => (None, Vec::new()),
    };
    let script = Script {
        steps,
        state,
        format,
        before: before.to_vec(),
        path,
        args,
    };
    Ok(if script.path.is_some() || runs_code {
        Command::Run(script)
    } else {
        Command::Crate(CrateCommand::Run { script, cargo })
    })
}

/// Returns the argument of the option at `position` in `args`, `-e` or `-l`: `rest`, the bytes
/// after the option's name, or when there are none, the next argument, at which it leaves
/// `position`. It returns `None` when there is no next argument, or the next starts with `-`.
fn option_argument<'a>(
    args: &'a [OsString],
    position: &mut usize,
    rest: &'a [u8],
) -> Option<&'a [u8]> {
    if !rest.is_empty() {
        return Some(rest);
    }
    *position += 1;
    args.get(*position)
        .map(|arg| arg.as_encoded_bytes())
        .filter(|arg| arg.first() != Some(&b'-'))
}

/// Returns the number after `option`, the option at `position` in `args`, and leaves `position` at
/// it. Only digits are a number, so a sign, a decimal point, or a space is an error.
///
/// # Errors
///
/// Returns [`Usage::MissingArgument`] when nothing follows the option, and [`Usage::NotANumber`]
/// when what follows isn't a number that a `u64` holds.
fn number(args: &[OsString], position: &mut usize, option: &'static str) -> Result<u64, Usage> {
    *position += 1;
    let arg = args.get(*position).ok_or(Usage::MissingArgument(option))?;
    arg.to_str()
        .filter(|text| text.bytes().all(|byte| byte.is_ascii_digit()))
        .and_then(|text| text.parse().ok())
        .ok_or_else(|| Usage::NotANumber(option, arg.clone()))
}

/// Returns the format that the argument after `--format`, the option at `position` in `args`,
/// names, and leaves `position` at it.
///
/// # Errors
///
/// Returns [`Usage::MissingArgument`] when nothing follows the option, and [`Usage::UnknownFormat`]
/// when what follows names no format.
fn format_argument(args: &[OsString], position: &mut usize) -> Result<Format, Usage> {
    *position += 1;
    let arg = args
        .get(*position)
        .ok_or(Usage::MissingArgument("--format"))?;
    match arg.to_str() {
        Some("text") => Ok(Format::Text),
        Some("json") => Ok(Format::Json),
        _ => Err(Usage::UnknownFormat(arg.clone())),
    }
}

/// Returns whether `arg` reads as an option: `-` and at least one more byte. A lone `-` is a
/// file's name.
fn is_option(arg: &OsStr) -> bool {
    matches!(arg.as_encoded_bytes(), [b'-', _, ..])
}

#[cfg(test)]
mod tests {
    use std::ffi::OsString;
    use std::path::PathBuf;

    use super::{
        CargoOptions, Command, CrateCommand, Format, Prompt, Script, Start, StateOptions, Step,
        Tests, Trust, Usage, parse,
    };

    fn parse_args(args: &[&str]) -> Result<Command, Usage> {
        let args: Vec<OsString> = args.iter().map(OsString::from).collect();
        parse(&args)
    }

    fn os_strings(args: &[&str]) -> Vec<OsString> {
        args.iter().map(OsString::from).collect()
    }

    /// The state that `--sandbox` alone asks for.
    fn sandboxed() -> StateOptions {
        StateOptions {
            trust: Trust::Sandboxed,
            ..StateOptions::default()
        }
    }

    fn run_script(steps: Vec<Step>, before: &[&str], path: &str, args: &[&str]) -> Command {
        Command::Run(Script {
            steps,
            state: StateOptions::default(),
            format: Format::Text,
            before: os_strings(before),
            path: Some(PathBuf::from(path)),
            args: os_strings(args),
        })
    }

    fn execute(code: &str) -> Step {
        Step::Execute(code.as_bytes().to_vec())
    }

    fn require(name: &str) -> Step {
        Step::Require(name.as_bytes().to_vec())
    }

    #[test]
    fn reads_run_and_a_script() {
        assert_eq!(
            parse_args(&["run", "a.lit"]),
            Ok(run_script(vec![], &["run"], "a.lit", &[]))
        );
    }

    #[test]
    fn gives_the_script_every_argument_after_it() {
        assert_eq!(
            parse_args(&[
                "run",
                "a.lit",
                "-W",
                "--help",
                "--",
                "-e",
                "x",
                "--sandbox",
                ""
            ]),
            Ok(run_script(
                vec![],
                &["run"],
                "a.lit",
                &["-W", "--help", "--", "-e", "x", "--sandbox", ""]
            ))
        );
    }

    #[test]
    fn reads_w_before_the_script_once_or_more() {
        assert_eq!(
            parse_args(&["run", "-W", "a.lit", "b"]),
            Ok(run_script(
                vec![Step::Warnings],
                &["run", "-W"],
                "a.lit",
                &["b"]
            ))
        );
        assert_eq!(
            parse_args(&["run", "-W", "-W", "a.lit"]),
            Ok(run_script(
                vec![Step::Warnings, Step::Warnings],
                &["run", "-W", "-W"],
                "a.lit",
                &[]
            ))
        );
    }

    #[test]
    fn reads_the_argument_after_a_double_dash_as_the_script() {
        assert_eq!(
            parse_args(&["run", "--", "-W"]),
            Ok(run_script(vec![], &["run", "--"], "-W", &[]))
        );
        assert_eq!(
            parse_args(&["run", "-W", "--", "--", "x"]),
            Ok(run_script(
                vec![Step::Warnings],
                &["run", "-W", "--"],
                "--",
                &["x"]
            ))
        );
    }

    #[test]
    fn reads_a_lone_dash_as_a_script() {
        assert_eq!(
            parse_args(&["run", "-"]),
            Ok(run_script(vec![], &["run"], "-", &[]))
        );
    }

    #[test]
    fn reads_e_l_and_w_in_the_order_given() {
        assert_eq!(
            parse_args(&[
                "run", "-e", "x = 1", "-l", "m", "-W", "-l", "g=m-1", "a.lit", "b"
            ]),
            Ok(run_script(
                vec![
                    execute("x = 1"),
                    require("m"),
                    Step::Warnings,
                    require("g=m-1")
                ],
                &["run", "-e", "x = 1", "-l", "m", "-W", "-l", "g=m-1"],
                "a.lit",
                &["b"]
            ))
        );
    }

    #[test]
    fn reads_the_argument_of_e_and_l_from_the_option_itself() {
        assert_eq!(
            parse_args(&["run", "-eprint(1)", "-lm", "-e-1", "-l=", "a.lit"]),
            Ok(run_script(
                vec![
                    execute("print(1)"),
                    require("m"),
                    execute("-1"),
                    require("=")
                ],
                &["run", "-eprint(1)", "-lm", "-e-1", "-l="],
                "a.lit",
                &[]
            ))
        );
    }

    #[test]
    fn reads_an_empty_argument_of_e_or_l() {
        assert_eq!(
            parse_args(&["run", "-e", "", "-l", "", "a.lit"]),
            Ok(run_script(
                vec![execute(""), require("")],
                &["run", "-e", "", "-l", ""],
                "a.lit",
                &[]
            ))
        );
    }

    #[test]
    fn rejects_e_or_l_without_an_argument_or_before_an_option() {
        for (args, option) in [
            (&["run", "-e"][..], "-e"),
            (&["run", "-l"], "-l"),
            (&["run", "-e", "-W", "a.lit"], "-e"),
            (&["run", "-l", "-", "a.lit"], "-l"),
            (&["run", "-W", "-l", "--", "a.lit"], "-l"),
        ] {
            assert_eq!(
                parse_args(args),
                Err(Usage::MissingArgument(option)),
                "{args:?}"
            );
        }
    }

    fn without_a_script(steps: Vec<Step>, before: &[&str]) -> Result<Command, Usage> {
        Ok(Command::Run(Script {
            steps,
            state: StateOptions::default(),
            format: Format::Text,
            before: os_strings(before),
            path: None,
            args: vec![],
        }))
    }

    #[test]
    fn runs_e_without_a_script_with_every_argument_before_it() {
        assert_eq!(
            parse_args(&["run", "-e", "print(1)"]),
            without_a_script(vec![execute("print(1)")], &["run", "-e", "print(1)"])
        );
        assert_eq!(
            parse_args(&["run", "-W", "-eprint(1)", "--"]),
            without_a_script(
                vec![Step::Warnings, execute("print(1)")],
                &["run", "-W", "-eprint(1)", "--"]
            )
        );
    }

    #[test]
    fn reads_sandbox_before_the_script() {
        assert_eq!(
            parse_args(&["run", "--sandbox", "-W", "--sandbox", "a.lit", "b"]),
            Ok(Command::Run(Script {
                steps: vec![Step::Warnings],
                state: sandboxed(),
                format: Format::Text,
                before: os_strings(&["run", "--sandbox", "-W", "--sandbox"]),
                path: Some(PathBuf::from("a.lit")),
                args: os_strings(&["b"]),
            }))
        );
    }

    #[test]
    fn reads_the_seed_and_the_limits_before_the_script() {
        let before = [
            "run",
            "--seed",
            "7",
            "--memory",
            "1000000",
            "--sandbox",
            "--instructions",
            "1000",
        ];
        let args = [&before[..], &["a.lit", "--seed", "x"]].concat();
        assert_eq!(
            parse_args(&args),
            Ok(Command::Run(Script {
                steps: vec![],
                state: StateOptions {
                    trust: Trust::Sandboxed,
                    seed: Some(7),
                    memory: Some(1_000_000),
                    instructions: Some(1000),
                },
                format: Format::Text,
                before: os_strings(&before),
                path: Some(PathBuf::from("a.lit")),
                args: os_strings(&["--seed", "x"]),
            }))
        );
        // Without a script, they go to the program of a script crate.
        let args = ["run", "--seed", "7"];
        assert_eq!(
            parse_args(&args),
            run_crate(vec![], seeded(7), cargo(&[]), &args)
        );
    }

    /// The state that `--seed` alone asks for.
    fn seeded(seed: u64) -> StateOptions {
        StateOptions {
            seed: Some(seed),
            ..StateOptions::default()
        }
    }

    #[test]
    fn reads_every_number_a_u64_holds_and_the_last_of_an_option_given_twice() {
        for (number, seed) in [
            ("0", 0),
            ("007", 7),
            ("18446744073709551615", u64::MAX),
            ("000000000000000000000000000001", 1),
        ] {
            let args = ["run", "--seed", number];
            assert_eq!(
                parse_args(&args),
                run_crate(vec![], seeded(seed), cargo(&[]), &args)
            );
        }
        let args = ["run", "--seed", "1", "--seed", "2"];
        assert_eq!(
            parse_args(&args),
            run_crate(vec![], seeded(2), cargo(&[]), &args)
        );
    }

    #[test]
    fn rejects_an_option_that_takes_a_number_without_one() {
        for option in ["--seed", "--memory", "--instructions"] {
            for before in [&["run"][..], &["-i"], &[]] {
                let args = [before, &[option]].concat();
                assert_eq!(
                    parse_args(&args),
                    Err(Usage::MissingArgument(option)),
                    "{args:?}"
                );
                for number in [
                    "",
                    "-1",
                    "+1",
                    "1.5",
                    "1e3",
                    "0x10",
                    "1_000",
                    " 1",
                    "1 ",
                    "ten",
                    "\u{663}",
                    "--sandbox",
                    "18446744073709551616",
                ] {
                    let args = [before, &[option, number]].concat();
                    assert_eq!(
                        parse_args(&args),
                        Err(Usage::NotANumber(option, OsString::from(number))),
                        "{args:?}"
                    );
                }
            }
        }
        // The number is the next argument, never the rest of the option.
        assert_eq!(
            parse_args(&["run", "--seed=7", "a.lit"]),
            Err(Usage::UnknownOption(OsString::from("--seed=7")))
        );
    }

    #[test]
    fn reads_help_among_the_options_of_run() {
        for args in [
            &["run", "--help"][..],
            &["run", "-W", "-h", "a.lit"],
            &["run", "-e", "x", "--sandbox", "--help"],
        ] {
            assert_eq!(parse_args(args), Ok(Command::Help), "{args:?}");
        }
    }

    /// What `run` without a script or an `-e` asks for: the program of a script crate.
    fn run_crate(
        steps: Vec<Step>,
        state: StateOptions,
        cargo: CargoOptions,
        before: &[&str],
    ) -> Result<Command, Usage> {
        let script = Script {
            steps,
            state,
            format: Format::Text,
            before: os_strings(before),
            path: None,
            args: vec![],
        };
        Ok(Command::Crate(CrateCommand::Run { script, cargo }))
    }

    /// Asks Cargo with the options `--locked` and `--offline`, each when it is among `given`.
    fn cargo(given: &[&str]) -> CargoOptions {
        CargoOptions {
            locked: given.contains(&"--locked"),
            offline: given.contains(&"--offline"),
        }
    }

    #[test]
    fn runs_the_program_of_a_script_crate_without_a_script() {
        for args in [&["run"][..], &["run", "--"]] {
            assert_eq!(
                parse_args(args),
                run_crate(vec![], StateOptions::default(), cargo(&[]), args)
            );
        }
        let args = ["run", "-W", "-l", "m", "--sandbox"];
        assert_eq!(
            parse_args(&args),
            run_crate(
                vec![Step::Warnings, require("m")],
                sandboxed(),
                cargo(&[]),
                &args
            )
        );
    }

    #[test]
    fn reads_locked_and_offline_among_the_options_of_run() {
        for args in [
            &["run", "--locked"][..],
            &["run", "--offline"],
            &["run", "--offline", "--locked", "--offline"],
        ] {
            assert_eq!(
                parse_args(args),
                run_crate(vec![], StateOptions::default(), cargo(args), args)
            );
        }
        // A script given by its path asks Cargo for nothing, so the options change nothing.
        assert_eq!(
            parse_args(&["run", "--locked", "--offline", "a.lit", "--locked"]),
            Ok(run_script(
                vec![],
                &["run", "--locked", "--offline"],
                "a.lit",
                &["--locked"]
            ))
        );
        assert_eq!(
            parse_args(&["run", "--locked", "-e", "x()"]),
            without_a_script(vec![execute("x()")], &["run", "--locked", "-e", "x()"])
        );
    }

    /// What `test` asks for with `paths` and `state`, in the text format.
    fn run_tests(
        paths: &[&str],
        state: StateOptions,
        cargo: CargoOptions,
    ) -> Result<Command, Usage> {
        Ok(Command::Crate(CrateCommand::Test(Tests {
            paths: paths.iter().map(PathBuf::from).collect(),
            state,
            format: Format::Text,
            cargo,
        })))
    }

    #[test]
    fn reads_test_with_its_paths_and_options_in_any_order() {
        let none = StateOptions::default();
        assert_eq!(parse_args(&["test"]), run_tests(&[], none, cargo(&[])));
        assert_eq!(
            parse_args(&["test", "b.lit", "--locked", "a.lit", "--offline"]),
            run_tests(&["b.lit", "a.lit"], none, cargo(&["--locked", "--offline"]))
        );
        let limited = StateOptions {
            seed: Some(3),
            memory: Some(1_000_000),
            instructions: Some(5),
            ..none
        };
        assert_eq!(
            parse_args(&[
                "test",
                "--seed",
                "1",
                "--memory",
                "1000000",
                "a.lit",
                "--instructions",
                "5",
                "--seed",
                "3"
            ]),
            run_tests(&["a.lit"], limited, cargo(&[]))
        );
        // After `--`, every argument is a path.
        assert_eq!(
            parse_args(&[
                "test", "-", "--", "--seed", "--help", "--locked", "--", "-x"
            ]),
            run_tests(
                &["-", "--seed", "--help", "--locked", "--", "-x"],
                none,
                cargo(&[])
            )
        );
        for args in [&["test", "--help"][..], &["test", "a.lit", "-h"]] {
            assert_eq!(parse_args(args), Ok(Command::Help), "{args:?}");
        }
    }

    #[test]
    fn rejects_the_options_that_test_lacks_and_a_missing_number() {
        for option in ["--sandbox", "-W", "-e", "-l", "-i", "--tree", "--seed=1"] {
            assert_eq!(
                parse_args(&["test", option]),
                Err(Usage::UnknownOption(OsString::from(option))),
                "{option}"
            );
        }
        for option in ["--seed", "--memory", "--instructions"] {
            assert_eq!(
                parse_args(&["test", option]),
                Err(Usage::MissingArgument(option))
            );
            assert_eq!(
                parse_args(&["test", option, "x"]),
                parse_args(&["run", option, "x"])
            );
            assert!(parse_args(&["test", option, "x"]).is_err(), "{option}");
        }
    }

    #[test]
    fn reads_new_and_the_path_of_the_crate() {
        let new = |path: &str| Ok(Command::Crate(CrateCommand::New(PathBuf::from(path))));
        assert_eq!(parse_args(&["new", "game"]), new("game"));
        assert_eq!(parse_args(&["new", "--", "-x"]), new("-x"));
        assert_eq!(parse_args(&["new", "--", "--"]), new("--"));
    }

    #[test]
    fn rejects_new_without_one_path() {
        assert_eq!(parse_args(&["new"]), Err(Usage::NoPath));
        assert_eq!(parse_args(&["new", "--"]), Err(Usage::NoPath));
        assert_eq!(
            parse_args(&["new", "a", "b"]),
            Err(Usage::ExtraPath(OsString::from("b")))
        );
        assert_eq!(
            parse_args(&["new", "--bin", "a"]),
            Err(Usage::UnknownOption(OsString::from("--bin")))
        );
    }

    #[test]
    fn reads_init_and_sync_with_the_options_of_sync() {
        assert_eq!(
            parse_args(&["init"]),
            Ok(Command::Crate(CrateCommand::Init))
        );
        for args in [
            &["sync"][..],
            &["sync", "--locked"],
            &["sync", "--offline"],
            &["sync", "--offline", "--locked", "--locked"],
        ] {
            assert_eq!(
                parse_args(args),
                Ok(Command::Crate(CrateCommand::Sync(cargo(args))))
            );
        }
    }

    #[test]
    fn rejects_other_arguments_of_init_and_sync() {
        for command in ["init", "sync"] {
            assert_eq!(
                parse_args(&[command, "game"]),
                Err(Usage::CrateArgument(command, OsString::from("game")))
            );
            assert_eq!(
                parse_args(&[command, "--lib"]),
                Err(Usage::UnknownOption(OsString::from("--lib")))
            );
        }
    }

    #[test]
    fn reads_help_among_the_options_of_new_init_and_sync() {
        for args in [
            &["new", "--help"][..],
            &["new", "a", "-h"],
            &["init", "--help"],
            &["init", "-h"],
            &["sync", "--help"],
            &["sync", "--locked", "-h"],
        ] {
            assert_eq!(parse_args(args), Ok(Command::Help), "{args:?}");
        }
    }

    #[test]
    fn reads_explain_and_the_code_as_given() {
        for code in ["P0026", "p0026", "x", "-", ""] {
            assert_eq!(
                parse_args(&["explain", code]),
                Ok(Command::Explain(OsString::from(code)))
            );
        }
        for args in [&["explain", "-h"][..], &["explain", "P0026", "--help"]] {
            assert_eq!(parse_args(args), Ok(Command::Help), "{args:?}");
        }
    }

    #[test]
    fn rejects_explain_without_one_code() {
        assert_eq!(parse_args(&["explain"]), Err(Usage::NoCode));
        assert_eq!(
            parse_args(&["explain", "P0001", "P0002"]),
            Err(Usage::ExtraCode(OsString::from("P0002")))
        );
        assert_eq!(
            parse_args(&["explain", "--list"]),
            Err(Usage::UnknownOption(OsString::from("--list")))
        );
    }

    #[test]
    fn reads_primer_which_takes_only_help() {
        assert_eq!(parse_args(&["primer"]), Ok(Command::Primer));
        for args in [&["primer", "-h"][..], &["primer", "--help"]] {
            assert_eq!(parse_args(args), Ok(Command::Help), "{args:?}");
        }
        assert_eq!(
            parse_args(&["primer", "lua"]),
            Err(Usage::PrimerArgument(OsString::from("lua")))
        );
        assert_eq!(
            parse_args(&["primer", "--lua"]),
            Err(Usage::UnknownOption(OsString::from("--lua")))
        );
    }

    #[test]
    fn rejects_an_unknown_option_of_run() {
        assert_eq!(
            parse_args(&["run", "-x", "a.lit"]),
            Err(Usage::UnknownOption(OsString::from("-x")))
        );
        assert_eq!(
            parse_args(&["run", "--tree", "a.lit"]),
            Err(Usage::UnknownOption(OsString::from("--tree")))
        );
    }

    fn parse_file(path: &str, tree: bool) -> Result<Command, Usage> {
        Ok(Command::Parse {
            path: PathBuf::from(path),
            tree,
            format: Format::Text,
        })
    }

    #[test]
    fn reads_parse_and_a_file() {
        assert_eq!(parse_args(&["parse", "a.lit"]), parse_file("a.lit", false));
    }

    #[test]
    fn reads_tree_before_or_after_the_file() {
        assert_eq!(
            parse_args(&["parse", "--tree", "a.lit"]),
            parse_file("a.lit", true)
        );
        assert_eq!(
            parse_args(&["parse", "a.lit", "--tree"]),
            parse_file("a.lit", true)
        );
    }

    #[test]
    fn accepts_tree_given_twice() {
        assert_eq!(
            parse_args(&["parse", "--tree", "a.lit", "--tree"]),
            parse_file("a.lit", true)
        );
    }

    #[test]
    fn reads_every_argument_after_a_double_dash_as_a_file() {
        assert_eq!(
            parse_args(&["parse", "--", "--tree"]),
            parse_file("--tree", false)
        );
        assert_eq!(
            parse_args(&["parse", "--tree", "--", "-x"]),
            parse_file("-x", true)
        );
        assert_eq!(parse_args(&["parse", "--", "--"]), parse_file("--", false));
    }

    #[test]
    fn reads_a_lone_dash_as_a_file() {
        assert_eq!(parse_args(&["parse", "-"]), parse_file("-", false));
    }

    #[test]
    fn reads_help_as_the_command_or_among_the_options_of_parse() {
        for args in [
            &["--help"][..],
            &["-h"],
            &["--help", "parse"],
            &["parse", "--help"],
            &["parse", "a.lit", "-h"],
        ] {
            assert_eq!(parse_args(args), Ok(Command::Help), "{args:?}");
        }
    }

    /// The format that `args` ask for, or `None` when their command reports no errors in one.
    fn format_of(args: &[&str]) -> Result<Option<Format>, Usage> {
        parse_args(args).map(|command| match command {
            Command::Run(script) | Command::Crate(CrateCommand::Run { script, .. }) => {
                Some(script.format)
            }
            Command::Crate(CrateCommand::Test(tests)) => Some(tests.format),
            Command::Parse { format, .. } => Some(format),
            _ => None,
        })
    }

    #[test]
    fn reads_the_format_of_run_test_and_parse_and_the_last_of_two_counts() {
        for (args, format) in [
            (&["run", "a.lit"][..], Format::Text),
            (&["run", "--format", "json", "a.lit"], Format::Json),
            (&["run", "--format", "text", "a.lit"], Format::Text),
            (&["run", "--format", "json", "-e", "x = 1"], Format::Json),
            (&["run", "--format", "json", "--locked"], Format::Json),
            (
                &["run", "--format", "json", "--format", "text", "a.lit"],
                Format::Text,
            ),
            (&["test"], Format::Text),
            (&["test", "--format", "json"], Format::Json),
            (
                &["test", "--format", "json", "a.lit", "--format", "text"],
                Format::Text,
            ),
            (&["parse", "a.lit"], Format::Text),
            (&["parse", "--format", "json", "a.lit"], Format::Json),
            (
                &["parse", "a.lit", "--tree", "--format", "json"],
                Format::Json,
            ),
            (
                &["parse", "--format", "text", "--format", "json", "a.lit"],
                Format::Json,
            ),
        ] {
            assert_eq!(format_of(args), Ok(Some(format)), "{args:?}");
        }
        // The help is the same in every format.
        for command in ["run", "test", "parse"] {
            let args = [command, "--format", "json", "--help"];
            assert_eq!(format_of(&args), Ok(None), "{command}");
        }
    }

    #[test]
    fn leaves_a_format_after_the_script_to_the_script() {
        assert_eq!(
            parse_args(&["run", "a.lit", "--format", "json"]),
            Ok(run_script(vec![], &["run"], "a.lit", &["--format", "json"]))
        );
    }

    #[test]
    fn rejects_a_missing_or_unknown_format() {
        for command in ["run", "test", "parse"] {
            assert_eq!(
                parse_args(&[command, "--format"]),
                Err(Usage::MissingArgument("--format")),
                "{command}"
            );
            for format in ["", "JSON", "xml", "a.lit"] {
                assert_eq!(
                    parse_args(&[command, "--format", format, "a.lit"]),
                    Err(Usage::UnknownFormat(OsString::from(format))),
                    "{command} {format}"
                );
            }
            assert_eq!(
                parse_args(&[command, "--format=json", "a.lit"]),
                Err(Usage::UnknownOption(OsString::from("--format=json"))),
                "{command}"
            );
        }
    }

    #[test]
    fn rejects_a_format_without_a_command() {
        for args in [&["--format", "json"][..], &["-i", "--format", "json"]] {
            assert_eq!(
                parse_args(args),
                Err(Usage::UnknownOption(OsString::from("--format"))),
                "{args:?}"
            );
        }
    }

    #[test]
    fn reads_help_after_a_double_dash_as_a_file() {
        assert_eq!(
            parse_args(&["parse", "--", "--help"]),
            parse_file("--help", false)
        );
    }

    fn prompt(start: Start, state: StateOptions, args: &[&str]) -> Result<Command, Usage> {
        Ok(Command::Prompt(Prompt {
            start,
            state,
            args: os_strings(args),
        }))
    }

    #[test]
    fn reads_no_arguments_as_the_prompt_when_input_is_a_terminal() {
        assert_eq!(
            parse_args(&[]),
            prompt(Start::OnTerminal, StateOptions::default(), &[])
        );
    }

    #[test]
    fn reads_i_and_sandbox_as_options_of_the_prompt_in_any_order() {
        assert_eq!(
            parse_args(&["-i"]),
            prompt(Start::Always, StateOptions::default(), &["-i"])
        );
        assert_eq!(
            parse_args(&["--sandbox"]),
            prompt(Start::OnTerminal, sandboxed(), &["--sandbox"])
        );
        assert_eq!(
            parse_args(&["--sandbox", "-i", "-i"]),
            prompt(Start::Always, sandboxed(), &["--sandbox", "-i", "-i"])
        );
    }

    #[test]
    fn reads_the_seed_and_the_limits_as_options_of_the_prompt() {
        let args = [
            "--instructions",
            "1000",
            "-i",
            "--memory",
            "1000000",
            "--seed",
            "7",
        ];
        let state = StateOptions {
            trust: Trust::Trusted,
            seed: Some(7),
            memory: Some(1_000_000),
            instructions: Some(1000),
        };
        assert_eq!(parse_args(&args), prompt(Start::Always, state, &args));
        let args = ["--seed", "7"];
        assert_eq!(
            parse_args(&args),
            prompt(Start::OnTerminal, seeded(7), &args)
        );
        let args = ["--memory", "1000000"];
        let state = StateOptions {
            memory: Some(1_000_000),
            ..StateOptions::default()
        };
        assert_eq!(parse_args(&args), prompt(Start::OnTerminal, state, &args));
    }

    #[test]
    fn reads_help_among_the_options_of_the_prompt() {
        assert_eq!(parse_args(&["-i", "--help"]), Ok(Command::Help));
        assert_eq!(parse_args(&["--sandbox", "-h", "-x"]), Ok(Command::Help));
    }

    #[test]
    fn rejects_an_unknown_option_or_an_argument_among_the_options_of_the_prompt() {
        assert_eq!(
            parse_args(&["-i", "-W"]),
            Err(Usage::UnknownOption(OsString::from("-W")))
        );
        assert_eq!(
            parse_args(&["--sandbox", "run", "a.lit"]),
            Err(Usage::PromptArgument(OsString::from("run")))
        );
        assert_eq!(
            parse_args(&["-i", "-"]),
            Err(Usage::PromptArgument(OsString::from("-")))
        );
    }

    #[test]
    fn rejects_an_unknown_command() {
        assert_eq!(
            parse_args(&["start", "a.lit"]),
            Err(Usage::UnknownCommand(OsString::from("start")))
        );
        assert_eq!(
            parse_args(&["-"]),
            Err(Usage::UnknownCommand(OsString::from("-")))
        );
    }

    #[test]
    fn rejects_an_unknown_option_before_the_command() {
        assert_eq!(
            parse_args(&["--tree", "parse", "a.lit"]),
            Err(Usage::UnknownOption(OsString::from("--tree")))
        );
    }

    #[test]
    fn rejects_an_unknown_option_of_parse() {
        assert_eq!(
            parse_args(&["parse", "-t", "a.lit"]),
            Err(Usage::UnknownOption(OsString::from("-t")))
        );
        assert_eq!(
            parse_args(&["parse", "a.lit", "--tree=yes"]),
            Err(Usage::UnknownOption(OsString::from("--tree=yes")))
        );
    }

    #[test]
    fn rejects_parse_without_a_file() {
        assert_eq!(parse_args(&["parse"]), Err(Usage::NoFile));
        assert_eq!(parse_args(&["parse", "--tree"]), Err(Usage::NoFile));
        assert_eq!(parse_args(&["parse", "--"]), Err(Usage::NoFile));
    }

    #[test]
    fn rejects_a_second_file() {
        assert_eq!(
            parse_args(&["parse", "a.lit", "b.lit"]),
            Err(Usage::ExtraArgument(OsString::from("b.lit")))
        );
        assert_eq!(
            parse_args(&["parse", "--", "a.lit", "--tree"]),
            Err(Usage::ExtraArgument(OsString::from("--tree")))
        );
    }

    #[test]
    fn says_what_is_wrong_with_each_command_line() {
        let cases = [
            (
                Usage::UnknownCommand(OsString::from("start")),
                "unknown command 'start'",
            ),
            (
                Usage::UnknownOption(OsString::from("-t")),
                "unknown option '-t'",
            ),
            (
                Usage::MissingArgument("-e"),
                "option '-e' needs an argument",
            ),
            (
                Usage::NotANumber("--seed", OsString::from("-1")),
                "option '--seed' needs a whole number from 0 to 18446744073709551615, not '-1'",
            ),
            (Usage::NoFile, "no file to parse"),
            (Usage::NoScript, "no script to run"),
            (Usage::NoPath, "no path for the new crate"),
            (
                Usage::ExtraPath(OsString::from("b")),
                "unexpected argument 'b': new creates one crate",
            ),
            (Usage::NoCode, "no code to explain"),
            (
                Usage::UnknownCode(OsString::from("P9999")),
                "unknown code 'P9999'",
            ),
            (
                Usage::ExtraCode(OsString::from("P0002")),
                "unexpected argument 'P0002': explain prints the page of one code",
            ),
            (
                Usage::CrateArgument("init", OsString::from("game")),
                "unexpected argument 'game': init works on the crate of the current folder",
            ),
            (
                Usage::ExtraArgument(OsString::from("b.lit")),
                "unexpected argument 'b.lit': parse reads one file",
            ),
            (
                Usage::PromptArgument(OsString::from("a.lit")),
                "unexpected argument 'a.lit': the prompt takes no file",
            ),
        ];
        for (usage, message) in cases {
            assert_eq!(usage.to_string(), message);
        }
    }

    #[cfg(unix)]
    #[test]
    fn reads_arguments_that_are_not_utf8() {
        use std::os::unix::ffi::OsStringExt;

        let name = OsString::from_vec(b"caf\xe9.lit".to_vec());
        let args = [OsString::from("parse"), name.clone()];
        assert_eq!(
            parse(&args),
            Ok(Command::Parse {
                path: PathBuf::from(name.clone()),
                tree: false,
                format: Format::Text,
            })
        );
        let args = [OsString::from("run"), name.clone(), name.clone()];
        assert_eq!(
            parse(&args),
            Ok(Command::Run(Script {
                steps: vec![],
                state: StateOptions::default(),
                format: Format::Text,
                before: vec![OsString::from("run")],
                path: Some(PathBuf::from(name.clone())),
                args: vec![name.clone()],
            }))
        );
        let code = OsString::from_vec(b"-ex = '\xff'".to_vec());
        let module = OsString::from_vec(b"caf\xe9".to_vec());
        let args = [
            OsString::from("run"),
            code.clone(),
            OsString::from("-l"),
            module.clone(),
        ];
        assert_eq!(
            parse(&args),
            Ok(Command::Run(Script {
                steps: vec![
                    Step::Execute(b"x = '\xff'".to_vec()),
                    Step::Require(b"caf\xe9".to_vec()),
                ],
                state: StateOptions::default(),
                format: Format::Text,
                before: args.to_vec(),
                path: None,
                args: vec![],
            }))
        );
        let option = OsString::from_vec(b"--\xff".to_vec());
        let args = [OsString::from("parse"), option.clone()];
        assert_eq!(parse(&args), Err(Usage::UnknownOption(option.clone())));
        assert_eq!(
            Usage::UnknownOption(option).to_string(),
            "unknown option '--\u{fffd}'"
        );
    }
}
