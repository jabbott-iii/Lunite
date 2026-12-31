//! Runs a case's script or saved input through `lunite`'s API, and checks what it printed, as the
//! conformance runner in `crates/lunite/tests/conformance.rs` does. It also checks what the test
//! kit's counted scripts take, as `crates/lunite/tests/work_units.rs` does, and how deep its
//! scripts nest calls, as `crates/lunite/tests/nested_calls.rs` does, uses the script crate
//! compiled into the module, as a host does, and checks what the functions that reach files do
//! where there are none.

use std::cell::RefCell;
use std::fmt::Write as _;
use std::io::Read;
use std::rc::Rc;
use std::time::Duration;

use lunite::{
    ChunkMode, Clock, Error, Function, Libraries, Limit, Limits, Lua, MetaMethod, ModuleGraph,
    Options, UserData, UserDataMethods, Value,
};
use lunite_package::{Module, Package};
use lunite_testkit::{NESTED_MODULE, wrong_counts, wrong_nestings};

use crate::files::{Embedded, FolderLoader};

/// The limits a saved fuzz input runs under: those of the fuzzer's `interpreter` target, 1 MB of
/// memory and 40,000 instructions and work units, so an input that loops forever ends at once.
const INPUT_LIMITS: Limits = Limits::none().memory(1 << 20).instructions(40_000);

/// Why opening a state can't fail here: `Lua::new` fails only when the system refuses memory, and
/// then the module can't go on.
const OPENS: &str = "a state opens unless the system refuses memory";

/// What a host runs to use the script crate `lunite-fixture`. It requires the crate's root module
/// and the one it exports, which require the crate's other modules, then asks for its private one,
/// which only the crate can require. A default state has neither `package` nor `io`, so nothing
/// here can come from a file.
const USES_THE_CRATE: &[u8] = b"\
print(require('lunite_fixture').greeting('web'))
print((require('lunite_fixture.shout'))('web'))
print(select(1, pcall(require, 'lunite_fixture.words')))
print(package, io)
";

/// What [`USES_THE_CRATE`] prints.
const THE_CRATE_PRINTS: &[u8] = b"\
Hello, web!
HELLO, WEB!
module 'lunite_fixture.words' is private to crate 'lunite_fixture'
nil\tnil
";

/// A script that calls each function that reaches files, but for those that run a command.
const REACHES_FILES: &[u8] = include_bytes!("../unrestricted.lit");

/// What [`REACHES_FILES`] prints on a target that has files, where only the last two lines tell of
/// one.
#[cfg(not(all(target_family = "wasm", target_os = "unknown")))]
const REACHES_FILES_PRINTS: &[u8] = b"\
nil\tno such folder/file: No such file or directory\t2
nil\tno such folder/file: No such file or directory\t2
false\tcannot open file 'no such folder/file' (No such file or directory)
nil\tcannot open no such folder/file: No such file or directory
false\tcannot open no such folder/file: No such file or directory
false\tmodule 'no_such_module' not found:
\tno field package.preload['no_such_module']
\tno file './no_such_module.lit'
\tno file './no_such_module/init.lit'
nil\tno such folder/file: No such file or directory\t2
nil\tNo such file or directory\t2
true\ttrue
file\tnil\tnil\ttrue
";

/// What [`REACHES_FILES`] prints in a browser. Rust's standard library has no files there, so each
/// operation gives an error with no number of a system's, which reads as C's `EIO`.
#[cfg(all(target_family = "wasm", target_os = "unknown"))]
const REACHES_FILES_PRINTS: &[u8] = b"\
nil\tno such folder/file: Input/output error\t5
nil\tno such folder/file: Input/output error\t5
false\tcannot open file 'no such folder/file' (Input/output error)
nil\tcannot open no such folder/file: Input/output error
false\tcannot open no such folder/file: Input/output error
false\tmodule 'no_such_module' not found:
\tno field package.preload['no_such_module']
\tno file './no_such_module.lit'
\tno file './no_such_module/init.lit'
nil\tno such folder/file: Input/output error\t5
nil\tInput/output error\t5
false\tunable to generate a unique filename
nil\tInput/output error\t5\tnil
";

/// The file of a module that the scripts of [`nested_calls`] require.
static NESTED_FILES: &[Embedded] = &[Embedded {
    path: "nested/nested_file.lit",
    bytes: NESTED_MODULE.as_bytes(),
}];

