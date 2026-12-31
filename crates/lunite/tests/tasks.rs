//! Tests of scripts that wait on the host through the public API (ADR-0037): Rust functions that
//! return `Yield`, the tasks that `Lua::spawn` makes and `Task::resume` runs, the pauses of a task
//! made with `pause_on_limit`, and the close of a dropped task's coroutine.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use lunite::{
    Api, Error, Function, ItemKind, Limit, Limits, Lua, Options, Poll, Table, Task, Type, Types,
    Value, Variadic, Yield,
};

/// Returns a state with seed 0, and the bytes its scripts print.
fn state(limits: Limits) -> (Lua, Rc<RefCell<Vec<u8>>>) {
    let mut lua = Lua::new(Options::default().hash_seed(0).limits(limits)).expect("a state");
    let printed = Rc::new(RefCell::new(Vec::new()));
    let sink = Rc::clone(&printed);
    lua.set_output_sink(move |text| sink.borrow_mut().extend_from_slice(text));
    let wait = lua
        .create_function(|_, seconds: Value| Ok(Yield(seconds)))
        .expect("a function");
    lua.globals()
        .expect("the globals")
        .raw_set(&mut lua, "wait", wait)
        .expect("a store");
    (lua, printed)
}

/// Returns what `printed` holds, and empties it.
fn take(printed: &Rc<RefCell<Vec<u8>>>) -> String {
    String::from_utf8(printed.take()).expect("UTF-8 output")
}

/// Returns the function that `source`, a chunk named `task`, compiles to in `lua`.
fn function(lua: &mut Lua, source: &str) -> Function {
    lua.load(source)
        .name("=task")
        .into_function()
        .expect("a function")
}

/// Resumes `task` in `lua` with no values, and returns what the resume ended with, its values as
/// they are.
fn resume(task: &mut Task, lua: &mut Lua) -> Poll<Variadic<Value>> {
    task.resume(lua, ()).expect("a resume")
}

/// Returns the message of `error`, a runtime error.
fn message(error: &Error) -> String {
    match error {
        Error::Runtime(error) => String::from_utf8(error.message.clone()).expect("UTF-8"),
        other => panic!("expected a runtime error, got {other:?}"),
    }
}

/// Returns the values `values` holds.
fn values(values: &[Value]) -> Poll<Variadic<Value>> {
    Poll::Yielded(Variadic(values.to_vec()))
}

#[test]
fn a_script_that_calls_wait_three_times_yields_three_times_and_the_host_runs_it_to_its_end() {
    let (mut lua, printed) = state(Limits::default());
    let script = function(
        &mut lua,
        "for i = 0, 3 do print(f'tick {i}') local got = wait(i * 10) print(f'got {got}') end \
         return 'done'",
    );
    let mut task = lua.spawn(&script, ()).expect("a task");
    // Nothing runs until the first resume.
    assert_eq!(take(&printed), "");
    for i in 0..3_i64 {
        let poll: Poll<i64> = task.resume(&mut lua, i * 100).expect("a resume");
        assert_eq!(poll, Poll::Yielded(i * 10));
        let expected = if i == 0 {
            "tick 0\n".to_owned()
        } else {
            format!("got {}\ntick {i}\n", (i - 1) * 100 + 100)
        };
        assert_eq!(take(&printed), expected);
    }
    let poll: Poll<String> = task.resume(&mut lua, 300).expect("a resume");
    assert_eq!(poll, Poll::Done("done".to_owned()));
    assert_eq!(take(&printed), "got 300\n");
    // A task that is done can't be resumed.
    let again = task.resume::<_, ()>(&mut lua, ()).expect_err("a refusal");
    assert_eq!(message(&again), "cannot resume dead coroutine");
}

/// The script that the pause tests run: loops that print, a generator that a coroutine runs, and a
/// protected call, so that a pause falls in each.
const SLICED: &str = "
    local function squares(n)
        return coroutine.wrap(function()
            for i = 0, n do coroutine.yield(i * i) end
        end)
    end
    local total = 0
    for i = 0, 40 do
        total = total + i
        if i % 8 == 0 then print(f'at {i}: {total}') end
    end
    for square in squares(12) do total = total + square end
    local ok, value = pcall(function()
        local s = 0
        for i = 0, 30 do s = s + i end
        return s
    end)
    print(f'squares and sum: {total} {ok} {value}')
    return total
";

