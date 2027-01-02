//! Tests of the frames a runtime error holds when it reaches the host, through the embedding API
//! (ADR-0084: `RuntimeError` holds the frames an error left): that they are those of
//! `debug.traceback` at the same point, for every way to raise an error, and what a Rust function
//! that calls back into the script does to them.

use std::cell::RefCell;
use std::rc::Rc;

use lunite::{
    Error, Function, Libraries, Lua, Options, Poll, RuntimeError, Table, Value, Variadic,
};

/// Returns a state with every library and hash seed 0.
fn state() -> Lua {
    Lua::new(Options::default().hash_seed(0).libraries(Libraries::ALL)).expect("a state")
}

/// Makes `function` the global `name` of `lua`.
fn define(lua: &mut Lua, name: &str, function: Function) {
    lua.globals()
        .and_then(|globals| globals.raw_set(lua, name, function))
        .expect("a store");
}

/// Runs `source`, the chunk `@s.lit`, in `lua`, and returns the runtime error it raised.
#[track_caller]
fn raised(lua: &mut Lua, source: &str) -> RuntimeError {
    match lua.load(source).name("@s.lit").exec() {
        Err(Error::Runtime(error)) => *error,
        other => panic!("not a runtime error: {other:?} from {source}"),
    }
}

/// Returns the lines of the frames of `error`.
fn lines(error: &RuntimeError) -> Vec<String> {
    error.traceback.iter().map(ToString::to_string).collect()
}

/// Checks that `source` raises an error in a new state, and that its frames are `expected`.
#[track_caller]
fn leaves(source: &str, expected: &[&str]) {
    assert_eq!(lines(&raised(&mut state(), source)), expected, "{source}");
}

/// Runs `source` in a new state whose global `boom`, a Rust function, raises an error after writing
/// down the traceback that `debug.traceback` gives at that point. Returns the error's frames, and
/// the lines written down.
#[track_caller]
fn both(source: &str) -> (Vec<String>, Vec<String>) {
    let mut lua = state();
    let traceback: Function = lua
        .globals()
        .and_then(|globals| globals.raw_get::<_, _, Table>(&mut lua, "debug"))
        .and_then(|debug| debug.raw_get(&mut lua, "traceback"))
        .expect("debug.traceback");
    let written = Rc::new(RefCell::new(String::new()));
    let text = Rc::clone(&written);
    let boom = lua
        .create_function(move |cx, _: Variadic<Value>| -> Result<(), Error> {
            *text.borrow_mut() = traceback.call(cx, ())?;
            Err(Error::runtime("boom"))
        })
        .expect("a function");
    define(&mut lua, "boom", boom);
    let error = raised(&mut lua, source);
    assert_eq!(error.message, b"boom", "{source}");
    let written = written.borrow().lines().map(str::to_owned).collect();
    (lines(&error), written)
}

#[test]
fn a_failed_assert_on_line_2_gives_line_2() {
    let error = raised(&mut state(), "local n = 0\nassert(n > 0, 'too small')\n");
    assert_eq!(error.message, b"s.lit:2: too small");
    assert_eq!(error.location, None);
    assert_eq!(
        lines(&error),
        ["[C]: in global 'assert'", "s.lit:2: in main chunk"]
    );
    let first = error.traceback.iter().find_map(|frame| frame.line);
    assert_eq!(first, Some(2));
}

#[test]
fn an_error_has_its_frames_however_a_script_raises_it() {
    // An instruction.
    leaves(
        "local function area(shape)\n  return shape.width\nend\nprint(area())",
        &["s.lit:2: in local 'area'", "s.lit:4: in main chunk"],
    );
    // `error`, with a string and with a value that is no string.
    leaves(
        "error('no')",
        &["[C]: in global 'error'", "s.lit:1: in main chunk"],
    );
    leaves(
        "error({})",
        &["[C]: in global 'error'", "s.lit:1: in main chunk"],
    );
    // A library function, of its arguments and of its work.
    leaves(
        "string.rep()",
        &["[C]: in field 'rep'", "s.lit:1: in main chunk"],
    );
    leaves(
        "require 'nothing'",
        &["[C]: in global 'require'", "s.lit:1: in main chunk"],
    );
    // A coroutine catches the error inside it, and `wrap` raises it again in its caller.
    leaves(
        "local f = coroutine.wrap(function() error('no') end)\nf()",
        &["[C]: in local 'f'", "s.lit:2: in main chunk"],
    );
}