/// The script crate whose root module the scripts of [`nested_calls`] require.
static NESTED_CRATE: Package = Package::new(
    "nested_crate",
    "0.1.0",
    &[Module::exported("", NESTED_MODULE.as_bytes())],
    &[],
);

/// The clock of every state that runs a script of the repository or a saved input: always at the
/// Unix epoch, since none of them reads the time. A state in a browser has no clock of its own, and
/// without one its `os` library would lack the time functions, so it would hold fewer values, and
/// count fewer bytes, than the conformance runner's states, whose clock is the standard library's.
#[derive(Debug)]
struct Epoch;

impl Clock for Epoch {
    fn time(&self) -> i64 {
        0
    }

    fn processor_time(&self) -> Duration {
        Duration::ZERO
    }
}

/// What one run of a script printed, and its collection log, one line for each collection.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Run {
    pub(crate) output: Vec<u8>,
    pub(crate) log: String,
}

/// The output and the warnings' switch that a run's sinks share.
#[derive(Debug)]
struct Printed {
    output: Vec<u8>,
    warnings_on: bool,
}

impl Printed {
    /// Takes `warning` as `lua -W` does: `@on` and `@off` turn warnings on and off, any other
    /// warning that starts with `@` is ignored, and the rest go into the output while warnings are
    /// on, after `Lua warning: ` and before a line feed.
    fn warn(&mut self, warning: &[u8]) {
        match warning {
            b"@on" => self.warnings_on = true,
            b"@off" => self.warnings_on = false,
            [b'@', ..] => {}
            _ if self.warnings_on => {
                self.output.extend_from_slice(b"Lua warning: ");
                self.output.extend_from_slice(warning);
                self.output.push(b'\n');
            }
            _ => {}
        }
    }
}

/// Checks the script at `path`, whose text is `source`: two runs, which must print `expected`,
/// hold no memory address, and give the same collection log, which must be `stored`, a
/// conformance script's stored log, when there is one. Returns what failed.
pub(crate) fn script(
    files: &'static [Embedded],
    path: &'static str,
    source: &[u8],
    expected: &[u8],
    stored: Option<&[u8]>,
) -> Result<(), String> {
    let mut runs = Vec::with_capacity(2);
    for _ in 0..2 {
        runs.push(run(files, path, source)?);
    }
    compare(&runs, expected, stored)
}

/// Runs the script at `path`, whose text is `source`, in a fresh state with hash seed 0, every
/// library, and no limits, whose `package` loader gives the embedded files of the script's folder,
/// under the chunk name `@` and its file name alone. Returns what it printed, its warnings
/// included, and its collection log, or the error that stopped it, with what it had printed.
pub(crate) fn run(
    files: &'static [Embedded],
    path: &'static str,
    source: &[u8],
) -> Result<Run, String> {
    let (folder, file) = path.rsplit_once('/').unwrap_or(("", path));
    let options = Options::default()
        .hash_seed(0)
        .limits(Limits::none())
        .clock(Epoch)
        .libraries(Libraries::ALL)
        .loader(FolderLoader { files, folder });
    run_in(Lua::new(options).expect(OPENS), file, source)
}

/// Checks that each of the test kit's counted scripts takes the instructions and work units recorded
/// for it. Returns what failed.
pub(crate) fn work_units() -> Result<(), String> {
    all_right(&wrong_counts(ends))
}

/// Runs `source` in a fresh state with hash seed 0, every library, and no limits but `limit`
/// instructions and work units, and `memory` bytes, if given, as a chunk that error messages call
/// `counted`. With a memory limit it gets a function that takes a `Vec`, as [`wrong_counts`] asks.
/// Returns whether it ended: by reaching the memory limit when there is one, and without an error
/// otherwise.
fn ends(source: &str, memory: Option<u64>, limit: u64) -> bool {
    let options = Options::default()
        .hash_seed(0)
        .limits(Limits::none())
        .clock(Epoch)
        .libraries(Libraries::ALL);
    let mut lua = Lua::new(options).expect(OPENS);
    let to_vec = memory.map(|_| lua.create_function(|_, _: Vec<Value>| Ok(())));
    let arguments = to_vec.map(|to_vec| Value::Function(to_vec.expect(OPENS)));
    let limits = Limits::none().instructions(limit);
    lua.set_limits(memory.map_or(limits, |memory| limits.memory(memory)));
    let ended = lua.load(source).name("=counted").args(arguments).exec();
    ended == memory.map_or(Ok(()), |memory| Err(Error::Limit(Limit::Memory(memory))))
}

