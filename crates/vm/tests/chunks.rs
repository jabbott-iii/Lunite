//! Precompiled chunks in a state (ADR-0073): `Vm::dump` writes a Lua function as a chunk that
//! `Vm::load_binary` reads back as a function of the same code, a stripped chunk's errors read as
//! PUC-Rio Lua 5.5.1's do, each chunk the reader or the verifier refuses gives PUC-Rio's form of
//! message, and both stay within the state's limits. Native functions of the tests' own reach
//! them through `NativeCall`, as the standard library does.

use std::sync::Arc;

use lunite_bytecode::{Constant, Instruction, Prototype, read_chunk, write_chunk};
use lunite_vm::{Arenas, Detail, Error, Heap, Limits, NativeCall, NativeFunction, Value, Vm};

/// Returns the argument at `index`, `nil` past the last.
fn argument(call: &NativeCall<'_>, index: usize) -> Value {
    call.arguments().get(index).copied().unwrap_or(Value::Nil)
}

/// Returns the bytes of the string argument at `index`, or no bytes for any other value.
fn bytes(call: &mut NativeCall<'_>, index: usize) -> Result<Vec<u8>, Error> {
    match argument(call, index) {
        Value::String(handle) => call.heap().string_bytes(handle).map(<[u8]>::to_vec),
        _ => Ok(Vec::new()),
    }
}

/// Returns its first argument as a chunk, stripped when its second is true, or `nil` for a value
/// that isn't a Lua function.
fn dump(call: &mut NativeCall<'_>) -> Result<(), Error> {
    let detail = match argument(call, 1) {
        Value::Boolean(true) => Detail::Stripped,
        _ => Detail::Full,
    };
    match call.dump(argument(call, 0), detail)? {
        Some(chunk) => {
            let chunk = call.heap().create_string(&chunk)?;
            call.push(chunk)
        }
        None => call.push(Value::Nil),
    }
}

/// Reads its first argument, a chunk, named by its second, with its third as `_ENV` when it has
/// a third, and returns the function, or `nil` and the error's message.
fn undump(call: &mut NativeCall<'_>) -> Result<(), Error> {
    let (chunk, name) = (bytes(call, 0)?, bytes(call, 1)?);
    let env = call.arguments().get(2).copied();
    match call.load_binary(&chunk, &name, env) {
        Ok(function) => call.push(function),
        Err(Error::Syntax(message)) => {
            let message = call.heap().create_string(&message)?;
            call.push(Value::Nil)?;
            call.push(message)
        }
        Err(other) => Err(other),
    }
}

/// Returns whether the state's scripts may load and dump precompiled chunks.
fn binary(call: &mut NativeCall<'_>) -> Result<(), Error> {
    let on = call.binary_chunks();
    call.push(Value::Boolean(on))
}

/// The tests' native functions, by the global names they get.
const NATIVES: [(&str, NativeFunction); 3] =
    [("dump", dump), ("undump", undump), ("binary", binary)];

/// Returns a state with seed 0 whose globals hold the tests' native functions.
fn state() -> Vm {
    let mut vm = Vm::with_seed(0).expect("a state");
    let Value::Table(globals) = vm.globals() else {
        unreachable!("the globals are a table");
    };
    for (name, function) in NATIVES {
        let heap = vm.heap_mut();
        let native = heap.create_native(function).expect("a native");
        let key = heap.create_string(name.as_bytes()).expect("a string");
        heap.table_set(globals, key, native).expect("a store");
        heap.release(key).expect("a release");
        heap.release(native).expect("a release");
    }
    vm
}

/// Describes `value`: a string's text, a number, a boolean, or `nil` as Lua writes it, or the type
/// of any other value.
fn describe(heap: &Heap, value: Value) -> String {
    match value {
        Value::String(handle) => {
            String::from_utf8_lossy(heap.string_bytes(handle).expect("a string's bytes"))
                .into_owned()
        }
        Value::Nil => "nil".to_owned(),
        Value::Boolean(value) => value.to_string(),
        Value::Integer(_) | Value::Float(_) => value.to_number_text().expect("a number's text"),
        other => other.type_name().to_owned(),
    }
}

