//! Whom the functions of a chunk belong to: `Heap::set_owner` gives a chunk's functions an owner,
//! a number of the host's, and `NativeCall::caller_owner` tells a native function whose code called
//! it, however many native functions, protected calls, and coroutines lie between them. A chunk
//! that a native function loads belongs to its caller's owner. The standard library's `require`
//! rests on both, to give each script crate its own names (ADR-0081: packages are Rust crates).

use std::num::NonZeroU32;

use lunite_vm::{Arenas, Detail, Error, NativeCall, NativeFunction, Owner, Value, Vm};

/// Returns the owner that `number` stands for.
fn owner(number: u32) -> Owner {
    Owner(NonZeroU32::new(number).expect("an owner's number isn't 0"))
}

/// Pushes the number of the caller's owner, or `nil` when it has none.
fn whose(call: &mut NativeCall<'_>) -> Result<(), Error> {
    let owner = call.caller_owner();
    call.push(owner.map_or(Value::Nil, |owner| Value::Integer(owner.0.get().into())))
}

/// Returns the argument at `index`, or `nil` past the last.
fn argument(call: &NativeCall<'_>, index: usize) -> Value {
    call.arguments().get(index).copied().unwrap_or(Value::Nil)
}

/// Calls its first argument with a plain call, drops its results or its error, and then pushes the
/// number of the caller's owner.
fn after(call: &mut NativeCall<'_>) -> Result<(), Error> {
    let function = argument(call, 0);
    let dropped = match call.call(function, &[]) {
        Ok(results) => results,
        Err(Error::Value(value)) => vec![value],
        Err(_) => Vec::new(),
    };
    for value in dropped {
        call.heap().release(value)?;
    }
    whose(call)
}

/// Calls its first argument with its others by a plain call, and pushes its results.
fn through(call: &mut NativeCall<'_>) -> Result<(), Error> {
    let arguments = call.arguments().to_vec();
    let results = arguments
        .split_first()
        .map_or(Ok(Vec::new()), |(&function, rest)| {
            call.call(function, rest)
        })?;
    results.into_iter().try_for_each(|result| call.push(result))
}

/// Loads its first argument, a string of source text, and pushes its function.
fn load(call: &mut NativeCall<'_>) -> Result<(), Error> {
    let source = match argument(call, 0) {
        Value::String(handle) => call.heap().string_bytes(handle)?.to_vec(),
        _ => Vec::new(),
    };
    let function = call.load_text(&source, b"=loaded", None)?;
    call.push(function)
}

/// Writes its first argument, a Lua function, as a precompiled chunk, reads it back, and pushes the
/// function read.
fn copy(call: &mut NativeCall<'_>) -> Result<(), Error> {
    let chunk = call
        .dump(argument(call, 0), Detail::Full)?
        .unwrap_or_default();
    let function = call.load_binary(&chunk, b"=copied", None)?;
    call.push(function)
}

/// Raises an error value.
fn fail(_: &mut NativeCall<'_>) -> Result<(), Error> {
    Err(Error::Value(Value::Integer(1)))
}

/// Pushes a new coroutine whose body is its first argument.
fn create(call: &mut NativeCall<'_>) -> Result<(), Error> {
    let body = argument(call, 0);
    let thread = call.heap().create_thread(body)?;
    call.push(thread)
}

/// Resumes its first argument, a coroutine, with its others.
fn resume(call: &mut NativeCall<'_>) -> Result<(), Error> {
    let arguments = call.arguments().to_vec();
    for &value in arguments.iter().skip(1) {
        call.heap().increment(value)?;
        call.push(value)?;
    }
    match arguments.first() {
        Some(&Value::Thread(thread)) => call.resume(thread),
        other => panic!("not a coroutine: {other:?}"),
    }
}

/// A state whose globals are the native functions here.
fn state() -> Vm {
    let mut vm = Vm::with_seed(1).expect("a state");
    let globals = vm.globals();
    let functions: [(&[u8], NativeFunction); 8] = [
        (b"whose", whose),
        (b"after", after),
        (b"through", through),
        (b"load", load),
        (b"copy", copy),
        (b"fail", fail),
        (b"create", create),
        (b"resume", resume),
    ];
    for (name, function) in functions {
        let heap = vm.heap_mut();
        let key = heap.create_string(name).expect("a name");
        let function = heap.create_native(function).expect("a function");
        if let Value::Table(table) = globals {
            heap.table_set(table, key, function).expect("a global");
        }
        heap.release(key).expect("a live name");
        heap.release(function).expect("a live function");
    }
    vm
}

/// Loads `source` in `vm` as a chunk that belongs to `owner`.
fn chunk(vm: &mut Vm, source: &str, owner: Option<Owner>) -> Value {
    let chunk = vm
        .load_text(source.as_bytes(), b"=test", None)
        .expect("the chunk compiles");
    vm.heap_mut()
        .set_owner(chunk, owner)
        .expect("a live function");
    chunk
}

/// Returns what `source`, a chunk of owner 1, gives in a new state when it is called with
/// `f`, a chunk of owner 2 with the source `other`, and `g`, one without an owner.
fn run(source: &str, other: &str) -> Vec<Value> {
    let mut vm = state();
    let of_two = chunk(&mut vm, other, Some(owner(2)));
    let of_none = chunk(&mut vm, other, None);
    let main = chunk(
        &mut vm,
        &format!("local f, g = ... {source}"),
        Some(owner(1)),
    );
    vm.call(main, &[of_two, of_none]).expect(source)
}

/// The number of owner 1 as `whose` gives it.
const ONE: Value = Value::Integer(1);
/// The number of owner 2 as `whose` gives it.
const TWO: Value = Value::Integer(2);

