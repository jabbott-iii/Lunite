//! Tests that no script changes the standard library (ADR-0098), besides those that
//! `tests/extensions/read_only.lit` and the `lunite` crate's sandbox tests make of every function
//! and field: each library opened by itself, or a second time; a store that leaves a table as it
//! was; the library functions that write to a table, one by one; the metatables that the table of
//! globals may have; and what the host changes. Each runs Lunite source through `Vm::load_text`.

use std::cell::RefCell;
use std::rc::Rc;

use lunite_stdlib::{
    FileAccess, Os, add_source_module, open_base, open_coroutine, open_debug, open_io, open_list,
    open_math, open_os, open_package, open_require, open_set, open_string, open_table, open_tuple,
    open_utf8,
};
use lunite_vm::{Arenas, Error, Handle, Value, Vm};

/// A function that puts a library in a state.
type Open = fn(&mut Vm) -> Result<(), Error>;

/// Each library but the base library, with the name of its table and one of its functions.
const LIBRARIES: [(&str, &str, Open); 12] = [
    ("string", "upper", open_string),
    ("table", "insert", open_table),
    ("list", "append", open_list),
    ("tuple", "count", open_tuple),
    ("set", "add", open_set),
    ("math", "floor", open_math),
    ("utf8", "char", open_utf8),
    ("coroutine", "wrap", open_coroutine),
    ("os", "time", |vm| open_os(vm, Os::All, FileAccess::NoFiles)),
    ("io", "write", |vm| open_io(vm, FileAccess::NoFiles)),
    ("package", "loadlib", |vm| {
        open_package(vm, Rc::new(FileAccess::NoFiles))
    }),
    ("debug", "getinfo", open_debug),
];

/// A state, and what it printed.
struct State {
    vm: Vm,
    output: Rc<RefCell<Vec<u8>>>,
}

impl State {
    /// Returns a state with seed 0 and no library, whose output it keeps.
    fn new() -> Self {
        let mut vm = Vm::with_seed(0).expect("a state");
        let output: Rc<RefCell<Vec<u8>>> = Rc::default();
        let sink = Rc::clone(&output);
        vm.set_output_sink(move |text| sink.borrow_mut().extend_from_slice(text));
        Self { vm, output }
    }

    /// Returns a state with seed 0 and every library.
    fn full() -> Self {
        let mut state = Self::new();
        open_base(&mut state.vm).expect("the base library opens");
        for (name, _, open) in LIBRARIES {
            open(&mut state.vm).unwrap_or_else(|error| panic!("{name}: {error}"));
        }
        state
    }

    /// Runs `source`, and returns what it printed, or the text of its error.
    fn run(&mut self, source: &str) -> Result<String, String> {
        self.output.borrow_mut().clear();
        let chunk = self
            .vm
            .load_text(source.as_bytes(), b"=test", None)
            .expect("the source compiles");
        let ran = self.vm.call(chunk, &[]);
        self.vm.heap_mut().release(chunk).expect("a release");
        match ran {
            Ok(_) => Ok(String::from_utf8_lossy(&self.output.borrow()).into_owned()),
            Err(error) => Err(String::from_utf8_lossy(&self.vm.heap().error_text(&error)).into()),
        }
    }

    /// Checks that `source`, one line of code, raises the error that names `what`.
    #[track_caller]
    fn refuses(&mut self, source: &str, what: &str) {
        assert_eq!(self.run(source), Err(refused(what)), "{source}");
    }

    /// Returns the table `name` of the globals, which keep it.
    fn library(&mut self, name: &str) -> Handle {
        let Value::Table(globals) = self.vm.globals() else {
            panic!("the globals are a table");
        };
        self.field(globals, name)
    }

    /// Returns the table in the field `name` of `table`, which keeps it.
    fn field(&mut self, table: Handle, name: &str) -> Handle {
        let heap = self.vm.heap_mut();
        let key = heap.create_string(name.as_bytes()).expect("a string");
        let held = heap.table_get(table, key).expect("a read");
        for value in [key, held] {
            heap.release(value).expect("a release");
        }
        let Value::Table(held) = held else {
            panic!("{name} is {held:?}");
        };
        held
    }

    /// Sets the field `name` of `table` to `value` as the host does.
    fn set(&mut self, table: Handle, name: &str, value: Value) {
        let heap = self.vm.heap_mut();
        let key = heap.create_string(name.as_bytes()).expect("a string");
        heap.table_set(table, key, value).expect("a store");
        heap.release(key).expect("a release");
    }
}

/// Returns the error that line 1 of `test` raises when it would change `what`.
fn refused(what: &str) -> String {
    format!("test:1: cannot set {what}: the standard library is read-only")
}

#[test]
fn each_library_is_read_only_when_a_host_opens_it_alone_and_again() {
    for (name, function, open) in LIBRARIES {
        let mut state = State::new();
        for _ in 0..2 {
            open(&mut state.vm).expect("the library opens");
            let field = format!("{name}.{function}");
            state.refuses(&format!("{field} = nil"), &format!("'{field}'"));
            state.refuses(&format!("{name}.new = 1"), &format!("'{name}.new'"));
            let global = format!("global {name} {name} = nil");
            state.refuses(&global, &format!("'{name}'"));
        }
    }
}

#[test]
fn the_base_library_is_read_only_when_a_host_opens_it_alone_and_again() {
    let mut state = State::new();
    for _ in 0..2 {
        open_base(&mut state.vm).expect("the library opens");
        for name in ["print", "pcall", "_G", "_VERSION"] {
            state.refuses(&format!("_G.{name} = nil"), &format!("'{name}'"));
        }
        // The rest of the globals are the script's, a library that the host didn't open included.
        assert_eq!(
            state.run("global string = {upper = 1} print(string.upper) string = nil"),
            Ok("1\n".to_owned())
        );
        assert_eq!(state.run("_G.string = nil"), Ok(String::new()));
    }
}

