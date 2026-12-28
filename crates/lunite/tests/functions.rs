//! Tests of Rust functions through the public API: `Lua::create_function` and
//! `Context::create_function`, the conversion of their arguments and results, the work units that
//! the values they get count (ADR-0107), the errors they raise and the ones scripts get, and the
//! calls they make back into the state through their `Context`.

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use lunite::{
    Context, Error, ErrorKind, FromLua, Function, Limit, Limits, Lua, Options, State, Table, Type,
    TypeInfo, UserData, UserDataRef, Value, Variadic,
};

/// Returns a state with seed 0.
fn state() -> Lua {
    Lua::new(Options::default().hash_seed(0)).expect("a state")
}

/// Sets the global `name` of `lua` to `function`.
fn set(lua: &mut Lua, name: &str, function: Function) {
    let globals = lua.globals().expect("the globals");
    globals.raw_set(lua, name, function).expect("a store");
}

/// Returns the message of what `source` raised in `lua`, or what it returned.
fn outcome(lua: &mut Lua, source: &str) -> Result<String, String> {
    lua.load(source)
        .name("=s")
        .eval::<String>()
        .map_err(|error| error.to_string())
}

/// Returns what `pcall` gives for `call`, a call in `lua`'s source text, as `ok, value`, with
/// the value as `tostring` writes it.
fn caught(lua: &mut Lua, call: &str) -> String {
    let source = format!("local ok, e = pcall({call}) return f'{{ok}} {{e}}'");
    outcome(lua, &source).expect("pcall returns")
}

#[test]
fn a_rust_function_gets_its_arguments_and_gives_its_results() {
    let mut lua = state();
    let greet = lua
        .create_function(|_, name: String| Ok(format!("hello, {name}")))
        .expect("a function");
    set(&mut lua, "greet", greet);
    assert_eq!(
        outcome(&mut lua, "return greet('world')"),
        Ok("hello, world".to_owned())
    );
    let divide = lua
        .create_function(|_, (a, b): (i64, i64)| Ok((a / b, a % b)))
        .expect("a function");
    set(&mut lua, "divide", divide);
    assert_eq!(
        outcome(&mut lua, "local q, r = divide(17, 5) return f'{q} {r}'"),
        Ok("3 2".to_owned())
    );
    let sum = lua
        .create_function(|_, Variadic(numbers): Variadic<i64>| Ok(numbers.iter().sum::<i64>()))
        .expect("a function");
    set(&mut lua, "sum", sum);
    assert_eq!(
        outcome(&mut lua, "return tostring(sum(1, 2, 3, 4))"),
        Ok("10".to_owned())
    );
    let nothing = lua.create_function(|_, ()| Ok(())).expect("a function");
    set(&mut lua, "nothing", nothing);
    assert_eq!(
        outcome(&mut lua, "return tostring(select('#', nothing(1, 2)))"),
        Ok("0".to_owned())
    );
}

#[test]
fn the_host_calls_a_rust_function_as_any_other() {
    let mut lua = state();
    let double = lua
        .create_function(|_, n: i64| Ok(n * 2))
        .expect("a function");
    assert_eq!(double.call(&mut lua, 21), Ok(42));
}

#[test]
fn an_argument_its_type_can_t_hold_raises_luas_argument_error() {
    let mut lua = state();
    let greet = lua
        .create_function(|_, (name, times): (String, Option<i64>)| {
            Ok(name.repeat(usize::try_from(times.unwrap_or(1)).unwrap_or(0)))
        })
        .expect("a function");
    set(&mut lua, "greet", greet);
    let take = lua
        .create_function(|_, (_, n): (Table, i64)| Ok(n))
        .expect("a function");
    set(&mut lua, "take", take);
    let raised = [
        "return greet(1)",
        "return greet()",
        "return greet('a', 'b')",
        "return take({})",
        // A method call counts the arguments after `self`, as PUC-Rio's `luaL_argerror` does.
        "local t = {take = take} return t:take('x')",
        "local t = {take = take} return t.take(1, 2)",
    ];
    let messages = raised.map(|source| outcome(&mut lua, source));
    assert_eq!(
        messages,
        [
            Err("s:1: bad argument #1 to 'greet' (String expected, got number)".to_owned()),
            Err("s:1: bad argument #1 to 'greet' (String expected, got no value)".to_owned()),
            Err("s:1: bad argument #2 to 'greet' (i64 expected, got string)".to_owned()),
            Err("s:1: bad argument #2 to 'take' (i64 expected, got no value)".to_owned()),
            Err("s:1: bad argument #1 to 'take' (i64 expected, got string)".to_owned()),
            Err("s:1: bad argument #1 to 'take' (Table expected, got number)".to_owned()),
        ]
    );
    // `pcall` catches the error, and the state goes on.
    assert_eq!(
        caught(&mut lua, "greet, true"),
        "false bad argument #1 to 'greet' (String expected, got boolean)"
    );
}

