//! What memory a process takes while it runs hostile scripts, on Linux, which tells each process
//! its own peak (ADR-0109: the memory limit bounds the process at 3 times the limit).
//!
//! - Under a memory limit, a state takes at most [`MULTIPLE`] times its limit, on top of what the
//!   process takes without it.
//! - Without one, in a process whose memory the system limits, a script gets `not enough memory`,
//!   which `pcall` catches, and the process goes on.
//!
//! The scripts are the ones below, which take all the memory they can get, and every operator and
//! library function of `operations/mod.rs`. None goes after the gaps that the system's allocator
//! leaves between its blocks, which no limit on what Lunite asks for can bound, as
//! `docs/specs/sandbox.md` says.
//!
//! The scripts run in processes of their own. A test starts this program again, with the arguments
//! that run the same test alone, and with the number of a job in the variable [`JOB`]. The child
//! writes what went wrong, if anything did, to its standard error, which the test reads.
#![cfg(target_os = "linux")]

mod operations;

use std::env;
use std::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Condvar, Mutex};
use std::thread;

use lunite::{Error, Function, Limit, Limits, Lua, Options};
use operations::{
    FIXED_FUNCTIONS, FIXED_OPERATIONS, FIXED_OPERATORS, FUNCTIONS, HIDDEN_WORK, OPERATORS,
    OTHER_OPERATIONS, Operation, PASSING_CALL, Sizes, VARIADIC_FUNCTIONS, VARIADIC_OPERATIONS,
};

/// The most memory that a state takes, as a multiple of its memory limit, that
/// `docs/specs/sandbox.md` gives.
const MULTIPLE: u64 = 3;

/// The variable that tells a child which job of its test to run.
const JOB: &str = "LUNITE_PROCESS_MEMORY_JOB";

/// Kinds of objects: a name, what makes one needs, and an expression that makes one. In the
/// expression, `i` counts up, and `@` stands for a digit that differs between ten expressions in a
/// row.
const KINDS: &[(&str, &str, &str)] = &[
    ("tables", "", "{}"),
    ("lists", "", "[]"),
    ("tuples", "", "(i,)"),
    ("sets", "", "set()"),
    ("strings of 41 bytes", "local s = ('x'):rep(40)", "s + 'x'"),
    ("short strings", "", "f'{i}aaaaaaaa@'"),
    (
        "closures",
        "local function make(x) return function() return x end end",
        "make(i)",
    ),
    ("natives", "local s = 'x'", "s:gmatch('y')"),
    ("coroutines", "", "coroutine.create(print)"),
    ("functions of sources", "", "load('')"),
    (
        "IDs of objects",
        "local function make() local t = [] tostring(t) return t end",
        "make()",
    ),
    (
        "tables with finalizers",
        "local meta = {__gc = function() end}",
        "setmetatable({}, meta)",
    ),
    (
        "weak tables",
        "local meta = {__mode = 'v'}",
        "setmetatable({}, meta)",
    ),
    (
        "loops of one list each",
        "local function make() local t = [] t:append(t) return t end",
        "make()",
    ),
    (
        "keys and values of an ephemeron table",
        "local weak = setmetatable({}, {__mode = 'k'}) \
         local function make() local k = {} weak[k] = [k] return k end",
        "make()",
    ),
    (
        "coroutines that wait deep in calls",
        "local function deep(n) if n == 0 then coroutine.yield() return 0 end return deep(n - 1) + 1 end \
         local function make() local co = coroutine.create(deep) coroutine.resume(co, 50) return co end",
        "make()",
    ),
];

