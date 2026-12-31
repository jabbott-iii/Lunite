//! Tests of the room that copies for the host need under the memory limit (ADR-0109: the memory
//! limit bounds the process). A script decides how long a string is and how many times a list holds
//! it, so what the API copies out of a state adds up until its conversion ends, and the arguments
//! of a Rust function until the function returns. The first 1,024 bytes need no room. A copy that
//! has none ends with the limit's error, and what the operation took is given back either way.

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use lunite::{
    Error, FromLua, Function, Gc, IntoLua, IntoLuaMulti, Limit, Limits, Lua, Options, Poll, State,
    Table, Type, TypeInfo, UserData, UserDataMethods, UserDataRef, Value, Variadic, Yield,
};

/// The bytes that one conversion copies before it needs room.
const FREE: u64 = 1_024;

/// The bytes that an item counts in a list of Rust values, and in the list of a state's values that
/// it is made from.
const ITEM: u64 = 16;

/// The bytes that a handle counts.
const HANDLE: u64 = 48;

/// The length of the string that a test copies to find how much the state itself holds.
const KNOWN: u64 = 2_000;

/// Returns a state with seed 0 and no limits, whose loop collections run only when the host or the
/// memory limit runs one. Its global `known` is a string of [`KNOWN`] bytes.
fn state() -> Lua {
    let gc = Gc {
        automatic: false,
        ..Gc::default()
    };
    let mut lua = Lua::new(Options::default().hash_seed(0).gc(gc)).expect("a state");
    lua.set_limits(Limits::none());
    run(&mut lua, "global known = ('k'):rep(2000)");
    lua
}

/// Runs `source` in `lua`.
fn run(lua: &mut Lua, source: &str) {
    lua.load(source).exec().expect("the script runs");
}

/// Returns the global `name` of `lua`, converted into `V`.
fn global<V: FromLua>(lua: &mut Lua, name: &str) -> Result<V, Error> {
    lua.globals()?.raw_get(lua, name)
}

/// Runs `operation` in `lua` under a memory limit of `limit` bytes, and returns whether it passed.
/// It may fail only with the limit's error.
fn passes<R>(lua: &mut Lua, limit: u64, operation: &impl Fn(&mut Lua) -> Result<R, Error>) -> bool {
    lua.set_limits(Limits::none().memory(limit));
    let done = operation(lua);
    lua.set_limits(Limits::none());
    match done {
        Ok(_) => true,
        Err(error) => {
            assert_eq!(error, Error::Limit(Limit::Memory(limit)));
            false
        }
    }
}

/// Returns the least memory limit under which `operation` passes in `lua`, found by bisection. The
/// operation runs many times and fails about half of them, so the limit is exact only when each run
/// gives back all that it took.
fn least<R>(lua: &mut Lua, operation: impl Fn(&mut Lua) -> Result<R, Error>) -> u64 {
    let (mut low, mut high) = (0, 1 << 24);
    assert!(passes(lua, high, &operation), "16 MB are enough");
    while high - low > 1 {
        let middle = u64::midpoint(low, high);
        if passes(lua, middle, &operation) {
            high = middle;
        } else {
            low = middle;
        }
    }
    assert!(!passes(lua, high - 1, &operation), "one byte less fails");
    assert!(passes(lua, high, &operation), "and then it passes again");
    high
}

/// Returns the bytes that `operation` needs under the memory limit on top of what `lua` holds.
fn room<R>(lua: &mut Lua, operation: impl Fn(&mut Lua) -> Result<R, Error>) -> u64 {
    // One run makes what the state then keeps, such as the stack of its main thread.
    operation(lua)
        .map(drop)
        .expect("without a limit, it passes");
    let known = least(lua, |lua| global::<String>(lua, "known"));
    least(lua, operation) - (known - KNOWN)
}

#[test]
fn a_copy_of_a_string_needs_room_for_its_bytes() {
    let mut lua = state();
    run(&mut lua, "global text = ('x'):rep(50000)");
    assert_eq!(room(&mut lua, |lua| global::<String>(lua, "text")), 50_000);
    assert_eq!(room(&mut lua, |lua| global::<Vec<u8>>(lua, "text")), 50_000);
    assert_eq!(room(&mut lua, |lua| global::<Value>(lua, "text")), 50_000);
}