/// An even integer, whose conversion fails with an error of its own for an odd one.
#[derive(Debug)]
struct Even(i64);

impl TypeInfo for Even {
    fn type_info() -> Type {
        Type::Integer
    }
}

impl FromLua for Even {
    fn from_lua<S: State>(value: Value, lua: &mut S) -> Result<Self, Error> {
        i64::from_lua(value, lua).and_then(|n| {
            if n % 2 == 0 {
                Ok(Self(n))
            } else {
                Err(Error::runtime(format!("{n} is odd")))
            }
        })
    }
}

#[test]
fn an_argument_s_own_conversion_error_is_raised_as_it_is() {
    let mut lua = state();
    let half = lua
        .create_function(|_, Even(n): Even| Ok(n / 2))
        .expect("a function");
    set(&mut lua, "half", half);
    assert_eq!(
        outcome(&mut lua, "return tostring(half(8))"),
        Ok("4".to_owned())
    );
    assert_eq!(
        outcome(&mut lua, "return half(7)"),
        Err("7 is odd".to_owned())
    );
    assert_eq!(
        outcome(&mut lua, "return half('x')"),
        Err("s:1: bad argument #1 to 'half' (i64 expected, got string)".to_owned())
    );
}

#[test]
fn a_runtime_error_a_rust_function_returns_reaches_the_script() {
    let mut lua = state();
    let check = lua
        .create_function(|_, id: i64| {
            if id < 0 {
                Err(Error::runtime("negative id"))
            } else {
                Ok(id)
            }
        })
        .expect("a function");
    set(&mut lua, "check", check);
    assert_eq!(caught(&mut lua, "check, -1"), "false negative id");
    // Uncaught, it reaches the host as an error value with no kind, location, or hint.
    let Err(Error::Runtime(error)) = lua.load("check(-1)").exec() else {
        panic!("check(-1) raises a runtime error");
    };
    assert_eq!(error.message, b"negative id");
    assert_eq!(error.value, Value::String(b"negative id".to_vec()));
    assert_eq!(
        (error.kind(), &error.location, &error.hint),
        (None, &None, &None)
    );
}

#[test]
fn an_error_from_a_call_inside_a_rust_function_passes_through_whole() {
    let mut lua = state();
    let relay = lua
        .create_function(|cx, f: Function| f.call::<_, _, Value>(cx, ()))
        .expect("a function");
    set(&mut lua, "relay", relay);
    // An instruction's error keeps its kind and its message.
    let Err(Error::Runtime(error)) = lua
        .load("relay(function() local t = nil return t.x end)")
        .name("=s")
        .exec()
    else {
        panic!("indexing nil raises a runtime error");
    };
    assert_eq!(
        error.message,
        b"s:1: attempt to index a nil value (local 't')"
    );
    assert_eq!(
        error.kind().map(ErrorKind::kind),
        Some(&ErrorKind::NotIndexable("nil"))
    );
    // An error value stays the same value.
    assert_eq!(
        outcome(
            &mut lua,
            "local e = {code = 7} local ok, got = pcall(relay, function() error(e) end) \
             return tostring(got == e)"
        ),
        Ok("true".to_owned())
    );
}