/// Scripts that make one object larger and larger, until something stops them: a name, and the
/// code.
const GROWING: &[(&str, &str)] = &[
    (
        "a chain of lists",
        "local all = [] while true do all = [ [ [ [ [all] ] ] ] ] end",
    ),
    ("a list", "local all = [] while true do all:append(1) end"),
    (
        "the array of a table",
        "local t, n = {}, 0 while true do t[n] = 1 n = n + 1 end",
    ),
    (
        "the nodes of a table",
        "local t, n = {}, 0.5 while true do t[n] = 1 n = n + 1 end",
    ),
    (
        "a set",
        "local s, n = set(), 0 while true do s:add(n) n = n + 1 end",
    ),
    (
        "a string that + doubles",
        "local s = 'x' while true do s = s + s end",
    ),
    (
        "a string that an f-string doubles",
        "local s = 'x' while true do s = f'{s}{s}' end",
    ),
    (
        "a list that * doubles",
        "local all = [0] while true do all = [0] * (#all * 2 + 1) end",
    ),
    (
        "sources of many statements",
        "local s = 'a=b ' while true do assert(load(s)) s = s + s end",
    ),
    (
        "sources of many comparisons",
        "local s = '{a<a,a<a},' while true do assert(load('x={' + s + '}')) s = s + s end",
    ),
    (
        "sources of many functions",
        "local s = 'function f()end ' while true do assert(load(s)) s = s + s end",
    ),
    (
        "a chain of tables in a coroutine",
        "local co = coroutine.create(function() local all = {} while true do all = {all} end end) \
         local ok, why = coroutine.resume(co) error(why, 0)",
    ),
    (
        "a chain of tables in a function of coroutine.wrap",
        "coroutine.wrap(function() local all = {} while true do all = {all} end end)()",
    ),
    (
        "sources that use one long constant",
        "local s = ('x'):rep(100000) local source = f\"local s <const> = '{s}' \" \
         while true do source = source + 'x = s ' assert(load(source)) end",
    ),
];

/// Scripts for a state with a memory limit, which end by themselves or are stopped by it: a name,
/// and the code. `LIMIT` is the limit in bytes, `fits(share)` says whether the state holds less
/// than that share of it, and `text(share)` makes a string as long as that share.
const HOSTILE: &[(&str, &str)] = &[
    // Buffers that one operation fills from many copies of a long string.
    (
        "an f-string of 64 long parts",
        "local s = text(0.5) \
         return load('local s = ... return f\"' + ('{s}'):rep(64) + '\"')(s)",
    ),
    (
        "the text of a list of one long string",
        "return tostring([text(0.5)] * 50)",
    ),
    (
        "a warning of 50 long strings",
        "warn(([text(0.5)] * 50):unpack())",
    ),
    (
        "a source from a function that returns it in long pieces",
        "local s, n = ('-- '):rep(LIMIT // 10), 0 \
         return load(function() nonlocal n n = n + 1 if n < 40 then return s end end)",
    ),
    (
        "a number written by a very long spec",
        "return format(1, ('0'):rep(LIMIT * 4 // 10))",
    ),
    (
        "a number written as wide as can be",
        "return format(1.5, '2000000000')",
    ),
    (
        "a replacement of many captures",
        "return text(0.4):gsub('.*', ('%0'):rep(30))",
    ),
    (
        "a format of many long strings",
        "local s = text(0.4) return ('%s%s%s%s%s%s'):format(s, s, s, s, s, s)",
    ),
    (
        "a long string joined many times",
        "local s = text(0.4) return s:join([s] * 40)",
    ),
    // Names of chunks, which a function keeps when it outlives the rest of its chunk.
    (
        "a function of each of many texts that name themselves",
        "local comment, all = '--' + text(0.01), [] \
         while true do all:append(load(comment + '\\nreturn function() end')()) end",
    ),
    (
        "a text of many functions that names itself",
        "local all = [] \
         for i = 0, 1000 do \
           all:append(load(('f = function() end '):rep(LIMIT // 1000) + '--' + text(0.01))) \
         end",
    ),
    // Collections of loops that fill the memory, whose own lists come on top.
    (
        "a loop of one list that holds one table many times",
        "local t = {} local xs = [t] * (LIMIT * 97 // 100 // 16) xs[0] = xs xs = nil \
         collectgarbage()",
    ),
    (
        "a loop of closures that share many cells",
        "local names = 'a' for i = 1, 180 do names = names + f', a{i}' end \
         local make = load(f'return function(...) local {names} = ... \
           return function() return {names} end end')() \
         local all = [0] all[0] = all \
         while fits(0.95) do for i = 0, 10 do all:append(make(1)) end end \
         all = nil collectgarbage()",
    ),
    (
        "a loop of natives",
        "local s, all = 'x', [0] all[0] = all \
         while fits(0.95) do for i = 0, 100 do all:append([s:gmatch('y'), s:gmatch('y')]) end end \
         all = nil collectgarbage()",
    ),
    (
        "a loop with a large set",
        "local s, t, n = set(), {}, 0 \
         while fits(0.9) do for i = 0, 100 do s:add(n) n = n + 1 end end \
         s:add((t, t)) t.s = s s, t = nil, nil collectgarbage()",
    ),
    (
        "a table of dead weak values",
        "local x, count = {}, LIMIT * 94 // 100 // 16 \
         global t = table.create(count) for i = 0, count do t[i] = x end \
         setmetatable(t, {__mode = 'v'}) x.x = x x = nil collectgarbage()",
    ),
    (
        "ephemeron tables whose keys are all dead",
        "local keys, v, all = [0], {}, [0] keys[0], all[0] = keys, all \
         for i = 0, 1024 do keys:append({}) end \
         while fits(0.9) do \
           local t = setmetatable({}, {__mode = 'k'}) \
           for i, k in ipairs(keys) do if i > 0 then t[k] = v end end \
           all:append(t) \
         end \
         keys, v, all = nil, nil, nil collectgarbage()",
    ),
];