#[test]
fn the_first_1024_bytes_of_a_conversion_need_no_room() {
    let mut lua = state();
    // The place of the string in the list of the operation's values takes 16 bytes.
    run(
        &mut lua,
        "global fits, passes = ('x'):rep(1008), ('x'):rep(1009)",
    );
    let known = least(&mut lua, |lua| global::<String>(lua, "known"));
    // Nothing is left under this limit.
    lua.set_limits(Limits::none().memory(known - KNOWN));
    assert_eq!(global(&mut lua, "fits"), Ok("x".repeat(1008)));
    assert_eq!(
        global::<String>(&mut lua, "passes"),
        Err(Error::Limit(Limit::Memory(known - KNOWN)))
    );
    lua.set_limits(Limits::none().memory(known - KNOWN + 1));
    assert_eq!(global(&mut lua, "passes"), Ok("x".repeat(1009)));
}

#[test]
fn the_copies_of_a_list_add_up() {
    let mut lua = state();
    // One string that the list holds ten times counts once in the state and ten times for the host.
    run(
        &mut lua,
        "global strings = [('x'):rep(5000)] * 10
         global numbers = [7] * 10000
         global lists = [ [1] ] * 1000
         global nested = [strings] * 3
         global sequence = {}
         for i = 0, 10 do sequence[i] = strings[0] end",
    );
    // The handle of a list, the values taken out of it, and the Rust list that they convert into.
    let list = |len: u64| ITEM + HANDLE + 2 * ITEM * len;
    assert_eq!(
        room(&mut lua, |lua| global::<Vec<String>>(lua, "strings")),
        list(10) + 10 * 5000 - FREE
    );
    assert_eq!(
        room(&mut lua, |lua| global::<Vec<String>>(lua, "sequence")),
        list(10) + 10 * 5000 - FREE
    );
    assert_eq!(
        room(&mut lua, |lua| global::<Vec<i64>>(lua, "numbers")),
        list(10_000) - FREE
    );
    assert_eq!(
        room(&mut lua, |lua| global::<Vec<Value>>(lua, "lists")),
        list(1000) + 1000 * HANDLE - FREE
    );
    // The lists inside a list add to it, whose place among the values is its item in the outer one.
    assert_eq!(
        room(&mut lua, |lua| global::<Vec<Vec<String>>>(lua, "nested")),
        list(3) + 3 * (list(10) - ITEM + 10 * 5000) - FREE
    );
}

#[test]
fn a_hash_table_takes_twice_the_room_of_its_items() {
    let mut lua = state();
    run(
        &mut lua,
        "global members, entries = set(), {}
         for i = 0, 1000 do members:add(i) entries[i] = i end",
    );
    assert_eq!(
        room(&mut lua, |lua| global::<HashSet<i64>>(lua, "members")),
        ITEM + HANDLE + 1000 * (2 * ITEM + ITEM) - FREE
    );
    assert_eq!(
        room(&mut lua, |lua| global::<HashMap<i64, i64>>(lua, "entries")),
        ITEM + HANDLE + 1000 * (2 * ITEM + 2 * ITEM) - FREE
    );
}

#[test]
fn an_item_of_a_larger_rust_type_counts_the_type_s_size() {
    /// A type of more than 32 bytes, which holds a number.
    struct Wide([i64; 5]);

    impl TypeInfo for Wide {
        fn type_info() -> Type {
            Type::Integer
        }
    }

    impl FromLua for Wide {
        fn from_lua<S: State>(value: Value, lua: &mut S) -> Result<Self, Error> {
            i64::from_lua(value, lua).map(|number| Self([number; 5]))
        }
    }

    let mut lua = state();
    run(&mut lua, "global numbers = [7] * 1000");
    let wide: Vec<Wide> = global(&mut lua, "numbers").expect("a list");
    assert!(wide.iter().all(|item| item.0 == [7; 5]));
    assert_eq!(
        room(&mut lua, |lua| global::<Vec<Wide>>(lua, "numbers")),
        ITEM + HANDLE + 1000 * (ITEM + 40) - FREE
    );
}

#[test]
fn the_results_of_a_call_and_of_a_chunk_add_up() {
    let mut lua = state();
    run(
        &mut lua,
        "global text = ('x'):rep(5000)
         global function many() return text, text, text end",
    );
    let many: Function = global(&mut lua, "many").expect("a function");
    let copies = 3 * (ITEM + 5000) - FREE;
    assert_eq!(
        room(&mut lua, |lua| many
            .call::<_, _, (String, String, String)>(lua, ())),
        copies
    );
    // `Variadic` makes a list of its own.
    assert_eq!(
        room(&mut lua, |lua| many.call::<_, _, Variadic<String>>(lua, ())),
        copies + 3 * ITEM
    );
    // A result that the Rust type leaves out is copied all the same.
    assert_eq!(room(&mut lua, |lua| many.call::<_, _, ()>(lua, ())), copies);
}