#[test]
fn a_task_that_pauses_on_its_limit_goes_on_in_the_next_call_and_prints_what_one_run_prints() {
    // The run with no limit.
    let (mut lua, printed) = state(Limits::default());
    let total: i64 = lua.load(SLICED).name("=task").eval().expect("a run");
    let whole = take(&printed);
    assert_eq!(total, 1286);
    assert_eq!(
        whole,
        "at 0: 0\nat 8: 36\nat 16: 136\nat 24: 300\nat 32: 528\nsquares and sum: 1286 true 435\n"
    );
    // The same script, a slice of 25 instructions at a time.
    let (mut lua, printed) = state(Limits::default().instructions(25));
    let script = function(&mut lua, SLICED);
    let mut task = lua.spawn(&script, ()).expect("a task").pause_on_limit();
    let mut slices = 1;
    let done: i64 = loop {
        match task.resume(&mut lua, ()).expect("a resume") {
            Poll::OutOfBudget => slices += 1,
            Poll::Done(total) => break total,
            other => panic!("expected a pause or the end, got {other:?}"),
        }
    };
    assert_eq!(done, 1286);
    assert_eq!(take(&printed), whole);
    // The same run pauses at the same points every time. The 81 bytes that `print` writes count too.
    assert_eq!(slices, 23);
    let (mut lua, _printed) = state(Limits::default().instructions(25));
    let script = function(&mut lua, SLICED);
    let mut task = lua.spawn(&script, ()).expect("a task").pause_on_limit();
    let mut again = 1;
    while resume(&mut task, &mut lua) == Poll::OutOfBudget {
        again += 1;
    }
    assert_eq!(again, slices);
}

#[test]
fn a_task_that_runs_out_inside_string_rep_stops_with_the_limit_error() {
    let (mut lua, printed) = state(Limits::default().instructions(1000));
    let script = function(
        &mut lua,
        "print('before') local s = string.rep('ab', 100000) print('after')",
    );
    let mut task = lua.spawn(&script, ()).expect("a task").pause_on_limit();
    assert_eq!(
        resume(&mut task, &mut lua),
        Poll::Failed(Error::Limit(Limit::Instructions(1000)))
    );
    assert_eq!(take(&printed), "before\n");
    let again = task.resume::<_, ()>(&mut lua, ()).expect_err("a refusal");
    assert_eq!(message(&again), "cannot resume dead coroutine");
}

/// Runs `source`, a chunk whose arguments are the values that `data` returns, as a task that pauses
/// each time it has taken `limit` instructions and work units, and returns how many slices it took
/// and what ended it.
fn sliced(data: &str, source: &str, limit: u64) -> (usize, Poll<Variadic<Value>>) {
    let (mut lua, _printed) = state(Limits::none());
    let values: Variadic<Value> = lua.load(data).name("=data").eval().expect("the data");
    let script = function(&mut lua, source);
    let mut task = lua.spawn(&script, values).expect("a task").pause_on_limit();
    lua.set_limits(Limits::none().instructions(limit));
    let mut slices = 1;
    loop {
        match resume(&mut task, &mut lua) {
            Poll::OutOfBudget => slices += 1,
            ended => return (slices, ended),
        }
    }
}

/// Returns the end of a task that returned `values`.
fn done(values: &[Value]) -> Poll<Variadic<Value>> {
    Poll::Done(Variadic(values.to_vec()))
}

/// Returns the end of a task that its limit of `limit` instructions stopped.
fn out_of(limit: u64) -> Poll<Variadic<Value>> {
    Poll::Failed(Error::Limit(Limit::Instructions(limit)))
}

#[test]
fn a_task_pauses_in_the_middle_of_a_comparison_and_goes_on() {
    for (data, source, value) in [
        ("[1] * 5000, [1] * 5000", "a == b", true),
        ("[1] * 5000 + [2], [1] * 5000 + [3]", "a == b", false),
        ("[1] * 5000 + [2], [1] * 5000 + [3]", "a < b", true),
        ("(1,) * 5000 + (2,), (1,) * 5000 + (3,)", "a >= b", false),
        ("2, [1] * 5000 + [2]", "a in b", true),
        // Each list holds others, and a pause falls inside those too.
        ("[ [1] * 100] * 50, [ [1] * 100] * 50", "a == b", true),
    ] {
        let source = format!("local a, b = ... return {source}");
        let (slices, ended) = sliced(&format!("return {data}"), &source, 1_000);
        assert_eq!(ended, done(&[Value::Boolean(value)]), "{source}");
        // A pair of elements takes a unit, so 5,000 of them take six slices of 1,000.
        assert_eq!(slices, 6, "{source}");
    }
}