#[test]
fn a_chunk_without_an_owner_and_the_hosts_own_call_have_none() {
    let mut vm = state();
    let chunk = chunk(&mut vm, "return whose, whose()", None);
    let results = vm.call(chunk, &[]).expect("the chunk runs");
    assert_eq!(results[1], Value::Nil);
    assert_eq!(vm.call(results[0], &[]), Ok(vec![Value::Nil]));
}

#[test]
fn every_function_in_a_chunk_belongs_to_the_chunks_owner() {
    let nested = "local function a()
            local function b() local owner = whose() return owner end
            return b()
        end
        return whose(), a(), (function() return whose() end)()";
    assert_eq!(run(nested, ""), [ONE; 3]);
}

#[test]
fn a_functions_owner_is_its_own_wherever_it_is_called_from() {
    let other = "local owner = whose() return owner";
    assert_eq!(
        run("local a, b = f(), g() return whose(), a, b, whose()", other),
        [ONE, TWO, Value::Nil, ONE]
    );
}

#[test]
fn owner_changes_for_a_chunk_already_loaded() {
    let mut vm = state();
    let chunk = chunk(
        &mut vm,
        "return function() return whose() end",
        Some(owner(1)),
    );
    let inner = vm.call(chunk, &[]).expect("the chunk runs")[0];
    assert_eq!(vm.call(inner, &[]), Ok(vec![ONE]));
    vm.heap_mut()
        .set_owner(chunk, Some(owner(2)))
        .expect("a live function");
    // The closure made before shares the function.
    assert_eq!(vm.call(inner, &[]), Ok(vec![TWO]));
    vm.heap_mut()
        .set_owner(chunk, None)
        .expect("a live function");
    assert_eq!(vm.call(inner, &[]), Ok(vec![Value::Nil]));
}

#[test]
fn only_a_live_lua_function_takes_an_owner() {
    let mut vm = state();
    let heap = vm.heap_mut();
    let native = heap.create_native(whose).expect("a function");
    for value in [Value::Nil, ONE, native] {
        assert_eq!(heap.set_owner(value, Some(owner(1))), Ok(()));
    }
    assert_eq!(vm.call(native, &[]), Ok(vec![Value::Nil]));
    let chunk = chunk(&mut vm, "return", None);
    let Value::Function(handle) = chunk else {
        panic!("not a Lua function: {chunk:?}");
    };
    let heap = vm.heap_mut();
    heap.release(chunk).expect("a live function");
    assert_eq!(
        heap.set_owner(chunk, Some(owner(1))),
        Err(Error::StaleHandle(handle))
    );
}

#[test]
fn native_functions_between_the_caller_and_the_callee_have_no_owner() {
    assert_eq!(
        run("return through(whose), through(through, whose)", ""),
        [ONE; 2]
    );
    // The function that a native function calls has an owner of its own.
    assert_eq!(
        run("return through(f), through(through, f)", "return whose()"),
        [TWO; 2]
    );
}

#[test]
fn a_call_that_failed_leaves_the_callers_owner() {
    // `f` fails inside two calls of its own, whose frames wait for the native function's return.
    let failing = "local function deeper() fail() end deeper()";
    assert_eq!(run("return after(f), whose()", failing), [ONE; 2]);
    assert_eq!(run("return after(g), whose()", failing), [ONE; 2]);
    // A native function that no Lua function called has none, before and after.
    let mut vm = state();
    let failing = chunk(&mut vm, failing, Some(owner(2)));
    let after = vm.heap_mut().create_native(after).expect("a function");
    assert_eq!(vm.call(after, &[failing]), Ok(vec![Value::Nil]));
}

#[test]
fn a_coroutine_of_native_functions_has_the_owner_of_the_code_that_resumed_it() {
    // A resume gives `true` before the results.
    let ok = Value::Boolean(true);
    assert_eq!(run("return resume(create(whose))", ""), [ok, ONE]);
    assert_eq!(run("return resume(create(through), whose)", ""), [ok, ONE]);
    // The resume lies in a coroutine too, whose body is a Lua function or a native one.
    assert_eq!(
        run("return resume(create(f))", "return resume(create(whose))"),
        [ok, ok, TWO]
    );
    assert_eq!(
        run("return resume(create(resume), create(whose))", ""),
        [ok, ok, ONE]
    );
    // A body that has an owner of its own.
    assert_eq!(run("return resume(create(f))", "return whose()"), [ok, TWO]);
    assert_eq!(
        run("return resume(create(g))", "return whose()"),
        [ok, Value::Nil]
    );
    // The host resumes one from no code at all.
    let mut vm = state();
    let heap = vm.heap_mut();
    let whose = heap.create_native(whose).expect("a function");
    let thread = heap.create_thread(whose).expect("a thread");
    let resume = heap.create_native(resume).expect("a function");
    assert_eq!(vm.call(resume, &[thread]), Ok(vec![ok, Value::Nil]));
}

#[test]
fn a_chunk_that_code_loads_belongs_to_the_codes_owner() {
    assert_eq!(
        run(
            "return load('return whose()')(), through(load, 'return whose()')()",
            ""
        ),
        [ONE; 2]
    );
    // The loader's code decides, not the code that calls the chunk.
    assert_eq!(
        run(
            "return f()(), g()()",
            "return load('return function() return whose() end')()"
        ),
        [TWO, Value::Nil]
    );
}

#[test]
fn a_precompiled_chunk_belongs_to_the_owner_of_the_code_that_reads_it() {
    // `copy` writes a function of owner 2, or of none, and reads it for owner 1.
    let other = "return function() return whose() end";
    assert_eq!(run("return f()(), copy(f())()", other), [TWO, ONE]);
    assert_eq!(run("return g()(), copy(g())()", other), [Value::Nil, ONE]);
}