/// Checks that calls nest as deep as the VM's limit allows, and no deeper, through each function
/// that calls a script back from Rust, on the stack that this module has. Returns what failed.
pub(crate) fn nested_calls() -> Result<(), String> {
    all_right(&wrong_nestings(|_, script, input| nest(&script, input)))
}

/// A userdata that calls the function it gets.
struct Caller;

impl UserData for Caller {
    const NAME: &'static str = "Caller";

    fn add_methods(methods: &mut UserDataMethods<Self>) {
        methods.add_method("call", |cx, _, f: Function| f.call::<_, _, ()>(cx, ()));
        methods.add_meta_method(MetaMethod::Call, |cx, _, f: Function| {
            f.call::<_, _, ()>(cx, ())
        });
        methods.add_meta_method(MetaMethod::Index, |cx, _, f: Function| {
            f.call::<_, _, ()>(cx, ())
        });
    }
}

/// Runs `script`, which reads `input`, in a fresh state with hash seed 0, every library, no limits,
/// and the functions and modules that [`wrong_nestings`] asks for, and returns the text it returns,
/// or its error's message.
fn nest(script: &str, input: impl Read + 'static) -> Result<String, String> {
    let options = Options::default()
        .hash_seed(0)
        .limits(Limits::none())
        .clock(Epoch)
        .libraries(Libraries::ALL)
        .loader(FolderLoader {
            files: NESTED_FILES,
            folder: "nested",
        });
    let mut lua = Lua::new(options).expect(OPENS);
    lua.set_output_sink(|_| ());
    lua.set_error_sink(|_| ());
    lua.set_input_source(input);
    lua.add_source_module("nested_host", NESTED_MODULE)
        .expect(OPENS);
    lua.add_packages(ModuleGraph::of(&[&NESTED_CRATE]).expect("a graph of one crate"))
        .expect(OPENS);
    let call = lua.create_function(|cx, f: Function| f.call::<_, _, ()>(cx, ()));
    let object = lua.create_userdata(Caller);
    let globals = lua.globals().expect(OPENS);
    globals
        .raw_set(&mut lua, "call", call.expect(OPENS))
        .expect(OPENS);
    globals
        .raw_set(&mut lua, "object", object.expect(OPENS))
        .expect(OPENS);
    lua.load(script)
        .name("=main")
        .eval()
        .map_err(|error| error.to_string())
}

/// Returns `wrong`, a line for each thing that went wrong, as an error, or no error for no line.
fn all_right(wrong: &[String]) -> Result<(), String> {
    if wrong.is_empty() {
        Ok(())
    } else {
        Err(wrong.join("\n"))
    }
}

/// Checks that a host can use the script crate `lunite-fixture`, as [`with_the_crate`] runs
/// [`USES_THE_CRATE`]. Returns what failed.
pub(crate) fn script_crate() -> Result<(), String> {
    with_the_crate(USES_THE_CRATE, THE_CRATE_PRINTS)
}

/// Runs `source` twice, each time in a fresh state that has the script crate `lunite-fixture`, hash
/// seed 0, and otherwise the default options: no loader, no file access, and in a browser no clock.
/// Both runs must print `expected`, hold no memory address, and give the same collection log.
/// Returns what failed.
fn with_the_crate(source: &[u8], expected: &[u8]) -> Result<(), String> {
    let mut runs = Vec::with_capacity(2);
    for _ in 0..2 {
        let mut lua = Lua::new(Options::default().hash_seed(0)).expect(OPENS);
        let graph = ModuleGraph::of(&[&lunite_fixture::PACKAGE])
            .expect("the crate has a name that isn't reserved, and is within the limits");
        lua.add_packages(graph)
            .expect("a fresh state has no graph yet, and has room for this one");
        runs.push(run_in(lua, "host.lit", source)?);
    }
    compare(&runs, expected, None)
}

/// Checks what the functions that reach files give a script that may reach every file, as
/// [`with_every_file`] runs [`REACHES_FILES`]. Returns what failed.
pub(crate) fn reaches_files() -> Result<(), String> {
    with_every_file(REACHES_FILES, REACHES_FILES_PRINTS)
}

/// Runs `source` in a fresh state whose host allows every file, with hash seed 0 and otherwise the
/// options of a trusted state. It must print `expected`. Returns what failed.
fn with_every_file(source: &[u8], expected: &[u8]) -> Result<(), String> {
    let lua = Lua::new(Options::trusted().hash_seed(0)).expect(OPENS);
    let run = run_in(lua, "unrestricted.lit", source)?;
    compare(&[run], expected, None)
}