#[test]
fn the_frames_are_those_of_debug_traceback_at_the_same_point() {
    for source in [
        "boom()",
        "return boom()",
        "local function f() boom() end\nf()",
        "function g() boom() end\nlocal t = {m = function(self) g() end}\nt:m()",
        "local function v(...) boom() end\nv(1, 2, 3)",
        "local t = {boom}\nt[0]()",
        "for x in boom do end",
        "load('boom()', '=(load)')()",
        // Functions that no Lua function called by a name: one no module holds, a global, a field
        // of a module, and a module's own function.
        "table.sort({3, 2, 1}, function(a, b) boom() end)",
        "function compare(a, b) boom() end\ntable.sort({3, 2, 1}, compare)",
        "local m = {}\npackage.loaded.m = m\nfunction m.zap() boom() end\n('x'):gsub('x', m.zap)",
        "package.loaded.whole = function() boom() end\n('x'):gsub('x', package.loaded.whole)",
        "('x'):gsub('x', boom)",
        // Metamethods, a `__close`, and a hook.
        "local t = setmetatable({}, {__index = function(t, k) boom() end})\nreturn t.x",
        "local t = setmetatable({}, {__index = boom})\nreturn t.x",
        "local t = setmetatable({}, {__tostring = function() boom() end})\nreturn f'{t}'",
        "local t = setmetatable({}, {__call = function(self) boom() end})\nt()",
        "local t <close> = setmetatable({}, {__close = function() boom() end})",
        "debug.sethook(function() boom() end, 'l')\nlocal x = 1\nlocal y = 2",
    ] {
        let (frames, mut written) = both(source);
        // Its first line is a title, and its last stands for the host.
        assert_eq!(written.remove(0), "stack traceback:", "{source}");
        assert_eq!(written.pop().as_deref(), Some("\t[C]: in ?"), "{source}");
        let frames: Vec<_> = frames.iter().map(|frame| format!("\t{frame}")).collect();
        assert_eq!(frames, written, "{source}");
    }
}

#[test]
fn a_function_that_made_a_tail_call_has_no_frame() {
    let (frames, written) = both("local function f() boom() end\nreturn f()");
    assert_eq!(
        frames,
        ["[C]: in global 'boom'", "s.lit:1: in function <s.lit:1>"]
    );
    assert_eq!(
        written[1..],
        [
            "\t[C]: in global 'boom'",
            "\ts.lit:1: in function <s.lit:1>",
            "\t(...tail calls...)",
            "\t[C]: in ?",
        ]
    );
}

#[test]
fn a_stack_of_more_than_22_levels_gives_the_first_10_and_the_last_11() {
    // The levels are `boom`, `r` called n + 1 times, the main chunk, and the host.
    for (n, skipped) in [(18, None), (19, Some(1)), (40, Some(22))] {
        let (frames, mut written) = both(&format!(
            "local function r(n)\n  if n == 0 then boom() end\n  r(n - 1)\n  return 1\nend\nr({n})"
        ));
        let title = skipped.map(|levels| format!("\t...\t(skipping {levels} levels)"));
        assert_eq!(written.get(11).cloned().filter(|_| title.is_some()), title);
        written.retain(|line| !line.contains("skipping"));
        let frames: Vec<_> = frames.iter().map(|frame| format!("\t{frame}")).collect();
        assert_eq!(frames, written[1..written.len() - 1]);
        assert_eq!(frames.len(), if skipped.is_some() { 20 } else { 21 });
    }
}

#[test]
fn a_stack_overflow_gives_the_ends_of_the_stack() {
    let source = "local function r()\n  return 1 + r()\nend\nr()";
    let mut lua = state();
    let error = raised(&mut lua, source);
    assert!(error.message.ends_with(b"stack overflow"));
    let mut expected = vec!["s.lit:2: in upvalue 'r'"; 18];
    expected.extend(["s.lit:2: in local 'r'", "s.lit:4: in main chunk"]);
    assert_eq!(lines(&error), expected);

    // A task's coroutine has no level for the host, so its frames are all 21 levels.
    let script = lua.load(source).name("@s.lit").into_function();
    let mut task = script
        .and_then(|script| lua.spawn(&script, ()))
        .expect("a task");
    match task.resume::<_, ()>(&mut lua, ()).expect("a resume") {
        Poll::Failed(Error::Runtime(error)) => {
            expected.insert(0, "s.lit:2: in upvalue 'r'");
            assert_eq!(lines(&error), expected);
        }
        other => panic!("not a runtime error: {other:?}"),
    }
}

/// Returns a state whose global `call` calls its argument and passes on its error, as a Rust
/// function does with `?`.
fn calling() -> Lua {
    let mut lua = state();
    let call = lua
        .create_function(|cx, function: Function| function.call::<_, _, ()>(cx, ()))
        .expect("a function");
    define(&mut lua, "call", call);
    lua
}