/// Runs `source` in `vm`, and returns its results described, or its error.
fn run_in(vm: &mut Vm, source: &str) -> Result<Vec<String>, Error> {
    let chunk = vm
        .load_text(source.as_bytes(), b"@test.lit", None)
        .expect("the source compiles");
    let results = vm.call(chunk, &[]);
    vm.heap_mut().release(chunk).expect("a release");
    results.map(|values| {
        let described = values
            .iter()
            .map(|&value| describe(vm.heap(), value))
            .collect();
        for value in values {
            vm.heap_mut().release(value).expect("a release");
        }
        described
    })
}

/// Checks that `source` returns the values `expected` describes, in a new state.
#[track_caller]
fn returns(source: &str, expected: &[&str]) {
    let expected: Vec<String> = expected.iter().map(|&value| value.to_owned()).collect();
    assert_eq!(run_in(&mut state(), source), Ok(expected), "{source}");
}

/// Returns `source`, compiled as a chunk named `chunk`, dumped with `detail`.
fn dumped(vm: &mut Vm, source: &str, chunk: &[u8], detail: Detail) -> Vec<u8> {
    let function = vm
        .load_text(source.as_bytes(), chunk, None)
        .expect("the source compiles");
    let dumped = vm.dump(function, detail);
    vm.heap_mut().release(function).expect("a release");
    dumped.expect("a dump").expect("a Lua function has a chunk")
}