/// Runs `source` in `lua`, a fresh state, under the chunk name `@` and `file`, and returns what
/// [`run`] does.
fn run_in(mut lua: Lua, file: &str, source: &[u8]) -> Result<Run, String> {
    let printed = Rc::new(RefCell::new(Printed {
        output: Vec::new(),
        warnings_on: true,
    }));
    lua.record_collections();
    let sink = Rc::clone(&printed);
    lua.set_output_sink(move |text| sink.borrow_mut().output.extend_from_slice(text));
    let sink = Rc::clone(&printed);
    lua.set_warning_sink(move |warning| sink.borrow_mut().warn(warning));
    let ran = lua.load(source).name(format!("@{file}")).exec();
    let log = lua
        .collections()
        .iter()
        .fold(String::new(), |mut log, collection| {
            writeln!(log, "{collection}").expect("a string takes any text");
            log
        });
    // Dropping the state runs the finalizers of the objects still marked, which may print.
    drop(lua);
    let output = std::mem::take(&mut printed.borrow_mut().output);
    match ran {
        Ok(()) => Ok(Run { output, log }),
        Err(error) => Err(format!(
            "stopped with: {error}\nafter printing:\n{}",
            String::from_utf8_lossy(&output)
        )),
    }
}

/// Runs a saved fuzz input once in a fresh state with hash seed 0, every library, and
/// [`INPUT_LIMITS`], as a precompiled chunk when `binary` is set and as source text otherwise. Any
/// error the input raises is a pass, since a saved input must only run without a crash, which
/// stops the whole module instead, so the case's line never comes.
pub(crate) fn input(bytes: &[u8], binary: bool) {
    let options = Options::default()
        .hash_seed(0)
        .limits(INPUT_LIMITS)
        .clock(Epoch)
        .libraries(Libraries::ALL);
    let mut lua = Lua::new(options).expect(OPENS);
    let mode = if binary {
        ChunkMode::Binary
    } else {
        ChunkMode::Text
    };
    // An input may raise any error: it passes when it runs without a crash.
    let _ = lua.load(bytes).name("=fuzz").mode(mode).exec();
}

/// Compares `runs`, the runs of one script, with `expected`, what each must print, and with
/// `stored`, the stored log that the first must give, when there is one. Returns what failed.
pub(crate) fn compare(runs: &[Run], expected: &[u8], stored: Option<&[u8]>) -> Result<(), String> {
    for run in runs {
        if run.output != expected {
            return Err(first_difference(&run.output, expected));
        }
        if holds_an_address(&run.output) {
            return Err("the output holds a memory address".to_owned());
        }
    }
    if let Some(pair) = runs.windows(2).find(|pair| pair[0].log != pair[1].log) {
        return Err(format!(
            "two runs gave different collection logs:\n{}\n{}",
            pair[0].log, pair[1].log
        ));
    }
    if let (Some(stored), Some(first)) = (stored, runs.first())
        && stored != first.log.as_bytes()
    {
        return Err(format!(
            "the collection log differs from the stored one\nstored:\n{}\nlogged:\n{}",
            String::from_utf8_lossy(stored),
            first.log
        ));
    }
    Ok(())
}

/// Returns whether `output` holds a memory address: `0x` and 12 or more hexadecimal digits.
fn holds_an_address(output: &[u8]) -> bool {
    output.windows(2).enumerate().any(|(start, pair)| {
        pair == b"0x"
            && output[start + 2..]
                .iter()
                .take_while(|byte| byte.is_ascii_hexdigit())
                .count()
                >= 12
    })
}

/// Returns the first line where `printed` and `expected` differ, numbered from 1, with the line
/// of each, or `None` past its end.
fn first_difference(printed: &[u8], expected: &[u8]) -> String {
    let lines = |text: &[u8]| -> Vec<String> {
        text.split_inclusive(|&byte| byte == b'\n')
            .map(|line| String::from_utf8_lossy(line).into_owned())
            .collect()
    };
    let (printed, expected) = (lines(printed), lines(expected));
    let index = (0..printed.len().max(expected.len()))
        .find(|&index| printed.get(index) != expected.get(index))
        .unwrap_or(0);
    format!(
        "line {}: printed {:?}, expected {:?}",
        index + 1,
        printed.get(index),
        expected.get(index)
    )
}

#[cfg(test)]
mod tests {
    use std::io;

    use lunite_testkit::on_documented_stack;