#[test]
fn every_other_error_a_rust_function_returns_becomes_its_message_or_the_vm_s_own() {
    let mut lua = state();
    let mut other = state();
    let foreign = other.create_table().expect("a table");
    let from_other: Function = other
        .load("return function() error({}) end")
        .eval()
        .expect("a function");
    let foreign_error = from_other
        .call::<_, _, ()>(&mut other, ())
        .expect_err("the function raises a table");
    let errors = [
        Error::Memory,
        Error::Internal(ErrorKind::InvalidCode),
        Error::FromLua {
            from: "table",
            to: "i64",
        },
        Error::StateDropped,
        Error::Syntax(b"input:1: unexpected symbol".to_vec()),
        foreign_error,
    ];
    let fails = errors.map(|error| {
        lua.create_function(move |_, ()| Err::<(), _>(error.clone()))
            .expect("a function")
    });
    let [memory, internal, from_lua, dropped, syntax, foreign_value] = fails;
    set(&mut lua, "from_lua", from_lua);
    set(&mut lua, "dropped", dropped);
    set(&mut lua, "syntax", syntax);
    set(&mut lua, "foreign_value", foreign_value);
    assert_eq!(
        caught(&mut lua, "from_lua"),
        "false can't convert a table value to i64"
    );
    assert_eq!(
        caught(&mut lua, "dropped"),
        "false the value's state was dropped"
    );
    assert_eq!(
        caught(&mut lua, "syntax"),
        "false input:1: unexpected symbol"
    );
    // A runtime error whose value is of another state raises the error of using it here.
    assert_eq!(
        caught(&mut lua, "foreign_value"),
        "false the value belongs to another state"
    );
    // Not enough memory reaches the host as it is, and an internal error passes every `pcall`.
    assert_eq!(memory.call::<_, _, ()>(&mut lua, ()), Err(Error::Memory));
    set(&mut lua, "memory", memory);
    assert_eq!(caught(&mut lua, "memory"), "false not enough memory");
    set(&mut lua, "internal", internal);
    assert_eq!(
        lua.load("pcall(internal)").exec(),
        Err(Error::Internal(ErrorKind::InvalidCode))
    );
    drop(foreign);
}

#[test]
fn results_of_another_state_raise_an_error() {
    let mut lua = state();
    let mut other = state();
    let foreign = other.create_table().expect("a table");
    let leak = lua
        .create_function(move |_, ()| Ok(foreign.clone()))
        .expect("a function");
    set(&mut lua, "leak", leak);
    assert_eq!(
        caught(&mut lua, "leak"),
        "false the value belongs to another state"
    );
}

#[test]
fn a_rust_function_uses_its_context_to_make_values_and_call_back() {
    let mut lua = state();
    let make = lua
        .create_function(|cx, (key, value): (String, i64)| {
            let table = cx.create_table()?;
            table.raw_set(cx, key, value)?;
            let inner = cx.create_function(|_, n: i64| Ok(n + 1))?;
            table.raw_set(cx, "next", inner)?;
            Ok(table)
        })
        .expect("a function");
    set(&mut lua, "make", make);
    assert_eq!(
        outcome(
            &mut lua,
            "local t = make('width', 640) return f'{t.width} {t.next(1)}'"
        ),
        Ok("640 2".to_owned())
    );
    let apply = lua
        .create_function(|cx, (f, n): (Function, i64)| f.call::<_, _, i64>(cx, n))
        .expect("a function");
    set(&mut lua, "apply", apply);
    assert_eq!(
        outcome(
            &mut lua,
            "return tostring(apply(function(n) return apply(function(m) return m * 3 end, n) + 1 end, 5))"
        ),
        Ok("16".to_owned())
    );
}

#[test]
fn a_context_debugs_without_its_contents() {
    let mut lua = state();
    let seen = Rc::new(RefCell::new(String::new()));
    let sink = Rc::clone(&seen);
    let look = lua
        .create_function(move |cx: &mut Context<'_>, ()| {
            *sink.borrow_mut() = format!("{cx:?}");
            Ok(())
        })
        .expect("a function");
    assert_eq!(look.call(&mut lua, ()), Ok(()));
    assert!(seen.borrow().starts_with("Context {"), "{}", seen.borrow());
}

#[test]
fn what_a_rust_function_captures_is_dropped_with_it() {
    let mut lua = state();
    let calls = Rc::new(Cell::new(0));
    let counted = Rc::clone(&calls);
    let count = lua
        .create_function(move |_, ()| {
            counted.set(counted.get() + 1);
            Ok(counted.get())
        })
        .expect("a function");
    set(&mut lua, "count", count.clone());
    assert_eq!(
        outcome(&mut lua, "count() return tostring(count())"),
        Ok("2".to_owned())
    );
    assert_eq!(Rc::strong_count(&calls), 2);
    // The global and the handle both keep it; once neither does, the next operation frees it.
    assert_eq!(lua.load("global count count = nil").exec(), Ok(()));
    assert_eq!(Rc::strong_count(&calls), 2);
    drop(count);
    assert_eq!(lua.collect(), Ok(()));
    assert_eq!(Rc::strong_count(&calls), 1);
    // Dropping the state drops every function in it, even one the host still has a handle to,
    // and dropping the handle afterward does nothing.
    let keep = Rc::clone(&calls);
    let kept = lua
        .create_function(move |_, ()| Ok(keep.get()))
        .expect("a function");
    assert_eq!(Rc::strong_count(&calls), 2);
    drop(lua);
    assert_eq!(Rc::strong_count(&calls), 1);
    drop(kept);
    assert_eq!(Rc::strong_count(&calls), 1);
}