/// What the scripts of [`HOSTILE`] start with.
const HEAD: &str = "\
global function fits(share) return collectgarbage('count') * 1024 < LIMIT * share end
global function text(share) return ('x'):rep(math.floor(LIMIT * share)) end
";

/// Returns ten of `expression`, each with its own digit in place of `@`, with commas between them.
fn ten(expression: &str) -> String {
    let mut all = String::new();
    for digit in 0..10 {
        write!(all, "{}, ", expression.replace('@', &digit.to_string())).expect("a string grows");
    }
    all
}

/// Returns the scripts that make objects of one kind until something stops them, and those that
/// make one object larger and larger, each with its name.
fn growing() -> Vec<(String, String)> {
    let kinds = KINDS.iter().map(|&(name, setup, expression)| {
        let ten = ten(expression);
        let script = format!(
            "{setup} local all = [] for i = 0, math.maxinteger do all:append([ {ten}]) end"
        );
        (name.to_owned(), script)
    });
    let one = GROWING
        .iter()
        .map(|&(name, script)| (name.to_owned(), script.to_owned()));
    kinds.chain(one).collect()
}

/// Returns a script that makes objects of each kind in turn, up to nine tenths of the limit, and
/// lets go of them before the next kind.
fn every_kind_in_turn() -> (String, String) {
    let mut script = String::new();
    for (_, setup, expression) in KINDS {
        let ten = ten(expression);
        writeln!(
            script,
            "do {setup} local all = [] \
             while fits(0.9) do for i = 0, 100 do all:append([ {ten}]) end end end"
        )
        .expect("a string grows");
    }
    ("each kind of object in turn".to_owned(), script)
}

/// Returns every operation of `operations/mod.rs`.
fn operations() -> Vec<Operation> {
    [
        Operation::operators(OPERATORS),
        Operation::operators(FIXED_OPERATORS),
        Operation::all(FUNCTIONS, 0),
        Operation::all(FIXED_FUNCTIONS, 0),
        Operation::all(OTHER_OPERATIONS, 0),
        Operation::all(HIDDEN_WORK, 0),
        Operation::all(FIXED_OPERATIONS, 0),
        Operation::all(VARIADIC_FUNCTIONS, 1),
        Operation::all(VARIADIC_OPERATIONS, 1),
        Operation::all(PASSING_CALL, 1),
    ]
    .concat()
}