    use super::{
        Printed, Run, all_right, compare, ends, holds_an_address, input, nest, nested_calls,
        reaches_files, run, script, script_crate, with_every_file, with_the_crate, work_units,
    };
    use crate::files::Embedded;

    const NONE: &[Embedded] = &[];

    fn printed(output: &str, log: &str) -> Run {
        Run {
            output: output.as_bytes().to_vec(),
            log: log.to_owned(),
        }
    }

    #[test]
    fn a_run_gives_what_the_script_printed_and_its_collection_log() {
        let source = b"print('one')\nwarn('two')\ncollectgarbage()\n";
        let ran = run(NONE, "tests/a.lit", source).unwrap();
        assert_eq!(
            String::from_utf8(ran.output).unwrap(),
            "one\nLua warning: two\n"
        );
        let quiet = run(NONE, "tests/a.lit", b"").unwrap();
        assert_eq!(ran.log.lines().count(), quiet.log.lines().count() + 1);
    }

    #[test]
    fn a_runs_clock_stays_at_the_unix_epoch() {
        let ran = run(
            NONE,
            "a.lit",
            b"print(os.time(), os.clock(), os.date('!%F %T'))",
        )
        .unwrap();
        assert_eq!(
            String::from_utf8(ran.output).unwrap(),
            "0\t0.0\t1970-01-01 00:00:00\n"
        );
    }

    #[test]
    fn a_run_names_the_chunk_after_the_file_alone() {
        let ran = run(NONE, "tests/a/b.lit", b"error('stop')");
        assert_eq!(
            ran,
            Err("stopped with: b.lit:1: stop\nafter printing:\n".to_owned())
        );
        let ran = run(NONE, "c.lit", b"print('before') error('stop')");
        assert_eq!(
            ran,
            Err("stopped with: c.lit:1: stop\nafter printing:\nbefore\n".to_owned())
        );
    }

    #[test]
    fn a_run_requires_the_modules_of_the_scripts_folder() {
        static FILES: &[Embedded] = &[Embedded {
            path: "tests/a/m/init.lit",
            bytes: b"return 'found ' + ...",
        }];
        let ran = run(FILES, "tests/a/s.lit", b"print(require('m'))");
        assert_eq!(
            String::from_utf8(ran.unwrap().output).unwrap(),
            "found m\t./m/init.lit\n"
        );
    }

    #[test]
    fn a_script_passes_when_two_runs_print_what_it_expects_and_give_its_stored_log() {
        let log = run(NONE, "a.lit", b"print('one')").unwrap().log;
        assert_eq!(
            script(
                NONE,
                "a.lit",
                b"print('one')",
                b"one\n",
                Some(log.as_bytes())
            ),
            Ok(())
        );
    }

    #[test]
    fn a_script_fails_when_a_run_stops_with_an_error() {
        assert_eq!(
            script(NONE, "a.lit", b"error('stop')", b"", None),
            Err("stopped with: a.lit:1: stop\nafter printing:\n".to_owned())
        );
    }

    #[test]
    fn a_script_fails_with_the_first_line_it_printed_differently() {
        let source = b"print('one')\nprint('two')\n";
        assert_eq!(
            script(NONE, "a.lit", source, b"one\nthree\n", None),
            Err("line 2: printed Some(\"two\\n\"), expected Some(\"three\\n\")".to_owned())
        );
        assert_eq!(
            script(NONE, "a.lit", source, b"one\ntwo\nthree\n", None),
            Err("line 3: printed None, expected Some(\"three\\n\")".to_owned())
        );
    }

    #[test]
    fn a_script_fails_when_its_output_holds_an_address() {
        let runs = [printed("table: 0x5581f1a3c2a0\n", "")];
        assert_eq!(
            compare(&runs, b"table: 0x5581f1a3c2a0\n", None),
            Err("the output holds a memory address".to_owned())
        );
    }

    #[test]
    fn a_script_fails_when_its_two_runs_give_different_logs() {
        let runs = [printed("", "first\n"), printed("", "second\n")];
        assert_eq!(
            compare(&runs, b"", None),
            Err("two runs gave different collection logs:\nfirst\n\nsecond\n".to_owned())
        );
    }

    #[test]
    fn a_conformance_script_fails_when_its_log_differs_from_the_stored_one() {
        let runs = [printed("", "logged\n"), printed("", "logged\n")];
        assert_eq!(
            compare(&runs, b"", Some(b"stored\n")),
            Err(
                "the collection log differs from the stored one\nstored:\nstored\n\nlogged:\n\
                 logged\n"
                    .to_owned()
            )
        );
        assert_eq!(compare(&runs, b"", Some(b"logged\n")), Ok(()));
    }