#[test]
fn a_pause_in_a_comparison_leaves_its_coroutine_and_its_metamethods_as_they_were() {
    // The comparison runs in a coroutine that the task resumed.
    let source = "local a, b = ... \
                  local compare = coroutine.wrap(function() coroutine.yield(a == b) return a < b end) \
                  local equal = compare() return equal, compare()";
    let (slices, ended) = sliced("return [1] * 5000 + [2], [1] * 5000 + [3]", source, 1_000);
    assert_eq!(ended, done(&[Value::Boolean(false), Value::Boolean(true)]));
    assert_eq!(slices, 11);
    // Each pair of elements calls an `__eq`, and a pause falls inside those calls too.
    let data = "local calls = 0 \
                local mt = {__eq = function(a, b) nonlocal calls calls = calls + 1 return a.v == b.v end} \
                local a, b = [], [] \
                for i = 0, 300 do \
                  a:append(setmetatable({v = i}, mt)) b:append(setmetatable({v = i}, mt)) \
                end \
                return a, b, function() return calls end";
    let source = "local a, b, calls = ... return a == b, calls()";
    for limit in 20..60 {
        let (slices, ended) = sliced(data, source, limit);
        assert_eq!(
            ended,
            done(&[Value::Boolean(true), Value::Integer(300)]),
            "{limit}"
        );
        assert!(slices > 30, "{limit}: {slices} slices");
    }
}

#[test]
fn a_task_dropped_in_the_middle_of_a_comparison_frees_what_it_compared() {
    let (mut lua, _printed) = state(Limits::none());
    let script = function(
        &mut lua,
        "local a, b = [ [1] * 5000], [ [1] * 5000] return a == b",
    );
    lua.record_collections();
    let mut bytes_left = || {
        let mut task = lua.spawn(&script, ()).expect("a task").pause_on_limit();
        lua.set_limits(Limits::none().instructions(12_000));
        assert_eq!(resume(&mut task, &mut lua), Poll::OutOfBudget);
        drop(task);
        lua.set_limits(Limits::none());
        lua.collect().expect("a collection");
        lua.collections().last().expect("an entry").after
    };
    // The first task grows the state's own lists, which keep their room.
    let settled = bytes_left();
    assert_eq!([bytes_left(), bytes_left()], [settled; 2]);
}

#[test]
fn an_operator_on_collections_gets_one_whole_budget_in_a_task_that_pauses() {
    // Each join takes 600 units, and each operator on two sets of 200 members a unit for each of
    // their 512 nodes, so a slice of 1,000 has too few left for every second one, which runs all
    // the same, and the task pauses after it.
    let count = "local a, b = ... local n = 0 for i = 0, 20 do n = n + #(a OP b) end return n";
    let numbers = "local function numbers(from, to) \
                   local made = set() for i = from, to do made:add(i) end return made end";
    let sets = "numbers(0, 200), numbers(100, 300)";
    for (data, operator, count_of_each) in [
        ("[0] * 300, [0] * 300", "+", 600),
        ("(0,) * 300, (0,) * 300", "+", 600),
        ("[0], 600", "*", 600),
        ("(0,), 600", "*", 600),
        (sets, "|", 300),
        (sets, "&", 100),
        (sets, "-", 100),
        (sets, "^", 200),
    ] {
        let source = count.replace("OP", operator);
        let (slices, ended) = sliced(&format!("{numbers} return {data}"), &source, 1_000);
        assert_eq!(
            ended,
            done(&[Value::Integer(20 * count_of_each)]),
            "{source}"
        );
        assert!(
            (10..=11).contains(&slices),
            "{source}: {slices} slices of {data}"
        );
    }
    // One that takes more than a whole budget ends the task.
    for (data, operator) in [("[0] * 600, [0] * 600", "+"), ("[0], 1001", "*")] {
        let source = count.replace("OP", operator);
        let (slices, ended) = sliced(&format!("return {data}"), &source, 1_000);
        assert_eq!((slices, ended), (1, out_of(1_000)), "{source}");
    }
}

#[test]
fn a_comparison_of_sets_gets_one_whole_budget_in_a_task_that_pauses() {
    // The members of a set share one tuple of 100 values, of which each other set has one of its
    // own, so each lookup takes 102 units, and no pause falls between two. `c` has one member more.
    let data = |members: usize| {
        format!(
            "local function make(count) \
             local part, made = tuple([0] * 100), set() \
             for i = 0, count do made:add((i, part)) end return made end \
             return make({members}), make({members}), make({members} + 1)"
        )
    };
    let yes = Value::Boolean(true);
    for test in ["a == b", "a <= b", "[a] == [b]", "[a] < [c]"] {
        // Each takes 816 units, so the second has too few left in its slice, and runs all the same.
        let twice = format!("local a, b, c = ... return {test}, {test}");
        assert_eq!(
            sliced(&data(8), &twice, 1_000),
            (2, done(&[yes.clone(), yes.clone()])),
            "{test}"
        );
        // One that takes more than a whole budget ends the task, and gives it no wrong answer.
        let once = format!("local a, b, c = ... return {test}");
        assert_eq!(
            sliced(&data(100), &once, 1_000),
            (1, out_of(1_000)),
            "{test}"
        );
    }
}