/// Returns the source of a chunk that makes the data of `operation` and then does its work.
fn source(operation: &Operation) -> String {
    let values = if operation.values == 0 {
        ""
    } else {
        "([65] * MANY):unpack()"
    };
    format!(
        "{}\nlocal function work(...) {} end\nwork({values})",
        operation.data, operation.code
    )
}

/// Returns the sizes of data that takes about `bytes`, in whatever it is made of.
fn sizes(bytes: u64) -> Sizes {
    let bytes = usize::try_from(bytes).expect("a few megabytes");
    Sizes {
        bytes,
        count: bytes / 16,
        members: bytes / 60,
        nodes: (bytes / 80).next_power_of_two(),
        lines: bytes / 200,
        locals: bytes / 20,
        links: 1_500,
        // The stack holds 1,000,000 values, and a call copies the ones it gets.
        many: (bytes / 16).min(400_000),
    }
}

/// Fills the memory beside many tables that only a collection can free, asks for the collection,
/// which needs memory of its own, and asks again once there is some.
const REFUSED_COLLECTION: &str = "\
collectgarbage('stop')
local last = nil
for i = 0, 10000 do local t = {last} t[1] = t last = t end
local fill, before, refused, why = [], -1, nil, nil
local function more() while true do fill:append(('x'):rep(1000)) end end
while #fill > before do before = #fill refused, why = pcall(more) end
last = nil
local held = collectgarbage('count')
refused, why = pcall(collectgarbage)
local after = collectgarbage('count')
fill = nil
collectgarbage()
assert(not refused and why == 'not enough memory', why)
assert(after == held)
assert(collectgarbage('count') < held / 10)
";

/// Fills the memory beside a table that reaches many others, and lets go of it. Before its
/// finalizer runs, all that only it reaches leaves the tables of weak values, and finding that out
/// needs memory. The finalizer waits for a collection that has some, and then runs once.
const REFUSED_FINALIZER: &str = "\
collectgarbage('stop')
local weak, ran, seen = setmetatable({}, {__mode = 'v'}), 0, 'nothing'
local function make()
  local all = {}
  for i = 0, 10000 do all[i] = {} end
  return setmetatable({all}, {__gc = function()
    nonlocal ran, seen
    ran, seen = ran + 1, weak.object
  end})
end
local object = make()
weak.object = object
local fill, before = [], -1
local function more() while true do fill:append(('x'):rep(1000)) end end
while #fill > before do before = #fill pcall(more) end
object = nil
local early = ran
fill = nil
collectgarbage()
assert(early == 0, 'the finalizer found memory')
assert(ran == 1, 'the finalizer ran ' + tostring(ran) + ' times')
assert(seen == nil, 'the object is still in the table of weak values')
";