#[test]
fn require_is_read_only_with_and_without_package() {
    let add = |state: &mut State| {
        add_source_module(&mut state.vm, b"mine", b"return 'mine'").expect("a module");
    };
    let mut bare = State::new();
    open_require(&mut bare.vm).expect("`require` opens");
    add(&mut bare);
    let mut full = State::full();
    add(&mut full);
    for state in [&mut bare, &mut full] {
        state.refuses("global require require = nil", "'require'");
        assert_eq!(state.run("return require('mine')"), Ok(String::new()));
    }
}

#[test]
fn a_store_that_would_change_nothing_raises_the_error_too() {
    let mut state = State::full();
    for (source, what) in [
        ("string.upper = string.upper", "'string.upper'"),
        ("string.missing = nil", "'string.missing'"),
        ("rawset(_G, 'print', print)", "'print'"),
        ("setmetatable(string, nil)", "the metatable of 'string'"),
    ] {
        state.refuses(source, what);
    }
    // A key that no table takes has the error that every store of it has, or the library's.
    state.refuses("string[nil] = 1", "'string[?]'");
    state.refuses("string[math.huge - math.huge] = 1", "'string[nan]'");
}

#[test]
fn each_library_function_that_writes_to_a_table_leaves_a_library_as_it_is() {
    let mut state = State::full();
    for (source, what) in [
        ("table.insert(math, 1)", "'math[0]'"),
        ("table.insert(math, 0, 1)", "'math[0]'"),
        ("table.move({1, 2}, 0, 2, 0, math)", "'math[0]'"),
        ("table.remove(math)", "'math[-1]'"),
        ("rawset(math, 0, 1)", "'math[0]'"),
    ] {
        state.refuses(source, what);
    }
    // A function that has nothing to write, or that only reads, takes a library.
    assert_eq!(
        state.run(
            "table.sort(math)
             print(#table.move(math, 0, 0, 0, {}), table.concat(math), table.unpack(math))
             print(next(math) != nil, rawlen(math), rawget(math, 'pi') == math.pi)"
        ),
        Ok("0\t\ntrue\t0\ttrue\n".to_owned())
    );
}

#[test]
fn an_error_has_the_position_of_the_lua_function_that_called_the_native_one() {
    let mut state = State::full();
    assert_eq!(
        state.run(
            "print(pcall(rawset, string, 'upper', 1))
             print(pcall(table.insert, string, 1))
             print(pcall(function()
                 rawset(string, 'upper', 1)
             end))"
        ),
        Ok(
            "false\tcannot set 'string.upper': the standard library is read-only\n\
             false\tcannot set 'string[0]': the standard library is read-only\n\
             false\ttest:4: cannot set 'string.upper': the standard library is read-only\n"
                .to_owned()
        )
    );
}

#[test]
fn the_table_of_globals_takes_a_metatable_that_keeps_the_library() {
    let mut state = State::full();
    for metatable in [
        "{}",
        "{__mode = 'k'}",
        "{__mode = 'nothing'}",
        "{__index = {found = 1}, __newindex = function() end}",
        "nil",
    ] {
        let source =
            format!("setmetatable(_G, {metatable}) setmetatable(package.loaded, {metatable})");
        assert_eq!(state.run(&source), Ok(String::new()), "{metatable}");
    }
    for mode in ["v", "kv", "vk"] {
        let weak = "a metatable with weak values for";
        let globals = format!("setmetatable(_G, {{__mode = '{mode}'}})");
        state.refuses(&globals, &format!("{weak} '_G'"));
        let loaded = format!("setmetatable(package.loaded, {{__mode = '{mode}'}})");
        state.refuses(&loaded, &format!("{weak} 'package.loaded'"));
    }
    // A metamethod that leads to the globals reaches those of a script alone.
    state.refuses("setmetatable({}, {__newindex = _G}).print = nil", "'print'");
    assert_eq!(
        state.run("setmetatable({}, {__newindex = _G}).own = 1 print(_G.own)"),
        Ok("1\n".to_owned())
    );
    // A metatable that is protected says so first.
    assert_eq!(
        state.run("setmetatable(_G, {__metatable = 1}) setmetatable(_G, {__mode = 'v'})"),
        Err("test:1: cannot change a protected metatable".to_owned())
    );
}

#[test]
fn what_the_host_puts_in_a_library_is_read_only_until_the_host_removes_it() {
    let mut state = State::full();
    let Value::Table(globals) = state.vm.globals() else {
        panic!("the globals are a table");
    };
    let string = state.library("string");
    state.set(string, "trim", Value::Integer(1));
    state.set(globals, "print", Value::Integer(2));
    state.refuses("string.trim = 3", "'string.trim'");
    state.refuses("global print print = 3", "'print'");
    state.set(globals, "print", Value::Nil);
    assert_eq!(
        state.run("global print print = 3 print = print + string.trim error(print, 0)"),
        Err("4".to_owned())
    );
    // The library stays in `package.loaded`, which `require` reads, until the host changes it.
    let package = state.library("package");
    let loaded = state.field(package, "loaded");
    state.refuses("package.loaded.math = nil", "'package.loaded.math'");
    state.set(loaded, "math", Value::Integer(5));
    assert_eq!(state.run("error(require('math'), 0)"), Err("5".to_owned()));
    state.refuses("package.loaded.math = nil", "'package.loaded.math'");
    state.set(loaded, "math", Value::Nil);
    assert_eq!(
        state.run("package.loaded.math = 6 error(require('math'), 0)"),
        Err("6".to_owned())
    );
}
