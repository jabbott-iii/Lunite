//! What the work inside an operation counts against the instruction limit (ADR-0107: an operation
//! whose work grows with its data counts that work). Every operator and every library function is
//! in one of two groups, and so are the other things a script does that can take long: lookups,
//! constructors, calls, formatted strings, compiling a source, collecting garbage, and calling the
//! functions that library functions return.
//!
//! - An operation whose work grows with its data runs on a large input under a small limit, which
//!   must stop it. It must also finish without a limit, so that nothing else stopped it.
//! - An operation whose work doesn't grow runs on a large input too, and must finish under the same
//!   limit.
//!
//! A library function that is in neither group, or in both, fails the test, so a new function has
//! to say which kind it is.
//!
//! The last test checks the exact count of a few scripts, which is the same on every target.

mod operations;

use std::time::Duration;

use lunite::{Clock, Error, Function, Libraries, Limit, Limits, Lua, Options, Value, Variadic};
use lunite_testkit::wrong_counts;
use operations::{
    FIXED_FUNCTIONS, FIXED_OPERATIONS, FIXED_OPERATORS, FUNCTIONS, HIDDEN_WORK, OPERATORS,
    OTHER_OPERATIONS, Operation, PASSING_CALL, Sizes, VARIADIC_FUNCTIONS, VARIADIC_OPERATIONS,
};

/// The instructions and work units that each operation runs within: more than the instructions that
/// run the longest one, and fewer than the work of each one that grows.
const LIMIT: u64 = 1_000;

/// How many values the host gives a function that passes many on. `...` alone copies them within
/// [`LIMIT`], at a work unit for each four, so what else is done with them must pass it.
const MANY: usize = 3_000;

/// The sizes of the data: a string of 100,000 bytes, a list or a table of 10,000 zeros, a set of
/// 2,000 numbers, a function whose code takes 2,000 lines, one with 20,000 local variables, a chain
/// of 1,500 tables, and a stack of 3,000 levels.
const SIZES: Sizes = Sizes {
    bytes: 100_000,
    count: 10_000,
    members: 2_000,
    nodes: 4_096,
    lines: 2_000,
    locals: 20_000,
    links: 1_500,
    many: MANY,
};

/// Work that no run could finish, on lists and tuples of 60 levels that each hold the level below
/// twice, so that few values are reached in 2^60 ways: a name, a chunk that makes the data, and the
/// code of a function that does the work.
const ENDLESS: &[(&str, &str, &str)] = &[
    ("== of nested lists", NESTED, "return a == b"),
    ("< of nested lists", NESTED, "return a < b"),
    ("== of nested tuples", NESTED, "return p == q"),
    ("<= of nested tuples", NESTED, "return p <= q"),
    ("the text of a nested tuple", NESTED, "return tostring(p)"),
];

/// Makes the lists of [`ENDLESS`], `a` and `b`, and its tuples, `p` and `q`.
const NESTED: &str = "\
local function lists() local xs = [0] for i = 0, 60 do xs = [xs, xs] end return xs end
local function tuples() local xs = (0,) for i = 0, 60 do xs = (xs, xs) end return xs end
local a, b, p, q = lists(), lists(), tuples(), tuples()";

/// Makes the data of `operation` in a new state for the test `test`, with no limits, then does the
/// work under `limits`, and returns how it ended.
fn run(operation: &Operation, test: &str, limits: Limits) -> Result<(), Error> {
    let folder = operations::folder(&format!("work-units-{test}"), SIZES);
    let mut lua = operations::state(Options::trusted().hash_seed(3), SIZES, &folder);
    let source = format!(
        "{}\nreturn function(...) {} end",
        operation.data, operation.code
    );
    let function: Function = lua
        .load(&source)
        .name("=data")
        .eval()
        .unwrap_or_else(|error| panic!("{}: {error}", operation.name));
    lua.set_limits(limits);
    function.call(
        &mut lua,
        Variadic(vec![Value::Integer(65); operation.values]),
    )
}