#[test]
fn a_formatted_field_gets_one_whole_budget_in_a_task_that_pauses() {
    let source = "local width = ... local n = 0 \
                  for i = 0, 20 do n = n + #f'{i:>{width}}' end return n";
    let (slices, ended) = sliced("return 900", source, 1_000);
    assert_eq!(ended, done(&[Value::Integer(20 * 900)]));
    // Two fields fall in a slice, as the joins above do.
    assert_eq!(slices, 11);
    assert_eq!(sliced("return 1100", source, 1_000), (1, out_of(1_000)));
}

#[test]
fn work_that_grows_with_its_data_overruns_a_slice_by_one_budget_at_most() {
    // Joining, writing, and reading what is there already takes the task past its slice, and it
    // pauses at its next instruction.
    for (data, source, value) in [
        // 100,000 bytes are 1,562 units.
        (
            "return ('x'):rep(100000)",
            "local s = ... return #(s + s)",
            Value::Integer(200_000),
        ),
        (
            "return ('x'):rep(100000), ('x'):rep(100000)",
            "local a, b = ... return a == b",
            Value::Boolean(true),
        ),
        (
            // Its text takes a unit for each of its 1,200 bytes.
            "return [1] * 400",
            "local xs = ... return #tostring(xs)",
            Value::Integer(1_200),
        ),
        (
            "return ('x'):rep(1500)",
            "local s = ... print(s) return #s",
            Value::Integer(1_500),
        ),
        (
            "return '--' + ('x'):rep(1500)",
            "local s = ... return type(load(s))",
            Value::String(b"function".to_vec()),
        ),
    ] {
        let (slices, ended) = sliced(data, source, 1_000);
        assert_eq!((slices, ended), (2, done(&[value])), "{source}");
    }
    // An instruction that has gone more than a whole budget past the slice ends the task, so that
    // one that uses the same data over and over stops.
    for (data, source) in [
        (
            "return ('x'):rep(1500)",
            "local s = ... print(s, s, s) return #s",
        ),
        ("return [ [1] * 400] * 3", "return tostring(...)"),
    ] {
        assert_eq!(sliced(data, source, 1_000), (1, out_of(1_000)), "{source}");
    }
}