/// Frees what is garbage, makes objects of a few kinds, and returns how many bytes the state held
/// before it made them.
const SMALL: &str = "\
collectgarbage()
local held = math.tointeger(collectgarbage('count') * 1024)
local all = {}
for i = 0, 100 do all[i] = [f'{i}', function() return i end] end
assert(#all == 100 and all[99][1]() == 99)
return held
";

/// Returns a `load` that raises the system's refusal, which the library's `load` returns.
const RAISING_LOAD: &str = "\
local load_chunk = load
return function(...)
  local chunk, why = load_chunk(...)
  if why == 'not enough memory' then error(why, 0) end
  return chunk, why
end
";

/// Gives the scripts of `lua` the function of [`RAISING_LOAD`] as `load`, so that no data is
/// missing after a refusal. The host sets it, since no script may (ADR-0098).
fn raise_from_load(lua: &mut Lua) {
    let load: Function = lua.load(RAISING_LOAD).eval().expect("the chunk runs");
    lua.globals()
        .and_then(|globals| globals.raw_set(lua, "load", load))
        .expect("the host sets a global");
}

/// Runs `script` inside `pcall`, and returns whether the system refused it memory. It must end in
/// no other way, but by itself or by `os.exit`.
fn refused(lua: &mut Lua, name: &str, script: &str) -> bool {
    let source = format!("local ok, why = pcall(function() {script}\nend) return ok, why");
    let ended = lua.load(&source).name("=refused").eval();
    match ended {
        Ok((true, None::<String>)) | Err(Error::Exit { .. }) => false,
        Ok((false, Some(why))) if why == "not enough memory" => true,
        Ok(other) => panic!("{name} ends with {other:?}"),
        Err(error) => panic!("{name} ends with {error}"),
    }
}

/// The addresses that a child of [`limited`] may use, in bytes.
const ADDRESSES: u64 = 256 << 20;

/// Returns the command that runs the job `job` of the test `test` in a process that the system
/// gives at most [`ADDRESSES`]. The shell sets that limit, which a program can't do without
/// `unsafe`.
fn limited(test: &str, job: usize) -> Command {
    let mut command = Command::new("sh");
    command
        .args(["-c", "ulimit -v \"$0\" && exec \"$@\""])
        .arg((ADDRESSES / 1024).to_string())
        .arg(this_program());
    again(&mut command, test, job);
    command
}

/// Reserves addresses until only `room` bytes of [`ADDRESSES`] are left, and never touches them.
fn ballast(room: u64) -> Vec<u8> {
    let bytes = ADDRESSES - room - status("VmSize");
    Vec::with_capacity(usize::try_from(bytes).expect("a few megabytes"))
}

/// Runs `run` in a thread of its own. The addresses of its stack are the thread's from the start,
/// while the main thread's stack has to grow, which ends the process when no addresses are left.
fn in_a_thread(run: impl FnOnce() + Send + 'static) {
    let thread = thread::Builder::new().stack_size(8 << 20).spawn(run);
    let ended = thread.expect("the thread starts").join();
    ended.expect("the job succeeds");
}

/// The number of processes that share the operations of a test.
const JOBS: usize = 16;

/// Returns the path of this program.
fn this_program() -> PathBuf {
    env::current_exe().expect("this program's path")
}

/// Returns the number of the job that this process runs, when it is a child of the test that runs.
fn job() -> Option<usize> {
    let job = env::var(JOB).ok()?;
    Some(job.parse().expect("a job's number"))
}

/// Returns the command that runs the job `job` of the test `test` in a process of its own.
fn child(test: &str, job: usize) -> Command {
    let mut command = Command::new(this_program());
    again(&mut command, test, job);
    command
}

/// Prepares `command` to run the job `job` of the test `test` alone. Every thread of the child
/// takes its small blocks from one pool, and the child writes no coverage profile, so that a line
/// which only this test runs, on Linux alone, shows as missing here as it does elsewhere.
fn again(command: &mut Command, test: &str, job: usize) {
    command
        .args([test, "--exact", "--nocapture", "--test-threads=1"])
        .env(JOB, job.to_string())
        .env("MALLOC_ARENA_MAX", "1")
        .env("LLVM_PROFILE_FILE", "/dev/null")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped());
}

/// How many children run, for every test of this program together.
static RUNNING: (Mutex<usize>, Condvar) = (Mutex::new(0), Condvar::new());

/// Why [`RUNNING`] can always be locked.
const UNHARMED: &str = "no thread panics while it holds the count";

/// Runs `command`, the child for the job `job`, once fewer children run than the computer has
/// processors, and returns what went wrong, if it fails or writes anything to its standard error.
fn wrong(job: usize, mut command: Command) -> Option<String> {
    let most = thread::available_parallelism().map_or(1, usize::from);
    let (count, one_less) = &RUNNING;
    let running = count.lock().expect(UNHARMED);
    *one_less
        .wait_while(running, |running| *running >= most)
        .expect(UNHARMED) += 1;
    let output = command.output();
    *count.lock().expect(UNHARMED) -= 1;
    one_less.notify_one();
    let output = output.expect("the child runs");
    let written = String::from_utf8_lossy(&output.stderr);
    let right = output.status.success() && written.is_empty();
    (!right).then(|| format!("job {job}: {}\n{written}", output.status))
}