/// Returns the message of the syntax error that loading `chunk`, named `name`, gives.
fn refusal(chunk: &[u8], name: &[u8]) -> String {
    match state().load_binary(chunk, name, None) {
        Err(Error::Syntax(message)) => String::from_utf8_lossy(&message).into_owned(),
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_dumped_function_loads_as_the_same_code() {
    returns(
        "local function counter(step)
            local n = 0
            return function() nonlocal n n = n + step return n, 'counted', 1.5, true, false end
         end
         local again = undump(dump(counter), '=again')
         local next = again(2)
         next()
         return next()",
        &["4", "counted", "1.5", "true", "false"],
    );
}

#[test]
fn a_loaded_chunk_gets_env_or_the_globals_and_nil_upvalues() {
    returns(
        "global x x = 'global' local up = 1
         local function f() return x, up end
         local chunk = dump(f)
         local g, h = undump(chunk, '=g'), undump(chunk, '=h', {x = 'env'})
         return g(), h()",
        &["global", "env", "nil"],
    );
}

#[test]
fn a_loaded_chunk_keeps_its_own_name_and_lines() {
    let mut vm = state();
    let chunk = dumped(
        &mut vm,
        "\n\nlocal t = nil return t.x",
        b"@main.lit",
        Detail::Full,
    );
    let function = vm
        .load_binary(&chunk, b"=other", None)
        .expect("the chunk loads");
    let error = vm.call(function, &[]).expect_err("indexes nil");
    assert_eq!(
        error.to_string(),
        "main.lit:3: attempt to index a nil value (local 't')"
    );
}

#[test]
fn a_stripped_function_has_no_name_lines_or_locals() {
    let mut vm = state();
    let chunk = dumped(
        &mut vm,
        "\n\nlocal t = nil return t.x",
        b"@main.lit",
        Detail::Stripped,
    );
    let function = vm
        .load_binary(&chunk, b"=other", None)
        .expect("the chunk loads");
    assert_eq!(vm.heap().function_source(function), b"=?");
    let error = vm.call(function, &[]).expect_err("indexes nil");
    assert_eq!(error.to_string(), "?:-1: attempt to index a nil value");
}

#[test]
fn only_a_lua_function_has_a_chunk() {
    returns(
        "return dump(dump), dump(1), dump(nil)",
        &["nil", "nil", "nil"],
    );
}

#[test]
fn a_dump_of_a_freed_function_is_the_internal_error() {
    let mut vm = state();
    let function = vm
        .load_text(b"return 1", b"=f", None)
        .expect("the source compiles");
    vm.heap_mut().release(function).expect("a release");
    let Value::Function(handle) = function else {
        unreachable!("a chunk is a Lua function");
    };
    assert_eq!(
        vm.dump(function, Detail::Full),
        Err(Error::StaleHandle(handle))
    );
}

#[test]
fn a_dump_keeps_every_kind_of_constant_but_the_hints() {
    let mut main = Prototype::default();
    main.code = [
        Instruction::LoadK {
            dst: 0,
            constant: 0,
        },
        Instruction::Return1 { src: 0 },
    ]
    .map(Instruction::encode)
    .to_vec();
    main.constants = vec![
        Constant::Nil,
        Constant::Boolean(true),
        Constant::Integer(-7),
        Constant::Float(0.5),
        Constant::String(Box::from(&b"text"[..])),
    ];
    main.max_registers = 1;
    main.hints = vec![lunite_bytecode::TypeHint {
        register: 0,
        start: 0,
        end: 2,
        ty: lunite_bytecode::HintType::Integer,
    }];
    let mut vm = state();
    let function = vm.load(main.clone()).expect("the prototype loads");
    let chunk = vm
        .dump(function, Detail::Full)
        .expect("a dump")
        .expect("a chunk");
    main.hints.clear();
    assert_eq!(read_chunk(&chunk, u64::MAX), Ok(main));
}

#[test]
fn each_refused_chunk_names_its_chunk_and_why() {
    let mut vm = state();
    let chunk = dumped(&mut vm, "return 1", b"=one", Detail::Full);
    let mut version = chunk.clone();
    version[7] = 9;
    let cases: [(&[u8], &[u8], &str); 7] = [
        (
            b"return 1",
            b"=input",
            "input: bad binary format (not a binary chunk)",
        ),
        (
            &chunk[..9],
            b"@main.lit",
            "main.lit: bad binary format (truncated chunk)",
        ),
        (
            &version,
            b"name",
            "name: bad binary format (version mismatch: the chunk's format is version 9, not 1)",
        ),
        (
            &chunk[..12],
            &chunk,
            "binary string: bad binary format (truncated chunk)",
        ),
        (&chunk[..12], b"=", ": bad binary format (truncated chunk)"),
        (&chunk[..12], b"@", ": bad binary format (truncated chunk)"),
        (
            &chunk[..12],
            b"\x1b",
            "binary string: bad binary format (truncated chunk)",
        ),
    ];
    for (bytes, name, message) in cases {
        assert_eq!(refusal(bytes, name), message, "{name:?}");
    }
    // A name of no bytes stays empty, and the byte after the chunk is malformed.
    let mut trailing = chunk.clone();
    trailing.push(0);
    assert_eq!(
        refusal(&trailing, b""),
        format!(
            ": bad binary format (malformed chunk at byte {}: bytes after the main function)",
            chunk.len()
        )
    );
}

#[test]
fn a_chunk_the_verifier_refuses_never_runs() {
    let mut main = Prototype::default();
    // A return through a register past the frame.
    main.code = vec![Instruction::Return1 { src: 3 }.encode()];
    main.max_registers = 1;
    let chunk = lunite_bytecode::write_chunk(&main, Detail::Full);
    assert_eq!(
        refusal(&chunk, b"=bad"),
        "bad: bad binary format (invalid code in the main function: instruction 0, RETURN1, \
         names a register past the frame)"
    );
}

#[test]
fn a_chunk_longer_than_the_source_length_is_refused() {
    let mut vm = state();
    let chunk = dumped(&mut vm, "return 1", b"=one", Detail::Full);
    let length = u32::try_from(chunk.len()).expect("a short chunk");
    vm.heap_mut()
        .set_limits(Limits::default().source_len(length));
    let function = vm.load_binary(&chunk, b"=one", None).expect("fits");
    vm.heap_mut().release(function).expect("a release");
    vm.heap_mut()
        .set_limits(Limits::default().source_len(length - 1));
    let message = format!(
        "source of {} bytes is longer than the limit of {} bytes (Limits::source_len)",
        chunk.len(),
        length - 1
    );
    assert_eq!(
        vm.load_binary(&chunk, b"=one", None),
        Err(Error::Syntax(message.into_bytes().into_boxed_slice()))
    );
}

#[test]
fn a_chunk_that_needs_more_memory_than_the_limit_leaves_is_refused() {
    let mut vm = state();
    let source = format!("return {{{}}}", "1.5, ".repeat(5000));
    let chunk = dumped(&mut vm, &source, b"=big", Detail::Full);
    let limit = vm.heap().bytes() + 1000;
    vm.heap_mut().set_limits(Limits::default().memory(limit));
    assert_eq!(
        vm.load_binary(&chunk, b"=big", None),
        Err(Error::MemoryLimit { limit })
    );
    // The same chunk loads once the limit leaves room for it.
    vm.heap_mut().set_limits(Limits::default());
    let function = vm.load_binary(&chunk, b"=big", None).expect("room");
    vm.heap_mut().release(function).expect("a release");
}

#[test]
fn a_load_that_the_memory_limit_stops_leaves_nothing_in_the_heap() {
    let mut vm = state();
    // Each function has a constant of its own, which only it holds, and the names of the locals
    // make the functions differ in size.
    let source = "\
        local function first(a, b)
            local function inner() return a, 'a constant of more than forty bytes, for inner' end
            local function second() return b, 'a constant of more than forty bytes, for second' end
            return inner, second, 'a constant of more than forty bytes, for first'
        end
        local function last() return 'a constant of more than forty bytes, for last' end
        return first, last, 'a constant of more than forty bytes, for the chunk'";
    for name in [&b"=nested"[..], &[b'n'; 1_000]] {
        let chunk = dumped(&mut vm, source, name, Detail::Full);
        let prototype = read_chunk(&chunk, u64::MAX).expect("a chunk of the dump");
        vm.collect().expect("a collection");
        let before = vm.heap().bytes();
        let mut stopped = 0;
        loop {
            let limit = before + 8 * stopped;
            vm.heap_mut().set_limits(Limits::default().memory(limit));
            let loaded = vm.load(prototype.clone());
            vm.heap_mut().set_limits(Limits::default());
            match loaded {
                Ok(function) => {
                    vm.heap_mut().release(function).expect("a release");
                    break;
                }
                Err(error) => assert_eq!(error, Error::MemoryLimit { limit }),
            }
            assert_eq!(vm.heap().bytes(), before, "under {limit} bytes");
            stopped += 1;
        }
        vm.collect().expect("a collection");
        assert_eq!(vm.heap().bytes(), before);
        // Five functions and as many constants, each of more than 48 bytes, were refused one by
        // one.
        assert!(stopped > 2 * 5 * 48 / 8, "{stopped}");
    }
}

#[test]
fn a_dump_that_needs_more_memory_than_the_limit_leaves_is_refused() {
    // The instructions of the first function take the memory, and a constant of the second.
    for value in [
        format!("{{{}}}", "1.5, ".repeat(5000)),
        format!("'{}'", "x".repeat(5000)),
    ] {
        let mut vm = state();
        let function = vm
            .load_text(format!("return {value}").as_bytes(), b"=big", None)
            .expect("the source compiles");
        let limit = vm.heap().bytes() + 5000;
        vm.heap_mut().set_limits(Limits::default().memory(limit));
        assert_eq!(
            vm.dump(function, Detail::Full),
            Err(Error::MemoryLimit { limit })
        );
        vm.heap_mut().set_limits(Limits::default());
        assert!(matches!(vm.dump(function, Detail::Full), Ok(Some(_))));
        vm.heap_mut().release(function).expect("a release");
    }
}

#[test]
fn scripts_have_no_binary_chunks_until_the_host_grants_them() {
    let mut vm = state();
    assert!(!vm.binary_chunks());
    assert_eq!(
        run_in(&mut vm, "return binary()"),
        Ok(vec!["false".to_owned()])
    );
    vm.set_binary_chunks(true);
    assert!(vm.binary_chunks());
    assert_eq!(
        run_in(&mut vm, "return binary()"),
        Ok(vec!["true".to_owned()])
    );
    vm.set_binary_chunks(false);
    assert!(!vm.binary_chunks());
}

#[test]
fn a_chunk_shares_one_copy_of_its_name() {
    let mut vm = state();
    let chunk = dumped(
        &mut vm,
        "local function a() end local function b() end",
        &[b'n'; 500],
        Detail::Full,
    );
    // The name is written once, not once for each of the three prototypes.
    assert_eq!(
        chunk
            .windows(500)
            .filter(|window| window.iter().all(|&byte| byte == b'n'))
            .count(),
        1
    );
}

/// A chunk of four functions: the main one, one that it returns with another one in it, and one
/// more that it returns.
const FOUR_FUNCTIONS: &str = "return function() return function() end end, function() end";

/// Returns the bytes that a new state counts for the function that `load` makes in it, and checks
/// that they all go once the function does.
#[track_caller]
fn counted(load: impl FnOnce(&mut Vm) -> Result<Value, Error>) -> u64 {
    let mut vm = state();
    let before = vm.heap().bytes();
    let function = load(&mut vm).expect("the chunk loads");
    let counted = vm.heap().bytes() - before;
    vm.heap_mut().release(function).expect("a release");
    assert_eq!(vm.heap().bytes(), before, "once the function is freed");
    counted
}

#[test]
fn a_chunk_s_name_counts_once_however_many_functions_share_it() {
    for source in ["return 1", "return function() end", FOUR_FUNCTIONS] {
        let counted = |name: &[u8]| counted(|vm| vm.load_text(source.as_bytes(), name, None));
        assert_eq!(
            counted(&[b'n'; 1_001]) - counted(b"n"),
            1_000,
            "what 1,000 more bytes of a name count for {source}"
        );
    }
}

#[test]
fn a_chunk_s_name_counts_until_the_last_function_that_has_it_is_freed() {
    // Returns what the state counts after it frees each function, in an order in which each one but
    // the last lets go of the name before another that has it.
    let counted = |name: &[u8]| {
        let mut vm = state();
        let main = vm
            .load_text(FOUR_FUNCTIONS.as_bytes(), name, None)
            .expect("the source compiles");
        let outer = vm.call(main, &[]).expect("the main function runs");
        let inner = vm.call(outer[0], &[]).expect("the first function runs");
        [main, outer[1], outer[0], inner[0]].map(|function| {
            vm.heap_mut().release(function).expect("a release");
            vm.heap().bytes()
        })
    };
    let (long, short) = (counted(&[b'n'; 1_001]), counted(b"n"));
    assert_eq!(
        [0, 1, 2, 3].map(|freed| long[freed] - short[freed]),
        [1_000, 1_000, 1_000, 0]
    );
}

/// Returns the main prototype of [`FOUR_FUNCTIONS`], with names of their own for the functions that
/// it returns: one of `first` bytes, which the function in the first one shares, and one of
/// `second` bytes.
fn with_names_of_their_own(first: usize, second: usize) -> Prototype {
    let chunk = dumped(&mut state(), FOUR_FUNCTIONS, b"=main", Detail::Full);
    let mut main = read_chunk(&chunk, u64::MAX).expect("a chunk of the dump");
    let shared: Arc<[u8]> = Arc::from(vec![b'a'; first]);
    main.children[0].children[0].debug.source = Arc::clone(&shared);
    main.children[0].debug.source = shared;
    main.children[1].debug.source = Arc::from(vec![b'b'; second]);
    main
}

#[test]
fn a_chunk_whose_functions_have_names_of_their_own_counts_each_name_once() {
    let (long, short) = (
        with_names_of_their_own(1_001, 301),
        with_names_of_their_own(1, 1),
    );
    // A host may load the prototypes themselves, or the binary chunk that holds them.
    let host = |prototype: &Prototype| counted(|vm| vm.load(prototype.clone()));
    let binary = |prototype: &Prototype| {
        let chunk = write_chunk(prototype, Detail::Full);
        counted(|vm| vm.load_binary(&chunk, b"=binary", None))
    };
    assert_eq!(host(&long) - host(&short), 1_300);
    assert_eq!(binary(&long) - binary(&short), 1_300);
}

/// Returns the least room under the memory limit with which a new state dumps the function that
/// `load` makes in it. A dump makes room for three times what it copies and writes.
#[track_caller]
fn dump_room(load: impl FnOnce(&mut Vm) -> Result<Value, Error>) -> u64 {
    let mut vm = state();
    let function = load(&mut vm).expect("the chunk loads");
    let held = vm.heap().bytes();
    let (mut least, mut enough) = (0, 1 << 20);
    while enough - least > 1 {
        let middle = u64::midpoint(least, enough);
        let limit = held + middle;
        vm.heap_mut().set_limits(Limits::default().memory(limit));
        match vm.dump(function, Detail::Full) {
            Ok(_) => enough = middle,
            Err(error) => {
                assert_eq!(error, Error::MemoryLimit { limit });
                least = middle;
            }
        }
    }
    enough
}

#[test]
fn a_dump_makes_room_for_a_shared_name_once() {
    let room = |name: &[u8]| dump_room(|vm| vm.load_text(FOUR_FUNCTIONS.as_bytes(), name, None));
    assert_eq!(room(&[b'n'; 3_000]) - room(&[b'n'; 2_000]), 3 * 1_000);
}

#[test]
fn a_dump_makes_room_for_each_name_that_a_function_has_of_its_own() {
    let room = |first, second| dump_room(|vm| vm.load(with_names_of_their_own(first, second)));
    assert_eq!(room(3_000, 2_300) - room(2_000, 2_000), 3 * 1_300);
}
