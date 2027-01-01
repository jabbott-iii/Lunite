//! Scripts that use a value that names no live object, which only a bug of the host gives them. An
//! instruction that copies the value, calls it, or lets go of it has to fail with an error that
//! reaches the host, and the state has to hold nothing of the call afterward, whether the quick loop
//! runs the script or, once a hook is set, the general code does.

use lunite_bytecode::{Instruction, Prototype};
use lunite_vm::{Arenas, Error, HookSpec, NativeCall, Value, Vm};

/// Sets a hook that no script here runs long enough to reach, so that the general code runs each
/// instruction from here on.
fn hook_nothing(call: &mut NativeCall<'_>) -> Result<(), Error> {
    let hook = HookSpec {
        function: call.callee(),
        count: i64::MAX,
        ..HookSpec::default()
    };
    call.set_hook(None, hook)
}

/// Calls its first argument, and drops the error that the call raises.
fn catch(call: &mut NativeCall<'_>) -> Result<(), Error> {
    let function = call.arguments().first().copied().unwrap_or(Value::Nil);
    call.call(function, &[]).map(drop).or(Ok(()))
}

/// The objects of [`state`]: a table, a function, and a native function that are gone, and a table
/// with a metatable and a list, which are live, and hold the table that is gone.
struct Objects {
    gone: [Value; 3],
    holders: [Value; 2],
}

/// Returns a new state and its objects.
fn state() -> (Vm, Objects) {
    let mut vm = Vm::with_seed(0).expect("a state");
    let table = vm.heap_mut().create_table(0, 0).expect("a table");
    let function = vm.load_text(b"", b"=gone", None).expect("a function");
    let holders = vm
        .load_text(b"local t = ... return {a = t, [0] = t}, [t]", b"=", None)
        .and_then(|holders| vm.call(holders, &[table]))
        .expect("a table and a list");
    let heap = vm.heap_mut();
    let native = heap.create_native(hook_nothing).expect("a function");
    let Ok(Value::Table(meta)) = heap.create_table(0, 0) else {
        panic!("a table");
    };
    heap.set_metatable(holders[0], Some(meta))
        .expect("a metatable");
    // The host lets go of a reference for each that a holder has too, which isn't its to drop.
    for object in [table, table, table, table, function, native] {
        heap.release(object).expect("a live object");
    }
    let objects = Objects {
        gone: [table, function, native],
        holders: [holders[0], holders[1]],
    };
    (vm, objects)
}

/// Returns the error of a use of the object `n` of those of [`state`] that are gone.
fn stale(n: usize) -> Error {
    let (mut vm, objects) = state();
    vm.heap_mut()
        .release(objects.gone[n])
        .expect_err("the object is gone")
}

/// Runs `source` in a new state, and returns its results, or the kind of its error, and the
/// instructions that its last run took.
///
/// Its arguments are three functions that return the table and the functions that are gone, the
/// table and the list that hold the table, a vararg function that has a parameter but no register
/// for it, which the compiler never makes, and [`catch`]. It fails when a run leaves more in the
/// state than the run before it did, or when the state runs no other chunk afterward.
fn run_with(source: &str, hooked: bool) -> (Result<Vec<Value>, Error>, u64) {
    let (mut vm, objects) = state();
    let [table, function, native] = objects.gone.map(|object| {
        vm.heap_mut()
            .create_native_closure(move |call| call.push(object))
            .expect("a native function")
    });
    let mut narrow = Prototype::default();
    narrow.code = vec![Instruction::Return0.encode()];
    (narrow.params, narrow.is_vararg) = (1, true);
    let narrow = vm.load(narrow).expect("the prototype loads");
    let catch = vm.heap_mut().create_native(catch).expect("a function");
    let [holder, list] = objects.holders;
    if hooked {
        let hook = vm.heap_mut().create_native(hook_nothing);
        vm.call(hook.expect("a native function"), &[])
            .expect("the hook is set");
    }
    let source = format!("local table, gone, native, holder, list, narrow, catch = ... {source}");
    let chunk = vm
        .load_text(source.as_bytes(), b"=stale", None)
        .expect("the source compiles");
    // The state keeps the lists that the first runs grew, so the last two are the ones to compare.
    let [_, _, before, last] = [(); 4].map(|()| {
        let started = vm.heap().instructions();
        let ran = vm.call(
            chunk,
            &[table, function, native, holder, list, narrow, catch],
        );
        let count = vm.heap().instructions() - started;
        vm.heap_mut().collect().expect("a collection");
        let ran = ran.map_err(|error| error.kind().clone());
        (ran, count, vm.heap().bytes())
    });
    assert_eq!(last, before, "{source}");
    let other = vm.load_text(b"return 5", b"=other", None).expect("a chunk");
    assert_eq!(vm.call(other, &[]), Ok(vec![Value::Integer(5)]));
    (last.0, last.1)
}

/// Runs `source` in the quick loop and in the general code, as [`run_with`] does, and returns its
/// results, or the kind of its error, which have to be the same, after as many instructions.
fn run(source: &str) -> Result<Vec<Value>, Error> {
    let quick = run_with(source, false);
    assert_eq!(quick, run_with(source, true), "{source}");
    quick.0
}

#[test]
fn a_value_that_is_gone_is_an_error_of_the_instruction_that_copies_it() {
    for source in [
        "local x = holder.a return 1",
        "local x = holder[0] return 1",
        "local x = list[0] return 1",
        "for x in list do end return 1",
        "local x = holder:a() return 1",
        // The quick loop looks for a method once a script has made the VM look for `__index`.
        "local nothing = holder.b local x = holder:a() return 1",
        "local x = table() local y = x return 1",
        "do local x = table() end local y = {} return 1",
        "local t, x = {}, table() t.a = x return 1",
        "local t, x = [1], table() t[0] = x return 1",
        "local v = 1
         local function set(x) nonlocal v v = x end
         set((table())) return 1",
    ] {
        assert_eq!(run(source), Err(stale(0)), "{source}");
    }
}

#[test]
fn a_value_that_is_gone_ends_the_call_or_the_return_that_lets_go_of_it() {
    for source in [
        // A return lets go of the function's registers, and puts its second result in one.
        "local function f(p) return 1 end
         local x = f((table())) return x",
        "local function f(p) return 1, 2 end
         local x, y = f((table())) return x",
        // A call lets go of an argument that its function has no parameter for.
        "local function f() return 1 end
         local x = f((table())) return x",
        // So does a call of a vararg function that has no register for its parameter.
        "local x = narrow((table())) return x",
        // A tail call lets go of a register under an argument, and of one past the last.
        "local function g(p) return p end
         local function f(p) return g(1) end
         local x = f((table())) return x",
        "local function g() return 1 end
         local function f(p) return g() end
         local x = f((table())) return x",
        // A function that captured a local gets its value when the call ends.
        "local function f(p)
             local function g() return p end
             return 1
         end
         local x = f((table())) return x",
        "local function h() return 1 end
         local function f(p)
             local function g() return p end
             return h()
         end
         local x = f((table())) return x",
        // A native function that drops an error lets go of the registers that the error left.
        "catch(function() local x = table() local y = nil + 1 end) return 1",
    ] {
        assert_eq!(run(source), Err(stale(0)), "{source}");
    }
}

#[test]
fn a_call_of_a_function_that_is_gone_fails() {
    for (source, n) in [
        ("local x = gone()() return x", 1),
        ("return gone()()", 1),
        ("local x = native()() return x", 2),
        ("return native()()", 2),
    ] {
        assert_eq!(run(source), Err(stale(n)), "{source}");
    }
}