    #[test]
    fn each_counted_script_takes_what_is_recorded_for_it() {
        assert_eq!(work_units(), Ok(()));
        assert_eq!(all_right(&[]), Ok(()));
        assert_eq!(
            all_right(&["first".to_owned(), "second".to_owned()]),
            Err("first\nsecond".to_owned())
        );
    }

    #[test]
    fn a_counted_script_ends_only_within_its_limit() {
        // `return 1` takes two instructions.
        assert!(ends("return 1", None, 2));
        assert!(!ends("return 1", None, 1));
    }

    #[test]
    fn a_counted_script_with_a_memory_limit_ends_only_by_reaching_it() {
        let grows = "local s = 'x' while true do s = s + s end";
        assert!(ends(grows, Some(1 << 20), 100_000));
        assert!(!ends(grows, Some(1 << 20), 10));
        // The function that it gets takes a table that fits.
        let passes = format!("local to_vec = ... to_vec({{0, 1}}) {grows}");
        assert!(ends(&passes, Some(1 << 20), 100_000));
        assert!(!ends("return 1", Some(1 << 20), 2));
        assert!(!ends("error('stop')", None, 100_000));
    }

    #[test]
    fn calls_nest_up_to_the_limit_on_the_documented_stack() {
        assert_eq!(on_documented_stack("nested calls", nested_calls), Ok(()));
    }

    #[test]
    fn a_script_that_nests_calls_gives_its_text_or_its_errors_message() {
        assert_eq!(
            nest("return io.read('a')", "typed".as_bytes()),
            Ok("typed".to_owned())
        );
        assert_eq!(
            nest("error('stop')", io::empty()),
            Err("main:1: stop".to_owned())
        );
    }

    #[test]
    fn a_default_state_uses_the_script_crate_with_no_file_system() {
        assert_eq!(script_crate(), Ok(()));
    }

    #[test]
    fn the_script_crate_fails_when_a_host_gets_an_error_or_other_output_from_it() {
        assert_eq!(
            with_the_crate(b"require('lunite_fixture.words')", b""),
            Err(
                "stopped with: host.lit:1: module 'lunite_fixture.words' is private to crate \
                 'lunite_fixture'\nafter printing:\n"
                    .to_owned()
            )
        );
        assert_eq!(
            with_the_crate(
                b"print(require('lunite_fixture').greeting('you'))",
                b"Hello!\n"
            ),
            Err(
                "line 1: printed Some(\"Hello, you!\\n\"), expected Some(\"Hello!\\n\")".to_owned()
            )
        );
    }

    #[test]
    fn a_trusted_state_makes_temporary_files_and_finds_no_missing_one() {
        assert_eq!(reaches_files(), Ok(()));
    }

    #[test]
    fn the_script_that_reaches_files_fails_when_it_stops_or_prints_other_output() {
        assert_eq!(
            with_every_file(b"print('opened')\nerror('stop')", b"opened\n"),
            Err("stopped with: unrestricted.lit:2: stop\nafter printing:\nopened\n".to_owned())
        );
        assert_eq!(
            with_every_file(b"print('opened')", b"closed\n"),
            Err("line 1: printed Some(\"opened\\n\"), expected Some(\"closed\\n\")".to_owned())
        );
    }

    #[test]
    fn warnings_go_into_the_output_as_lua_w_writes_them() {
        let mut printed = Printed {
            output: Vec::new(),
            warnings_on: true,
        };
        for warning in [
            &b"first"[..],
            b"@off",
            b"hidden",
            b"@other",
            b"@on",
            b"@",
            b"second",
        ] {
            printed.warn(warning);
        }
        assert_eq!(
            String::from_utf8_lossy(&printed.output),
            "Lua warning: first\nLua warning: second\n"
        );
    }

    #[test]
    fn an_address_is_found_in_output_and_an_id_is_not() {
        assert!(holds_an_address(b"table: 0x5581f1a3c2a0\n"));
        assert!(!holds_an_address(b"table: 0x5581f1a3c2a\n"));
        assert!(!holds_an_address(b"table: #42\n"));
        assert!(!holds_an_address(b"0x"));
    }

    #[test]
    fn an_input_returns_whatever_error_it_raises() {
        input(b"while true do end", false);
        input(b"return 1 +", false);
        input(b"\x1bLua", true);
        input(b"return 1", true);
    }
}
