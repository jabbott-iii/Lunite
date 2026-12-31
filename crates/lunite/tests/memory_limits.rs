//! Every operator and library function of `operations/mod.rs` under many memory limits, from one
//! that leaves no byte to the least one that is enough for the operation (ADR-0109: the memory
//! limit bounds the process). So each operation is stopped at nearly every place where it asks for
//! memory, and wherever that is:
//!
//! - it ends with the limit's error, and with nothing else;
//! - a smaller limit stops it too;
//! - it leaves nothing behind: the state then holds no more than after a run without a limit.

mod operations;

use std::path::Path;
use std::thread;

use lunite::{Error, Function, Limit, Limits, Lua, Options, Value, Variadic};
use operations::{
    FIXED_FUNCTIONS, FIXED_OPERATIONS, FIXED_OPERATORS, FUNCTIONS, HIDDEN_WORK, OPERATORS,
    OTHER_OPERATIONS, Operation, PASSING_CALL, Sizes, VARIADIC_FUNCTIONS, VARIADIC_OPERATIONS,
};

/// The sizes of the data, each a little more than fits in the 1,024 bytes that a buffer may take
/// without room under the limit.
const GROWING: Sizes = Sizes {
    bytes: 1_500,
    count: 100,
    members: 100,
    nodes: 64,
    lines: 300,
    locals: 100,
    links: 10,
    many: 1_100,
};

/// The sizes for the operations whose work doesn't grow with their data. Some of them look at the
/// value at 5,000.
const FIXED: Sizes = Sizes {
    count: 5_001,
    ..GROWING
};

/// Room that is enough for each operation on such data.
const ENOUGH: u64 = 1 << 17;

/// Into how many equal parts the room that an operation needs is divided. It runs with room for
/// each number of them, besides the runs that find how much it needs.
const PARTS: u64 = 25;

/// A state in which one operation runs again and again, each time on new data.
struct Runs {
    lua: Lua,
    /// A chunk that makes the data, and returns the function that does the work.
    source: String,
    /// The values that the function gets.
    values: Vec<Value>,
    sizes: Sizes,
    /// Returns the bytes that the state holds.
    count: Function,
}

/// How one run ended, and what it left.
struct Run {
    ended: Result<(), Error>,
    limit: u64,
    /// The bytes that the state holds after the run and a loop collection.
    left: u64,
}

impl Runs {
    fn new(operation: &Operation, sizes: Sizes, folder: &Path) -> Self {
        let mut lua = operations::state(Options::trusted().hash_seed(3), sizes, folder);
        let count = "return function() return math.tointeger(collectgarbage('count') * 1024) end";
        Self {
            count: lua.load(count).eval().expect("the chunk runs"),
            lua,
            source: format!(
                "{}\nreturn function(...) {} end",
                operation.data, operation.code
            ),
            values: vec![Value::Integer(65); operation.values],
            sizes,
        }
    }

    /// Returns the bytes that the state holds.
    fn held(&mut self) -> u64 {
        let held: i64 = self.count.call(&mut self.lua, ()).expect("the count");
        held.unsigned_abs()
    }

    /// Makes the operation's data without a limit, and does its work under a memory limit that
    /// leaves room for `room` bytes.
    fn run(&mut self, room: u64) -> Run {
        self.lua.set_input_source(operations::input(self.sizes));
        let work: Function = self.lua.load(&self.source).eval().expect("the chunk runs");
        let limit = self.held().saturating_add(room);
        self.lua.set_limits(Limits::none().memory(limit));
        let ended = work.call(&mut self.lua, Variadic(self.values.clone()));
        self.lua.set_limits(Limits::none());
        drop(work);
        self.lua.collect().expect("a collection");
        let left = self.held();
        Run { ended, limit, left }
    }
}

/// Runs `operation` with more and less room, and returns what is wrong with how it ended, if
/// anything is.
fn wrong(operation: &Operation, sizes: Sizes, folder: &Path) -> Vec<String> {
    let mut runs = Runs::new(operation, sizes, folder);
    // What the state keeps for good, such as a longer stack, it has after two runs.
    let free = [u64::MAX, u64::MAX].map(|room| runs.run(room));
    let most = free.iter().map(|run| run.left).max();
    let mut wrong = Vec::new();
    // Returns whether the operation finishes with room for `room` bytes.
    let mut passes = |room: u64| {
        let run = runs.run(room);
        let passed = run.ended == free[0].ended;
        if !passed && run.ended != Err(Error::Limit(Limit::Memory(run.limit))) {
            wrong.push(format!("with room for {room} bytes: {:?}", run.ended));
        }
        if Some(run.left) > most {
            wrong.push(format!(
                "with room for {room} bytes: {} bytes left, and not {most:?}",
                run.left
            ));
        }
        passed
    };
    let mut needed = 0;
    if !passes(0) {
        let mut least = 0;
        needed = ENOUGH;
        while needed - least > 1 {
            let middle = u64::midpoint(least, needed);
            if passes(middle) {
                needed = middle;
            } else {
                least = middle;
            }
        }
    }
    let passing: Vec<u64> = (1..PARTS)
        .map(|parts| needed * parts / PARTS)
        .filter(|&room| room < needed && passes(room))
        .collect();
    if !passing.is_empty() {
        wrong.push(format!("needs {needed} bytes, and {passing:?} are enough"));
    }
    if !matches!(free[0].ended, Ok(()) | Err(Error::Exit { .. })) || needed == ENOUGH {
        wrong.push(format!("{:?} with {needed} bytes", free[0].ended));
    }
    wrong
        .into_iter()
        .map(|wrong| format!("{}: {wrong}", operation.name))
        .collect()
}

#[test]
fn a_memory_limit_stops_each_operation_wherever_it_asks_for_memory_and_leaves_nothing_behind() {
    let growing = [
        Operation::operators(OPERATORS),
        Operation::operators(FIXED_OPERATORS),
        Operation::all(FUNCTIONS, 0),
        Operation::all(OTHER_OPERATIONS, 0),
        Operation::all(HIDDEN_WORK, 0),
        Operation::all(VARIADIC_FUNCTIONS, GROWING.many),
        Operation::all(VARIADIC_OPERATIONS, GROWING.many),
        Operation::all(PASSING_CALL, GROWING.many),
    ];
    let fixed = [
        Operation::all(FIXED_FUNCTIONS, 0),
        Operation::all(FIXED_OPERATIONS, 0),
    ];
    let operations: Vec<(Operation, Sizes)> = growing
        .concat()
        .into_iter()
        .map(|operation| (operation, GROWING))
        .chain(
            fixed
                .concat()
                .into_iter()
                .map(|operation| (operation, FIXED)),
        )
        .collect();
    // Each thread runs its share of the operations, with files of its own.
    let threads = thread::available_parallelism().map_or(1, usize::from);
    let wrong: Vec<String> = thread::scope(|scope| {
        let threads: Vec<_> = (0..threads)
            .map(|thread| {
                let share = operations.iter().skip(thread).step_by(threads);
                scope.spawn(move || -> Vec<String> {
                    let folder = operations::folder(&format!("memory-limits-{thread}"), GROWING);
                    share
                        .flat_map(|(operation, sizes)| wrong(operation, *sizes, &folder))
                        .collect()
                })
            })
            .collect();
        let ended = threads.into_iter().map(thread::ScopedJoinHandle::join);
        ended
            .flat_map(|wrong| wrong.expect("no thread panics"))
            .collect()
    });
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}