#[test]
fn what_a_task_yields_needs_room() {
    let mut lua = state();
    run(&mut lua, "global text = ('x'):rep(5000)");
    let yields = lua
        .load("while true do coroutine.yield(text, text) end")
        .into_function()
        .expect("the chunk compiles");
    let task = RefCell::new(lua.spawn(&yields, ()).expect("a task"));
    let resumed = |lua: &mut Lua| {
        let mut task = task.borrow_mut();
        task.resume::<_, (String, String)>(lua, ())
    };
    let yielded = resumed(&mut lua).expect("a resume");
    assert_eq!(yielded, Poll::Yielded(("x".repeat(5000), "x".repeat(5000))));
    assert_eq!(room(&mut lua, resumed), 2 * (ITEM + 5000) - FREE);
}

#[test]
fn the_arguments_of_a_rust_function_need_room_until_it_returns() {
    let mut lua = state();
    run(
        &mut lua,
        "global text = ('x'):rep(5000)
         global function make() local made = ('y'):rep(20000) end
         global function with(f) f(text, make) end
         global function without(f) f('', make) end",
    );
    let calls = Rc::new(Cell::new(0));
    let count = Rc::clone(&calls);
    let function = lua
        .create_function(move |cx, (text, make): (String, Function)| {
            // The function lets go of its argument early, but it may as well have kept it.
            drop(text);
            count.set(count.get() + 1);
            make.call::<_, _, ()>(cx, ())
        })
        .expect("a function");
    let with: Function = global(&mut lua, "with").expect("a function");
    let without: Function = global(&mut lua, "without").expect("a function");
    let [with, without] = [with, without].map(|caller| {
        room(&mut lua, |lua| {
            caller.call::<_, _, ()>(lua, function.clone())
        })
    });
    assert_eq!(with - without, 2 * ITEM + HANDLE + 5000 - FREE);
    assert!(calls.get() > 0);
    // A script can call the function again and again, since each call gives back what it took.
    lua.set_limits(Limits::none());
    let many = lua
        .load("local f = ... for i = 0, 100 do f(text, make) end")
        .into_function()
        .expect("the chunk compiles");
    assert!(room(&mut lua, |lua| many.call::<_, _, ()>(lua, function.clone())) < with + 100);
}

#[test]
fn a_call_inside_a_conversion_gives_back_its_own_room_alone() {
    /// The string that a script's function returns.
    struct Returned(String);

    impl TypeInfo for Returned {
        fn type_info() -> Type {
            Type::String
        }
    }

    impl FromLua for Returned {
        fn from_lua<S: State>(value: Value, lua: &mut S) -> Result<Self, Error> {
            Function::from_lua(value, lua)
                .and_then(|function| function.call(lua, ()))
                .map(Self)
        }
    }

    let mut lua = state();
    let length = lua
        .create_function(|_, text: String| Ok(i64::try_from(text.len()).unwrap_or(0)))
        .expect("a function");
    let globals = lua.globals().expect("the globals");
    globals
        .raw_set(&mut lua, "length", length)
        .expect("a store");
    run(
        &mut lua,
        "global text, short = ('x'):rep(5000), ('y'):rep(2000)
         local function f() length(short) return text end
         global functions = [f] * 4",
    );
    let returned: Vec<Returned> = global(&mut lua, "functions").expect("the strings");
    assert!(returned.iter().all(|item| item.0 == "x".repeat(5000)));
    // Each call's result adds to the list's copies, and the arguments of the function that it calls
    // are gone by then.
    assert_eq!(
        room(&mut lua, |lua| global::<Vec<Returned>>(lua, "functions")),
        ITEM + HANDLE + 4 * (2 * ITEM + HANDLE + ITEM + 5000) - FREE
    );
}

#[test]
fn a_conversion_that_fails_gives_back_its_room() {
    let mut lua = state();
    run(
        &mut lua,
        "global mixed = [('x'):rep(5000), ('x'):rep(5000), 1]
         global text = ('x'):rep(9000)",
    );
    let known = least(&mut lua, |lua| global::<String>(lua, "known"));
    lua.set_limits(Limits::none().memory(known - KNOWN + 10_000));
    for _ in 0..3 {
        assert_eq!(
            global::<Vec<String>>(&mut lua, "mixed"),
            Err(Error::FromLua {
                from: "number",
                to: "String"
            })
        );
        assert_eq!(global(&mut lua, "text"), Ok("x".repeat(9000)));
    }
}