#[test]
fn a_table_longer_than_any_list_stops_a_task_that_pauses_at_the_memory_limit() {
    let (mut lua, _printed) = state(Limits::none());
    let to_vec = lua
        .create_function(|_, _: Vec<Value>| Ok(()))
        .expect("a function");
    // Its keys are far apart, so `#t` is more than 2^49, though it holds about 50 keys.
    let source = "
        local to_vec = ...
        local t, last = table.create(0, 100), 1
        t[0], t[1] = true, true
        for i = 0, 48 do
          local key = 2 * last + 1
          t[key] = true
          if #t != key + 1 then
            t[key], key = nil, key + 1
            t[key] = true
          end
          last = key
        end
        assert(#t == last + 1 and last > 1 << 49)
        to_vec(t)
    ";
    let script = function(&mut lua, source);
    let mut task = lua.spawn(&script, to_vec).expect("a task").pause_on_limit();
    lua.set_limits(Limits::none().instructions(100_000).memory(6 << 30));
    // The task may go on past its budget to read what is there already, so the memory limit has to
    // say that there is no room for a list of so many values.
    assert_eq!(
        resume(&mut task, &mut lua),
        Poll::Failed(Error::Limit(Limit::Memory(6 << 30)))
    );
}

#[test]
fn a_task_that_pauses_among_its_finalizers_runs_the_rest_at_a_later_collection() {
    let (mut lua, _printed) = state(Limits::none());
    let ran = Rc::new(Cell::new(0));
    let count = Rc::clone(&ran);
    let tick = lua
        .create_function(move |_, _: Value| {
            count.set(count.get() + 1);
            Ok(())
        })
        .expect("a function");
    let globals = lua.globals().expect("the globals");
    globals.raw_set(&mut lua, "tick", tick).expect("a store");
    lua.load(
        "collectgarbage('stop') local gc = {__gc = tick} \
         for i = 0, 3000 do local t = setmetatable({}, gc) t.self = t end",
    )
    .exec()
    .expect("the tables");
    let script = function(
        &mut lua,
        "for i = 0, 5 do collectgarbage() end return 'the end'",
    );
    let mut task = lua.spawn(&script, ()).expect("a task").pause_on_limit();
    lua.set_limits(Limits::none().instructions(1_000));
    // The first collection queues all 3,000, and each takes a unit, so the slice ends among them.
    assert_eq!(resume(&mut task, &mut lua), Poll::OutOfBudget);
    let first = ran.get();
    assert!((900..1_000).contains(&first), "{first} finalizers");
    // The next collections run the ones left, as far as each slice goes.
    let mut slices = 1;
    let ended = loop {
        slices += 1;
        match resume(&mut task, &mut lua) {
            Poll::OutOfBudget => {}
            ended => break ended,
        }
    };
    assert_eq!(ended, done(&[Value::String(b"the end".to_vec())]));
    assert_eq!((slices, ran.get()), (4, 3_000));
}

#[test]
fn a_task_without_pause_on_limit_stops_at_its_limit() {
    let (mut lua, _printed) = state(Limits::default().instructions(100));
    let script = function(&mut lua, "while true do end");
    let mut task = lua.spawn(&script, ()).expect("a task");
    assert_eq!(
        resume(&mut task, &mut lua),
        Poll::Failed(Error::Limit(Limit::Instructions(100)))
    );
}

#[test]
fn the_memory_limit_stops_a_task_that_pauses_on_its_instruction_limit() {
    let (mut lua, _printed) = state(Limits::default().memory(1 << 20).instructions(10_000));
    let script = function(&mut lua, "local t = {} while true do t[#t] = {} end");
    let mut task = lua.spawn(&script, ()).expect("a task").pause_on_limit();
    let failed = loop {
        match resume(&mut task, &mut lua) {
            Poll::OutOfBudget => {}
            other => break other,
        }
    };
    assert_eq!(failed, Poll::Failed(Error::Limit(Limit::Memory(1 << 20))));
}

#[test]
fn a_pause_falls_only_where_nothing_that_cant_yield_runs() {
    // A `table.sort` comparator runs in a plain call, so a budget that runs out inside it stops
    // the task.
    let (mut lua, _printed) = state(Limits::default().instructions(200));
    let script = function(
        &mut lua,
        "local t = {} for i = 0, 50 do t[i] = 50 - i end \
         table.sort(t, function(a, b) return a < b end)",
    );
    let mut task = lua.spawn(&script, ()).expect("a task").pause_on_limit();
    let failed = loop {
        match resume(&mut task, &mut lua) {
            Poll::OutOfBudget => {}
            other => break other,
        }
    };
    assert_eq!(failed, Poll::Failed(Error::Limit(Limit::Instructions(200))));
}

#[test]
fn spawn_passes_its_values_before_the_first_resumes() {
    let (mut lua, _printed) = state(Limits::default());
    let script = function(&mut lua, "return select('#', ...), ...");
    let mut task = lua.spawn(&script, (1, "two")).expect("a task");
    let poll: Poll<(i64, i64, String, bool)> = task.resume(&mut lua, true).expect("a resume");
    assert_eq!(poll, Poll::Done((3, 1, "two".to_owned(), true)));
}

#[test]
fn a_rust_function_yields_any_number_of_values_and_returns_the_next_resumes() {
    let (mut lua, _printed) = state(Limits::default());
    let pair = lua
        .create_function(|_, ()| Ok(Yield((1, "two"))))
        .expect("a function");
    let none = lua
        .create_function(|_, ()| Ok(Yield(())))
        .expect("a function");
    let globals = lua.globals().expect("the globals");
    globals.raw_set(&mut lua, "pair", pair).expect("a store");
    globals.raw_set(&mut lua, "none", none).expect("a store");
    let script = function(
        &mut lua,
        "local a, b = pair() local n = select('#', none()) return a, b, n",
    );
    let mut task = lua.spawn(&script, ()).expect("a task");
    assert_eq!(
        resume(&mut task, &mut lua),
        values(&[Value::Integer(1), Value::String(b"two".to_vec())])
    );
    let poll: Poll<Variadic<Value>> = task.resume(&mut lua, ("x", "y")).expect("a resume");
    assert_eq!(poll, values(&[]));
    let poll: Poll<(String, String, i64)> = task.resume(&mut lua, (1, 2, 3)).expect("a resume");
    assert_eq!(poll, Poll::Done(("x".to_owned(), "y".to_owned(), 3)));
}

#[test]
fn a_script_yields_to_the_host_with_coroutine_yield_and_inside_pcall() {
    let (mut lua, _printed) = state(Limits::default());
    let script = function(
        &mut lua,
        "local a = coroutine.yield('first') local ok, b = pcall(wait, a) return ok, b",
    );
    let mut task = lua.spawn(&script, ()).expect("a task");
    let poll: Poll<String> = task.resume(&mut lua, ()).expect("a resume");
    assert_eq!(poll, Poll::Yielded("first".to_owned()));
    let poll: Poll<i64> = task.resume(&mut lua, 5).expect("a resume");
    assert_eq!(poll, Poll::Yielded(5));
    let poll: Poll<(bool, i64)> = task.resume(&mut lua, 7).expect("a resume");
    assert_eq!(poll, Poll::Done((true, 7)));
}

#[test]
fn a_rust_function_that_yields_outside_a_coroutine_raises_lua_s_error() {
    let (mut lua, _printed) = state(Limits::default());
    let error = lua.load("wait(1)").exec().expect_err("an error");
    assert_eq!(message(&error), "attempt to yield from outside a coroutine");
    let wait: Function = lua
        .globals()
        .expect("the globals")
        .raw_get(&mut lua, "wait")
        .expect("wait");
    let error = wait.call::<_, _, ()>(&mut lua, 1).expect_err("an error");
    assert_eq!(message(&error), "attempt to yield from outside a coroutine");
    // A protected call catches it.
    let caught: String = lua
        .load("local ok, e = pcall(wait, 1) return e")
        .eval()
        .expect("a run");
    assert_eq!(caught, "attempt to yield from outside a coroutine");
}

#[test]
fn a_rust_function_that_yields_inside_a_plain_call_fails_the_task() {
    let (mut lua, _printed) = state(Limits::default());
    let script = function(
        &mut lua,
        "local t = {3, 1, 2} table.sort(t, function(a, b) wait(0) return a < b end)",
    );
    let mut task = lua.spawn(&script, ()).expect("a task");
    match resume(&mut task, &mut lua) {
        Poll::Failed(error) => {
            assert_eq!(message(&error), "attempt to yield across a C-call boundary");
        }
        other => panic!("expected a failure, got {other:?}"),
    }
}

#[test]
fn an_error_that_ends_a_task_keeps_its_location_and_hint() {
    let (mut lua, _printed) = state(Limits::default());
    let script = function(&mut lua, "wait(1)\npirnt('hi')");
    let mut task = lua.spawn(&script, ()).expect("a task");
    assert_eq!(resume(&mut task, &mut lua), values(&[Value::Integer(1)]));
    let Poll::Failed(Error::Runtime(error)) = resume(&mut task, &mut lua) else {
        panic!("expected a runtime error");
    };
    assert_eq!(
        error.message,
        b"task:2: attempt to call a nil value (global 'pirnt')"
    );
    let location = error.location.expect("a location");
    assert_eq!((location.line, location.start, location.end), (2, 8, 13));
    assert_eq!(error.hint.as_deref(), Some("did you mean `print`?"));
}

#[test]
fn an_error_value_that_ends_a_task_is_its_failure() {
    let (mut lua, _printed) = state(Limits::default());
    let script = function(&mut lua, "error({code = 7})");
    let mut task = lua.spawn(&script, ()).expect("a task");
    let Poll::Failed(Error::Runtime(error)) = resume(&mut task, &mut lua) else {
        panic!("expected a runtime error");
    };
    let Value::Table(table) = &error.value else {
        panic!("expected a table");
    };
    assert_eq!(table.raw_get::<_, _, i64>(&mut lua, "code"), Ok(7));
    assert_eq!(error.message, b"(error object is a table value)");
    let script = function(&mut lua, "error('plain', 0)");
    let mut task = lua.spawn(&script, ()).expect("a task");
    let Poll::Failed(error) = resume(&mut task, &mut lua) else {
        panic!("expected a failure");
    };
    assert_eq!(message(&error), "plain");
}

#[test]
fn a_resume_converts_its_values_and_returns_the_error_of_one_that_cant() {
    let (mut lua, _printed) = state(Limits::default());
    let script = function(&mut lua, "wait('text')");
    let mut task = lua.spawn(&script, ()).expect("a task");
    let error = task.resume::<_, i64>(&mut lua, ()).expect_err("an error");
    assert_eq!(
        error,
        Error::FromLua {
            from: "string",
            to: "i64"
        }
    );
}

#[test]
fn dropping_a_task_closes_its_coroutine_at_the_state_s_next_operation() {
    let (mut lua, printed) = state(Limits::default());
    let script = function(
        &mut lua,
        "local function closing(name) \
             return setmetatable({}, {__close = function(_, e) print(name, e) end}) \
         end \
         local first <close> = closing('first') \
         local second <close> = closing('second') \
         wait(1) print('never')",
    );
    let mut task = lua.spawn(&script, ()).expect("a task");
    assert_eq!(resume(&mut task, &mut lua), values(&[Value::Integer(1)]));
    drop(task);
    assert_eq!(take(&printed), "");
    lua.collect().expect("a collection");
    assert_eq!(take(&printed), "second\tnil\nfirst\tnil\n");
}

#[test]
fn a_task_dropped_inside_a_rust_function_closes_at_the_host_s_next_operation() {
    let (mut lua, printed) = state(Limits::default());
    let script = function(
        &mut lua,
        "local x <close> = setmetatable({}, {__close = function() print('closed') end}) wait(1)",
    );
    let mut task = lua.spawn(&script, ()).expect("a task");
    assert_eq!(resume(&mut task, &mut lua), values(&[Value::Integer(1)]));
    let kept = RefCell::new(Some(task));
    let release = lua
        .create_function(move |_, ()| {
            kept.borrow_mut().take();
            Ok(())
        })
        .expect("a function");
    lua.globals()
        .expect("the globals")
        .raw_set(&mut lua, "release", release)
        .expect("a store");
    lua.load("release() print('after')").exec().expect("a run");
    assert_eq!(take(&printed), "after\n");
    lua.load("print('next')").exec().expect("a run");
    assert_eq!(take(&printed), "closed\nnext\n");
}

#[test]
fn the_errors_of_a_dropped_task_s_close_are_dropped_and_their_values_released() {
    let (mut lua, printed) = state(Limits::default());
    // A weak table that sees each error value until it is freed.
    lua.load("global seen = setmetatable({}, {__mode = 'k'})")
        .exec()
        .expect("a run");
    // A `__close` that raises an error.
    let script = function(
        &mut lua,
        "local x <close> = setmetatable({}, {__close = function() \
             print('closing') local e = {} seen[e] = true error(e) \
         end}) \
         wait(1)",
    );
    let mut task = lua.spawn(&script, ()).expect("a task");
    assert_eq!(resume(&mut task, &mut lua), values(&[Value::Integer(1)]));
    drop(task);
    // A task that an error ended, whose close returns the error.
    let script = function(&mut lua, "local e = {} seen[e] = true error(e)");
    let mut failed = lua.spawn(&script, ()).expect("a task");
    assert!(matches!(resume(&mut failed, &mut lua), Poll::Failed(_)));
    drop(failed);
    // A task that never ran.
    drop(lua.spawn(&script, ()).expect("a task"));
    lua.collect().expect("a collection");
    assert_eq!(take(&printed), "closing\n");
    let left: i64 = lua
        .load("local n = 0 for _ in pairs(seen) do n = n + 1 end return n")
        .eval()
        .expect("a run");
    assert_eq!(left, 0);
}

#[test]
fn dropping_a_paused_task_closes_it_and_leaves_the_coroutines_it_resumed_dead() {
    let (mut lua, printed) = state(Limits::default().instructions(60));
    let script = function(
        &mut lua,
        "global seen = setmetatable({}, {__mode = 'k'}) \
         seen[coroutine.running()] = true \
         local outer <close> = setmetatable({}, {__close = function() print('outer') end}) \
         global inner = coroutine.create(function() \
             local x <close> = setmetatable({}, {__close = function() print('inner') end}) \
             while true do end \
         end) \
         seen[inner] = true \
         coroutine.resume(inner)",
    );
    let mut task = lua.spawn(&script, ()).expect("a task").pause_on_limit();
    while resume(&mut task, &mut lua) == Poll::OutOfBudget {
        if lua
            .load("return inner != nil and coroutine.status(inner) == 'normal'")
            .eval::<bool>()
            .expect("a run")
        {
            break;
        }
    }
    drop(task);
    lua.collect().expect("a collection");
    assert_eq!(take(&printed), "outer\n");
    let status: String = lua
        .load("return coroutine.status(inner)")
        .eval()
        .expect("a run");
    assert_eq!(status, "dead");
    // Once nothing refers to them, both coroutines are freed.
    drop(script);
    lua.load("global inner inner = nil").exec().expect("a run");
    lua.collect().expect("a collection");
    let left: i64 = lua
        .load("local n = 0 for _ in pairs(seen) do n = n + 1 end return n")
        .eval()
        .expect("a run");
    assert_eq!(left, 0);
}

#[test]
fn a_task_s_coroutine_that_a_script_resumes_is_a_coroutine_like_any_other() {
    let (mut lua, _printed) = state(Limits::default());
    let script = function(
        &mut lua,
        "global running = coroutine.running() wait(1) return 'end'",
    );
    let mut task = lua.spawn(&script, ()).expect("a task");
    assert_eq!(resume(&mut task, &mut lua), values(&[Value::Integer(1)]));
    let resumed: (bool, String) = lua
        .load("return coroutine.resume(running)")
        .eval()
        .expect("a run");
    assert_eq!(resumed, (true, "end".to_owned()));
    let again = task.resume::<_, ()>(&mut lua, ()).expect_err("a refusal");
    assert_eq!(message(&again), "cannot resume dead coroutine");
}

#[test]
fn a_task_s_coroutine_that_a_paused_task_resumed_cant_be_resumed_or_closed() {
    let (mut lua, printed) = state(Limits::default().instructions(60));
    let inner = function(
        &mut lua,
        "global inner = coroutine.running() wait(0) \
         local x <close> = setmetatable({}, {__close = function() print('inner') end}) \
         while true do end",
    );
    let mut inner_task = lua.spawn(&inner, ()).expect("a task");
    assert_eq!(
        resume(&mut inner_task, &mut lua),
        values(&[Value::Integer(0)])
    );
    // The outer task resumes the inner task's coroutine, which loops until the budget runs out.
    let outer = function(&mut lua, "coroutine.resume(inner)");
    let mut outer_task = lua.spawn(&outer, ()).expect("a task").pause_on_limit();
    assert_eq!(resume(&mut outer_task, &mut lua), Poll::OutOfBudget);
    let status: String = lua
        .load("return coroutine.status(inner)")
        .eval()
        .expect("a run");
    assert_eq!(status, "normal");
    let refused = inner_task
        .resume::<_, ()>(&mut lua, ())
        .expect_err("a refusal");
    assert_eq!(message(&refused), "cannot resume non-suspended coroutine");
    // Its close is refused too, and the error dropped.
    drop(inner_task);
    lua.collect().expect("a collection");
    assert_eq!(take(&printed), "");
    // The outer task goes on, still in the inner task's loop.
    assert_eq!(resume(&mut outer_task, &mut lua), Poll::OutOfBudget);
    // Dropping the outer task leaves the inner task's coroutine dead, without its close.
    drop(outer_task);
    lua.collect().expect("a collection");
    assert_eq!(take(&printed), "");
    let status: String = lua
        .load("return coroutine.status(inner)")
        .eval()
        .expect("a run");
    assert_eq!(status, "dead");
}

#[test]
fn a_task_is_checked_against_its_state() {
    let (mut lua, _printed) = state(Limits::default());
    let (mut other, _other_printed) = state(Limits::default());
    let script = function(&mut lua, "return ...");
    let foreign: Table = other.create_table().expect("a table");
    assert_eq!(other.spawn(&script, ()).map(drop), Err(Error::WrongState));
    assert_eq!(
        lua.spawn(&script, foreign.clone()).map(drop),
        Err(Error::WrongState)
    );
    let mut task = lua.spawn(&script, ()).expect("a task");
    assert_eq!(task.resume::<_, ()>(&mut other, ()), Err(Error::WrongState));
    assert_eq!(
        task.resume::<_, ()>(&mut lua, foreign),
        Err(Error::WrongState)
    );
    // The refusals left the task to run.
    let poll: Poll<i64> = task.resume(&mut lua, 4).expect("a resume");
    assert_eq!(poll, Poll::Done(4));
}

#[test]
fn an_installed_host_function_yields_as_one_the_host_made() {
    let api = Api::new()
        .function("wait", |_, seconds: f64| Ok(Yield(seconds)))
        .doc("Pauses the script until the host resumes it.")
        .params(["seconds"]);
    let mut lua = Lua::new(Options::default()).expect("a state");
    lua.install(&api).expect("an install");
    let script = function(&mut lua, "wait(1.0) return 'later'");
    let mut task = lua.spawn(&script, ()).expect("a task");
    assert_eq!(
        task.resume(&mut lua, ()),
        Ok(Poll::Yielded(Value::Float(1.0)))
    );
    assert_eq!(
        task.resume(&mut lua, ()),
        Ok(Poll::Done(Value::String(b"later".to_vec())))
    );
    // The function's results are any values, since they are the next resume's.
    let ItemKind::Function(signature) = api.items()[0].kind() else {
        panic!("expected a function");
    };
    assert_eq!(signature.params, Types::new(vec![Type::Number], None));
    assert_eq!(signature.results, Types::new(Vec::new(), Some(Type::Any)));
}

#[test]
fn a_limit_that_stops_a_finalizer_after_a_task_returns_is_the_resume_s_error() {
    let (mut lua, _printed) = state(Limits::default().instructions(1000));
    let script = function(
        &mut lua,
        "local x = setmetatable({}, {__gc = function() while true do end end}) return 1",
    );
    let mut task = lua.spawn(&script, ()).expect("a task");
    assert_eq!(
        task.resume::<_, i64>(&mut lua, ()),
        Err(Error::Limit(Limit::Instructions(1000)))
    );
    let again = task.resume::<_, ()>(&mut lua, ()).expect_err("a refusal");
    assert_eq!(message(&again), "cannot resume dead coroutine");
}