#[test]
fn an_error_a_rust_function_passes_on_keeps_the_frames_of_its_call() {
    // A short string, which the state holds once; a long one, which it doesn't; a value; and an
    // instruction's error.
    for raise in [
        "error('no', 0)".to_owned(),
        format!("error('{}', 0)", "no ".repeat(40)),
        "error({})".to_owned(),
    ] {
        let source = format!("local function f()\n  {raise}\nend\ncall(f)");
        assert_eq!(
            lines(&raised(&mut calling(), &source)),
            [
                "[C]: in global 'error'",
                "s.lit:2: in function <s.lit:1>",
                "[C]: in global 'call'",
                "s.lit:4: in main chunk",
            ],
            "{source}"
        );
    }
    let source = "call(function()\n  local t\n  t.x = 1\nend)";
    assert_eq!(
        lines(&raised(&mut calling(), source)),
        [
            "s.lit:3: in function <s.lit:1>",
            "[C]: in global 'call'",
            "s.lit:1: in main chunk",
        ]
    );
}

#[test]
fn an_error_a_rust_function_raises_in_place_of_another_leaves_its_own_call() {
    let mut lua = state();
    let wrap = lua
        .create_function(|cx, function: Function| {
            function
                .call::<_, _, ()>(cx, ())
                .map_err(|error| Error::runtime(error.to_string()))
        })
        .expect("a function");
    define(&mut lua, "wrap", wrap);
    // The message is the same, but the error is a new one.
    let error = raised(&mut lua, "wrap(function()\n  error('no', 0)\nend)");
    assert_eq!(error.message, b"no");
    assert_eq!(
        lines(&error),
        ["[C]: in global 'wrap'", "s.lit:1: in main chunk"]
    );
}

#[test]
fn a_rust_function_sees_the_frames_unless_the_script_would_catch_the_error() {
    let mut lua = state();
    let seen = Rc::new(RefCell::new(Vec::new()));
    let sink = Rc::clone(&seen);
    let watch = lua
        .create_function(move |cx, function: Function| {
            if let Err(Error::Runtime(error)) = function.call::<_, _, ()>(cx, ()) {
                sink.borrow_mut().push(lines(&error));
            }
            // An error of another operation has none of those frames.
            let table = cx.create_table()?;
            if let Err(Error::Runtime(error)) = table.raw_set(cx, Value::Nil, 1) {
                sink.borrow_mut().push(lines(&error));
            }
            Ok(())
        })
        .expect("a function");
    define(&mut lua, "watch", watch);
    lua.load("local function f() error('no') end\nwatch(f)\npcall(watch, f)")
        .name("@s.lit")
        .exec()
        .expect("a run");
    assert_eq!(
        seen.take(),
        [
            vec![
                "[C]: in global 'error'",
                "s.lit:1: in function <s.lit:1>",
                "[C]: in global 'watch'",
                "s.lit:2: in main chunk",
            ],
            vec![],
            vec![],
            vec![],
        ]
    );
}

#[test]
fn a_finalizer_that_runs_after_the_error_leaves_the_frames_as_they_are() {
    let mut lua = calling();
    let ran = Rc::new(RefCell::new(0));
    let count = Rc::clone(&ran);
    let ignore = lua
        .create_function(move |cx, function: Function| {
            let failed = function.call::<_, _, ()>(cx, ());
            *count.borrow_mut() += 1;
            match failed {
                Err(Error::Runtime(error)) => {
                    assert_eq!(lines(&error), [""; 0]);
                    Ok(())
                }
                other => other,
            }
        })
        .expect("a function");
    define(&mut lua, "ignore", ignore);
    let error = raised(
        &mut lua,
        "local x = setmetatable({}, {__gc = function()\n  ignore(error)\n  call(error)\nend})\nerror('no')",
    );
    assert_eq!(*ran.borrow(), 1);
    assert_eq!(
        lines(&error),
        ["[C]: in global 'error'", "s.lit:5: in main chunk"]
    );
}

#[test]
fn an_error_that_no_call_raised_has_no_frames() {
    let mut lua = state();
    raised(&mut lua, "error('no')");
    let table = lua.create_table().expect("a table");
    match table.raw_set(&mut lua, Value::Nil, 1) {
        Err(Error::Runtime(error)) => assert_eq!(lines(&error), [""; 0]),
        other => panic!("not a runtime error: {other:?}"),
    }
    match Error::runtime("no") {
        Error::Runtime(error) => assert_eq!(lines(&error), [""; 0]),
        other => panic!("not a runtime error: {other:?}"),
    }
}