#[test]
fn an_error_s_value_and_its_message_need_room() {
    let mut lua = state();
    run(
        &mut lua,
        "global text = ('x'):rep(5000) global function fail() error(text, 0) end",
    );
    let fail: Function = global(&mut lua, "fail").expect("a function");
    let known = least(&mut lua, |lua| global::<String>(lua, "known"));
    lua.set_limits(Limits::none().memory(known - KNOWN + 5000));
    let error = fail.call::<_, _, ()>(&mut lua, ()).expect_err("an error");
    let Error::Runtime(error) = error else {
        panic!("not a runtime error: {error}");
    };
    assert_eq!(error.message, "x".repeat(5000).into_bytes());
    assert_eq!(error.value, Value::String("x".repeat(5000).into_bytes()));
    // Without room for them, the host gets the limit's error in their place.
    let limit = known - KNOWN + 4999;
    lua.set_limits(Limits::none().memory(limit));
    assert_eq!(
        fail.call::<_, _, ()>(&mut lua, ()),
        Err(Error::Limit(Limit::Memory(limit)))
    );
    // An error whose value is no string has a short text.
    run(&mut lua, "global function short() error({}) end");
    let short: Function = global(&mut lua, "short").expect("a function");
    assert_eq!(
        short
            .call::<_, _, ()>(&mut lua, ())
            .expect_err("an error")
            .to_string(),
        "(error object is a table value)"
    );
}

#[test]
fn a_message_that_quotes_a_long_name_needs_room_for_its_copies() {
    let mut lua = state();
    let name = "x".repeat(5000);
    let chunk = format!("@{}", "c".repeat(3000));
    let call = lua
        .load(&format!("{name}()"))
        .name(&chunk)
        .into_function()
        .expect("the chunk compiles");
    // The message shows the end of a chunk's long name, and the location holds all of it.
    let expected = format!(
        "...{}:1: attempt to call a nil value (global '{name}')",
        "c".repeat(56)
    );
    let message = |lua: &mut Lua| match call.call::<_, _, ()>(lua, ()) {
        Err(Error::Runtime(error)) => {
            assert_eq!(error.message, expected.as_bytes());
            assert_eq!(error.value, Value::String(expected.clone().into_bytes()));
            let location = error.location.expect("a location");
            assert_eq!(location.chunk, chunk.as_bytes());
            Ok(())
        }
        other => other,
    };
    // The host gets the message once more as the error's value, and the chunk's whole name.
    let copies = u64::try_from(expected.len() + chunk.len()).expect("a length");
    assert_eq!(room(&mut lua, message), copies);
}

/// A type with one field that scripts can set.
struct Counter(i64);

impl UserData for Counter {
    const NAME: &'static str = "Counter";
    const USER_VALUES: u16 = 1;

    fn add_methods(methods: &mut UserDataMethods<Self>) {
        methods.add_setter("n", |_, counter, n: i64| {
            counter.0 = n;
            Ok(())
        });
    }
}

#[test]
fn a_store_to_a_long_field_that_is_not_there_needs_room_for_its_message() {
    let mut lua = state();
    let counter = lua.create_userdata(Counter(0)).expect("a userdata");
    let store = lua
        .load("local counter, name = ... counter[name] = 1")
        .into_function()
        .expect("the chunk compiles");
    let name = "x".repeat(5000);
    let stored = |lua: &mut Lua| store.call::<_, _, ()>(lua, (counter.clone(), name.as_str()));
    let message = format!("Counter has no field '{name}' to set");
    assert_eq!(
        stored(&mut lua).map_err(|error| error.to_string()),
        Err(message.clone())
    );
    // Under every limit, the host gets the whole message or the limit's error.
    let known = least(&mut lua, |lua| global::<String>(lua, "known")) - KNOWN;
    let mut whole = 0;
    for room in (0..30_000).step_by(500) {
        lua.set_limits(Limits::none().memory(known + room));
        match stored(&mut lua).expect_err("no such field") {
            Error::Runtime(error) => {
                assert_eq!(error.message, message.as_bytes());
                whole += 1;
            }
            error => {
                assert_eq!(error, Error::Limit(Limit::Memory(known + room)));
                assert_eq!(whole, 0, "more room never refuses it again");
            }
        }
    }
    assert!((1..60).contains(&whole), "{whole}");
}

#[test]
fn a_user_value_needs_room() {
    let mut lua = state();
    let counter: UserDataRef = lua.create_userdata(Counter(0)).expect("a userdata");
    assert_eq!(
        counter.set_user_value(&mut lua, 0, "x".repeat(5000)),
        Ok(true)
    );
    assert_eq!(
        room(&mut lua, |lua| counter.user_value::<_, String>(lua, 0)),
        5000
    );
}