/// Checks that [`LIMIT`] stops each of `operations` in the test `test`, and that each finishes with
/// no limits. Reports every one that doesn't.
#[track_caller]
fn stops(test: &str, operations: impl IntoIterator<Item = Operation>) {
    let mut wrong = Vec::new();
    for operation in operations {
        let limited = run(&operation, test, Limits::none().instructions(LIMIT));
        if limited != Err(Error::Limit(Limit::Instructions(LIMIT))) {
            wrong.push(format!("{}: under the limit: {limited:?}", operation.name));
        }
        let free = run(&operation, test, Limits::none());
        if free != Ok(()) {
            wrong.push(format!("{}: with no limit: {free:?}", operation.name));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[test]
fn a_small_limit_stops_each_operator_on_large_operands() {
    stops("operators", Operation::operators(OPERATORS));
}

#[test]
fn a_small_limit_stops_each_library_function_on_large_data() {
    stops(
        "functions",
        Operation::all(FUNCTIONS, 0)
            .into_iter()
            .chain(Operation::all(VARIADIC_FUNCTIONS, MANY)),
    );
}

#[test]
fn a_small_limit_stops_lookups_calls_constructors_compiling_and_collections_on_large_data() {
    stops(
        "others",
        Operation::all(OTHER_OPERATIONS, 0)
            .into_iter()
            .chain(Operation::all(VARIADIC_OPERATIONS, MANY)),
    );
}

#[test]
fn a_small_limit_stops_the_work_that_an_operations_results_do_not_show() {
    stops("hidden", Operation::all(HIDDEN_WORK, 0));
}

#[test]
fn a_limit_stops_work_on_nested_collections_that_would_never_finish() {
    let limit = 100_000;
    for operation in Operation::all(ENDLESS, 0) {
        assert_eq!(
            run(&operation, "endless", Limits::none().instructions(limit)),
            Err(Error::Limit(Limit::Instructions(limit))),
            "{}",
            operation.name
        );
    }
}

#[test]
fn a_nested_tuple_as_a_key_takes_a_few_units_for_each_level() {
    // A lookup can't stop partway, so it compares each pair of parts once, and finishes.
    let lookup = Operation {
        name: "a lookup of a nested tuple".to_owned(),
        data: format!("{NESTED} local t, u = {{}}, set()"),
        code: "t[p] = 0 u:add(p) return assert(t[q] == 0 and q in u)".to_owned(),
        values: 0,
    };
    assert_eq!(
        run(&lookup, "nested", Limits::none().instructions(LIMIT)),
        Ok(())
    );
}

#[test]
fn a_small_limit_leaves_the_operations_whose_work_does_not_grow() {
    let mut wrong = Vec::new();
    for operation in Operation::operators(FIXED_OPERATORS)
        .into_iter()
        .chain(Operation::all(FIXED_FUNCTIONS, 0))
        .chain(Operation::all(FIXED_OPERATIONS, 0))
        .chain(Operation::all(PASSING_CALL, MANY))
    {
        let ended = run(&operation, "fixed", Limits::none().instructions(LIMIT));
        match ended {
            Ok(()) => {}
            // `os.exit` ends the call.
            Err(Error::Exit { .. }) if operation.name == "os.exit" => {}
            _ => wrong.push(format!("{}: {ended:?}", operation.name)),
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// Lists every function that a script reaches by a name, sorted: each global, each field of a
/// library, as `library.field`, each library that can be called, by its own name, each searcher, as
/// `package.searchers[0]`, and each method and metamethod of a file handle, as `file:read` and
/// `file.__gc`. `package.loaded` and `package.preload` hold modules, not functions of `package`.
const NAMES: &str = "\
local names = []
local function add(name, value) if type(value) == 'function' then names:append(name) end end
for name, value in pairs(_G) do
  add(name, value)
  if type(value) == 'table' and name != '_G' then
    local metatable = getmetatable(value)
    if metatable then add(name, metatable.__call) end
    for field, inner in pairs(value) do
      add(name + '.' + field, inner)
      if type(inner) == 'table' and field not in {loaded = 0, preload = 0} then
        for index, searcher in ipairs(inner) do add(f'{name}.{field}[{index}]', searcher) end
      end
    end
  end
end
local file = debug.getmetatable(io.stdout)
for name, method in pairs(file.__index) do add('file:' + name, method) end
for name, method in pairs(file) do add('file.' + name, method) end
names:sort()
return names
";

#[test]
fn every_library_function_is_in_one_of_the_two_groups() {
    let mut lua = Lua::new(Options::trusted().hash_seed(3)).expect("a state");
    let reached: Vec<String> = lua.load(NAMES).eval().expect("the names");
    let mut listed: Vec<&str> = [FUNCTIONS, VARIADIC_FUNCTIONS, FIXED_FUNCTIONS]
        .concat()
        .iter()
        .map(|&(name, _, _)| name)
        .collect();
    listed.sort_unstable();
    assert_eq!(reached, listed);
}

#[test]
fn the_first_call_of_a_new_state_pays_nothing_for_the_collection_it_starts_with() {
    let limits = Limits::none().instructions(10);
    let mut lua = Lua::new(Options::trusted().hash_seed(3).limits(limits)).expect("a state");
    lua.record_collections();
    // The first instruction runs a collection, over all that the libraries made.
    assert_eq!(lua.load("return 1 + 1").eval::<i64>(), Ok(2));
    assert_eq!(lua.collections().len(), 1);
}

/// A clock that stays at the Unix epoch, as that of the web harness's module does, since a state in
/// a browser has no clock of its own.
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

#[test]
fn a_script_takes_the_same_instructions_and_work_units_on_every_target() {
    let wrong = wrong_counts(|source, memory, limit| {
        let options = Options::default()
            .hash_seed(0)
            .limits(Limits::none())
            .clock(Epoch)
            .libraries(Libraries::ALL);
        let mut lua = Lua::new(options).expect("a state");
        let to_vec = memory.map(|_| lua.create_function(|_, _: Vec<Value>| Ok(())));
        let arguments = to_vec.map(|to_vec| Value::Function(to_vec.expect("a function")));
        let limits = Limits::none().instructions(limit);
        lua.set_limits(memory.map_or(limits, |memory| limits.memory(memory)));
        let ended = lua.load(source).name("=counted").args(arguments).exec();
        match (ended, memory) {
            (Ok(()), None) => true,
            (Err(Error::Limit(Limit::Memory(reached))), Some(memory)) if reached == memory => true,
            (Err(Error::Limit(Limit::Instructions(_))), _) => false,
            (ended, _) => panic!("{ended:?}\n{source}"),
        }
    });
    assert_eq!(wrong, Vec::<String>::new());
}