#[test]
fn a_handle_a_rust_function_drops_is_released_when_it_returns() {
    let mut lua = state();
    let printed: Rc<RefCell<Vec<u8>>> = Rc::default();
    let sink = Rc::clone(&printed);
    lua.set_output_sink(move |text| sink.borrow_mut().extend_from_slice(text));
    let make = lua
        .create_function(|cx, f: Function| {
            let made: Table = f.call(cx, ())?;
            drop(made);
            Ok(())
        })
        .expect("a function");
    set(&mut lua, "make", make);
    let source = "make(function() return setmetatable({}, {__gc = function() print('gc') end}) end) \
                  print('after')";
    assert_eq!(lua.load(source).exec(), Ok(()));
    assert_eq!(*printed.borrow(), b"gc\nafter\n");
}

/// Makes a Rust function of a state that takes one value.
type Make = fn(&mut Lua) -> Function;

/// A userdata type with nothing but a place for a user value.
struct Holder;

impl UserData for Holder {
    const NAME: &'static str = "Holder";
    const USER_VALUES: u16 = 1;
}

/// Returns a new state without limits whose global `take` is the function that `make` makes, and a
/// function of its scripts that calls `take` with the global `data`, the value of the expression
/// `data`.
fn taking(make: Make, data: &str) -> (Lua, Function) {
    let mut lua = state();
    lua.set_limits(Limits::none());
    let take = make(&mut lua);
    set(&mut lua, "take", take);
    let holder = lua.create_userdata(Holder).expect("a userdata");
    let globals = lua.globals().expect("the globals");
    globals
        .raw_set(&mut lua, "holder", holder)
        .expect("a store");
    let source = format!("global data = {data} return function() take(data) end");
    let call = lua.load(&source).eval().expect("the data");
    (lua, call)
}

/// Returns the least instruction limit under which `function` ends when the host calls it in `lua`.
fn least_limit(lua: &mut Lua, function: &Function) -> u64 {
    let (mut low, mut high) = (0, 1 << 20);
    while high - low > 1 {
        let middle = low + (high - low) / 2;
        lua.set_limits(Limits::none().instructions(middle));
        match function.call::<_, _, ()>(lua, ()) {
            Ok(()) => high = middle,
            Err(error) => {
                assert_eq!(error, Error::Limit(Limit::Instructions(middle)));
                low = middle;
            }
        }
    }
    lua.set_limits(Limits::none());
    high
}

/// Makes a function that takes one argument of type `T`, and does nothing with it.
fn one<T: FromLua + TypeInfo>(lua: &mut Lua) -> Function {
    lua.create_function(|_, _: T| Ok(())).expect("a function")
}

/// Makes a function that reads the field `text` of the table it takes.
fn field(lua: &mut Lua) -> Function {
    lua.create_function(|context, table: Table| {
        table.raw_get::<_, _, String>(context, "text").map(drop)
    })
    .expect("a function")
}

/// Makes a function that calls the function it takes.
fn result(lua: &mut Lua) -> Function {
    lua.create_function(|context, function: Function| {
        function.call::<_, _, String>(context, ()).map(drop)
    })
    .expect("a function")
}

/// Makes a function that reads the user value of the userdata it takes.
fn user_value(lua: &mut Lua) -> Function {
    lua.create_function(|context, holder: UserDataRef| {
        holder.user_value::<_, String>(context, 0).map(drop)
    })
    .expect("a function")
}