#[test]
fn the_values_of_a_call_and_of_its_results_need_room_before_they_reach_the_state() {
    let mut lua = state();
    run(&mut lua, "global function none() end");
    let none: Function = global(&mut lua, "none").expect("a function");
    // The API's own list of them comes first, before any reaches the stack.
    let limit = least(&mut lua, |lua| global::<String>(lua, "known")) - KNOWN + 100_000;
    lua.set_limits(Limits::none().memory(limit));
    assert_eq!(
        Variadic(vec![1_i64; 10_000]).into_lua_multi(&mut lua),
        Err(Error::Limit(Limit::Memory(limit)))
    );
    assert_eq!(
        none.call::<_, _, ()>(&mut lua, Variadic(vec![1_i64; 10_000])),
        Err(Error::Limit(Limit::Memory(limit)))
    );
}

#[test]
fn a_collection_that_does_not_fit_leaves_nothing_in_the_state() {
    let mut lua = state();
    let table: Table = lua.create_table().expect("a table");
    let known = least(&mut lua, |lua| global::<String>(lua, "known"));
    lua.set_limits(Limits::none().memory(known - KNOWN + 100_000));
    let limit = Err(Error::Limit(Limit::Memory(known - KNOWN + 100_000)));
    let strings = || (0..100).map(|i| format!("{i:05000}"));
    for _ in 0..3 {
        let list = strings().collect::<Vec<_>>().into_lua(&mut lua);
        assert_eq!(list.map(drop), limit);
        let set = strings().collect::<HashSet<_>>().into_lua(&mut lua);
        assert_eq!(set.map(drop), limit);
        let map = strings().zip(0..).collect::<HashMap<_, i64>>();
        assert_eq!(map.into_lua(&mut lua).map(drop), limit);
        // Each let go of what it had made, so this fits.
        table
            .raw_set(&mut lua, "text", "x".repeat(90_000))
            .expect("room");
        table
            .raw_set(&mut lua, "text", Value::Nil)
            .expect("a store");
    }
}

#[test]
fn a_table_longer_than_any_memory_is_refused_by_the_limit_or_else_by_the_system() {
    let mut lua = state();
    // Its keys are far apart, so its length is more than 2^49, though it holds about 50 keys.
    run(
        &mut lua,
        "global spread = table.create(0, 100)
        local last = 1
        spread[0], spread[1] = true, true
        for i = 0, 48 do
          local key = 2 * last + 1
          spread[key] = true
          if #spread != key + 1 then
            spread[key], key = nil, key + 1
            spread[key] = true
          end
          last = key
        end
        assert(#spread == last + 1 and last > 1 << 49)",
    );
    let copy = |lua: &mut Lua| global::<Vec<Value>>(lua, "spread").map(drop);
    assert_eq!(copy(&mut lua), Err(Error::Memory));
    // 1 TB: less than the 16 bytes for each value take, and more than they would for as many values
    // as 32 bits can count.
    lua.set_limits(Limits::none().memory(1 << 40));
    assert_eq!(copy(&mut lua), Err(Error::Limit(Limit::Memory(1 << 40))));
    lua.set_limits(Limits::none());
    assert_eq!(
        global::<String>(&mut lua, "known").map(|known| known.len()),
        Ok(2000)
    );
}

#[test]
fn a_function_that_yields_gives_back_the_room_of_its_arguments() {
    let mut lua = state();
    run(&mut lua, "global text = ('x'):rep(5000)");
    let wait = lua
        .create_function(|_, text: String| Ok(Yield(i64::try_from(text.len()).unwrap_or(0))))
        .expect("a function");
    let globals = lua.globals().expect("the globals");
    globals.raw_set(&mut lua, "wait", wait).expect("a store");
    let script = lua
        .load("while true do wait(text) end")
        .into_function()
        .expect("the chunk compiles");
    let mut task = lua.spawn(&script, ()).expect("a task");
    let mut resumed = |lua: &mut Lua| task.resume::<_, i64>(lua, ());
    assert_eq!(resumed(&mut lua), Ok(Poll::Yielded(5000)));
    let known = least(&mut lua, |lua| global::<String>(lua, "known")) - KNOWN;
    lua.set_limits(Limits::none().memory(known + 5000));
    for _ in 0..10 {
        assert_eq!(resumed(&mut lua), Ok(Poll::Yielded(5000)));
    }
    lua.set_limits(Limits::none().memory(known + 4999));
    assert_eq!(
        resumed(&mut lua),
        Ok(Poll::Failed(Error::Limit(Limit::Memory(known + 4999))))
    );
}