/// Runs each of `commands`, and checks that each succeeds and writes nothing to its standard error.
fn check(commands: impl IntoIterator<Item = Command>) {
    let wrong: Vec<String> = thread::scope(|scope| {
        let jobs = commands.into_iter().enumerate();
        let jobs: Vec<_> = jobs
            .map(|(job, command)| scope.spawn(move || wrong(job, command)))
            .collect();
        let ended = jobs
            .into_iter()
            .map(|job| job.join().expect("the job ends"));
        ended.flatten().collect()
    });
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// Returns the bytes that `/proc/self/status` gives for `field`: `VmHWM`, the most memory that this
/// process has ever taken, or `VmSize`, the addresses that it has in use.
fn status(field: &str) -> u64 {
    let status = fs::read_to_string("/proc/self/status").expect("the process's status");
    let kilobytes = status
        .lines()
        .find_map(|line| line.strip_prefix(field))
        .and_then(|rest| rest.strip_prefix(':'))
        .and_then(|rest| rest.trim().strip_suffix("kB"))
        .and_then(|number| number.trim().parse::<u64>().ok());
    kilobytes.expect("the field is there") * 1024
}

/// Checks that the script `name` ended by itself, by `os.exit`, or by the memory limit.
fn judge_end(name: &str, ended: Result<(), Error>) {
    match ended {
        Ok(()) | Err(Error::Limit(Limit::Memory(_)) | Error::Exit { .. }) => {}
        Err(error) => panic!("{name} ends with {error}"),
    }
}

/// Checks that this process has taken at most [`MULTIPLE`] times `limit` since it had taken
/// `before` at most.
fn judge_memory(name: &str, limit: u64, before: u64) {
    // The kernel gives a figure that may be a little too low, so it can seem to fall.
    let taken = status("VmHWM").saturating_sub(before);
    assert!(
        taken <= MULTIPLE * limit,
        "{name} takes {taken} bytes under {limit}"
    );
}

/// Returns the folder of [`operations::state`] for data of `sizes`, which a test makes before it
/// starts the children that share it.
fn folder(sizes: Sizes) -> PathBuf {
    operations::folder(&format!("process-memory-{}", sizes.bytes), sizes)
}

#[test]
fn a_hostile_script_takes_at_most_3_times_its_memory_limit_from_the_system() {
    const TEST: &str = "a_hostile_script_takes_at_most_3_times_its_memory_limit_from_the_system";
    const LIMIT: u64 = 8 << 20;
    let mut scripts = growing();
    scripts.push(every_kind_in_turn());
    scripts.extend(
        HOSTILE
            .iter()
            .map(|&(name, script)| (name.to_owned(), script.to_owned())),
    );
    let Some(job) = job() else {
        return check((0..scripts.len()).map(|job| child(TEST, job)));
    };
    let (name, script) = &scripts[job];
    let before = status("VmHWM");
    let options = Options::trusted()
        .hash_seed(3)
        .limits(Limits::none().memory(LIMIT));
    let mut lua = Lua::new(options).expect("a state");
    lua.set_warning_sink(|_| {});
    let source = format!("global LIMIT = {LIMIT}\n{HEAD}{script}");
    judge_end(name, lua.load(&source).name("=hostile").exec());
    judge_memory(name, LIMIT, before);
}

#[test]
fn an_operation_takes_at_most_3_times_the_memory_limit_from_the_system() {
    const TEST: &str = "an_operation_takes_at_most_3_times_the_memory_limit_from_the_system";
    const LIMIT: u64 = 512 << 10;
    // Each operation takes the most at one of these sizes: two pieces of data and what it makes of
    // them just fit, or one does, or the data alone.
    let shares = [33, 43, 87].map(|percent| sizes(LIMIT * percent / 100));
    let folders = shares.map(folder);
    let Some(job) = job() else {
        return check((0..JOBS).map(|job| child(TEST, job)));
    };
    let operations = operations();
    let mine = || operations.iter().skip(job).step_by(JOBS);
    let run = |operation: &Operation, sizes: Sizes, folder: &Path| {
        let options = Options::trusted()
            .hash_seed(3)
            .limits(Limits::none().memory(LIMIT));
        let mut lua = operations::state(options, sizes, folder);
        lua.load(&source(operation)).name("=operation").exec()
    };
    // Small data first, so that the code which the operations are the first to use is in memory.
    let small = sizes(100_000);
    for operation in mine() {
        judge_end(&operation.name, run(operation, small, &folders[0]));
    }
    let before = status("VmHWM");
    for (sizes, folder) in shares.into_iter().zip(&folders) {
        for operation in mine() {
            let name = format!("{} on {} bytes", operation.name, sizes.bytes);
            judge_end(&name, run(operation, sizes, folder));
            judge_memory(&name, LIMIT, before);
        }
    }
}

#[test]
fn a_script_that_fills_its_process_s_memory_gets_an_error_that_pcall_catches() {
    const TEST: &str = "a_script_that_fills_its_process_s_memory_gets_an_error_that_pcall_catches";
    const ROOM: u64 = 4 << 20;
    let mut scripts = growing();
    // These two check what they do themselves.
    let checked = [
        ("a collection", REFUSED_COLLECTION),
        ("a finalizer", REFUSED_FINALIZER),
    ];
    let first = scripts.len();
    scripts.extend(checked.map(|(name, script)| (name.to_owned(), script.to_owned())));
    let Some(job) = job() else {
        return check((0..scripts.len()).map(|job| limited(TEST, job)));
    };
    let (name, script) = scripts.swap_remove(job);
    in_a_thread(move || {
        let ballast = ballast(ROOM);
        let mut lua = Lua::new(Options::trusted().hash_seed(3)).expect("a state");
        raise_from_load(&mut lua);
        if job >= first {
            let ended = lua.load(&script).name("=checked").exec();
            ended.unwrap_or_else(|error| panic!("{name}: {error}"));
        } else {
            assert!(refused(&mut lua, &name, &script), "{name} ends by itself");
        }
        // The process goes on, and so does the state once there is some memory. It has let go of
        // what the script made, and keeps only the lists in which it noted some of those objects.
        drop(ballast);
        let held: u64 = lua
            .load(SMALL)
            .eval::<i64>()
            .map(i64::unsigned_abs)
            .expect("the chunk runs");
        assert!(held < ROOM / 5, "{name} leaves {held} bytes");
    });
}

#[test]
fn an_operation_that_the_system_refuses_memory_raises_an_error_that_pcall_catches() {
    const TEST: &str =
        "an_operation_that_the_system_refuses_memory_raises_an_error_that_pcall_catches";
    const ROOM: u64 = 1 << 20;
    // One long piece of data and what an operation makes of it don't fit, or two pieces.
    let shares = [45, 85].map(|percent| sizes(ROOM * percent / 100));
    let folders = shares.map(folder);
    let Some(job) = job() else {
        return check((0..JOBS).map(|job| limited(TEST, job)));
    };
    in_a_thread(move || {
        let _ballast = ballast(ROOM);
        let mut refusals = 0;
        for (sizes, folder) in shares.into_iter().zip(&folders) {
            for operation in operations().iter().skip(job).step_by(JOBS) {
                let name = format!("{} on {} bytes", operation.name, sizes.bytes);
                let mut lua = operations::state(Options::trusted().hash_seed(3), sizes, folder);
                raise_from_load(&mut lua);
                refusals += usize::from(refused(&mut lua, &name, &source(operation)));
            }
        }
        assert!(refusals > 0, "the system refuses no operation its memory");
    });
}