#[test]
fn what_a_rust_function_gets_from_the_state_counts_a_unit_for_each_64_bytes_and_each_element() {
    let text = "('x'):rep(N * 64)";
    let dictionary = "(function() local t = {} for i = 0, N do t[i] = i end return t end)()";
    let members = "(function() local s = set() for i = 0, N do s:add(i) end return s end)()";
    let cases: [(&str, Make, &str, u64); 9] = [
        ("a string", one::<String>, text, 1),
        ("any value", one::<Value>, text, 1),
        ("a list of integers", one::<Vec<i64>>, "[1] * N", 1),
        // Each of its strings takes ten units more, one for each 64 bytes.
        (
            "a list of strings",
            one::<Vec<String>>,
            "[('x'):rep(640)] * N",
            11,
        ),
        ("a table's keys from 0", one::<Vec<i64>>, dictionary, 1),
        ("a table's entries", one::<HashMap<i64, i64>>, dictionary, 1),
        ("a set's members", one::<HashSet<i64>>, members, 1),
        ("a table's field", field, "{text = ('x'):rep(N * 64)}", 1),
        (
            "a call's result",
            result,
            "(function() local s = ('x'):rep(N * 64) return function() return s end end)()",
            1,
        ),
    ];
    // Tables of these sizes have no empty slot, which `next` would count too.
    let counts = [64, 1_024];
    for (name, make, data, units) in cases {
        let [few, many] = counts.map(|count| {
            let (mut lua, call) = taking(make, &data.replace('N', &count.to_string()));
            least_limit(&mut lua, &call)
        });
        assert_eq!(many - few, 960 * units, "{name}");
    }
    let [few, many] = counts.map(|count| {
        let (mut lua, call) = taking(user_value, "holder");
        let globals = lua.globals().expect("the globals");
        let holder: UserDataRef = globals.raw_get(&mut lua, "holder").expect("the holder");
        let text = "x".repeat(count * 64);
        assert_eq!(holder.set_user_value(&mut lua, 0, text), Ok(true));
        least_limit(&mut lua, &call)
    });
    assert_eq!(many - few, 960, "a userdata's user value");
}

#[test]
fn a_value_that_the_limit_refuses_to_a_rust_function_is_released() {
    let cases: [(Make, &str); 4] = [
        (one::<String>, "('x'):rep(100000)"),
        (one::<Vec<String>>, "[('x'):rep(100000)]"),
        (one::<HashSet<String>>, "set([('x'):rep(100000)])"),
        (one::<HashMap<String, i64>>, "{[('x'):rep(100000)] = 1}"),
    ];
    for (make, data) in cases {
        let (mut lua, call) = taking(make, data);
        lua.record_collections();
        let bytes_left = |lua: &mut Lua| {
            lua.set_limits(Limits::none());
            lua.collect().expect("a collection");
            lua.collections().last().expect("an entry").after
        };
        let before = bytes_left(&mut lua);
        for _ in 0..3 {
            lua.set_limits(Limits::none().instructions(500));
            assert_eq!(
                call.call::<_, _, ()>(&mut lua, ()),
                Err(Error::Limit(Limit::Instructions(500))),
                "{data}"
            );
        }
        assert_eq!(bytes_left(&mut lua), before, "{data}");
        // The string goes with the global, since nothing else counts it.
        set(&mut lua, "data", call);
        assert!(bytes_left(&mut lua) < before - 100_000, "{data}");
    }
}

#[test]
fn what_the_host_converts_itself_counts_nothing() {
    let mut lua = state();
    lua.set_limits(Limits::none());
    lua.load(
        "global text, items, entries = ('x'):rep(100000), [1] * 10000, {}
         for i = 0, 10000 do entries[i] = i end
         global function same(...) return ... end",
    )
    .exec()
    .expect("the data");
    lua.set_limits(Limits::none().instructions(100));
    let globals = lua.globals().expect("the globals");
    let text: String = globals.raw_get(&mut lua, "text").expect("a string");
    let items: Vec<i64> = globals.raw_get(&mut lua, "items").expect("a list");
    let entries: HashMap<i64, i64> = globals.raw_get(&mut lua, "entries").expect("a table");
    assert_eq!(
        [text.len(), items.len(), entries.len()],
        [100_000, 10_000, 10_000]
    );
    // Nor do the values that it passes to a function and gets back.
    let same: Function = globals.raw_get(&mut lua, "same").expect("a function");
    let (text, items): (String, Vec<i64>) = same.call(&mut lua, (text, items)).expect("a call");
    assert_eq!([text.len(), items.len()], [100_000, 10_000]);
    let evaluated: String = lua.load("return text").eval().expect("a string");
    assert_eq!(evaluated.len(), 100_000);
}
