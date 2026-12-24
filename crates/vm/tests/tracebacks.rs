//! Tests of the traceback of an error that leaves the script (ADR-0084: `RuntimeError` holds the
//! frames an error left), through the VM's public API: which errors have one, which frames native
//! functions leave in it, and how the VM names functions without the standard library. The tests in
//! `lunite` compare the frames with `debug.traceback`'s.

use lunite_vm::{
    Arenas, Detail, Error, Limits, NativeCall, NativeFunction, OnLimit, Resumed, Value, Vm,
};

/// Returns the argument at `index`, `nil` past the last.
fn argument(call: &NativeCall<'_>, index: usize) -> Value {
    call.arguments().get(index).copied().unwrap_or(Value::Nil)
}

/// Raises its first argument, as `error` does for a value that isn't a string.
fn raise(call: &mut NativeCall<'_>) -> Result<(), Error> {
    let value = argument(call, 0);
    call.heap().increment(value)?;
    Err(Error::Value(value))
}

/// Raises an error of the VM's own.
fn next_fails(_: &mut NativeCall<'_>) -> Result<(), Error> {
    Err(Error::InvalidKeyToNext)
}

/// Raises a refused allocation.
fn exhausts(_: &mut NativeCall<'_>) -> Result<(), Error> {
    Err(Error::OutOfMemory)
}

/// Raises an internal error.
fn breaks(_: &mut NativeCall<'_>) -> Result<(), Error> {
    Err(Error::InvalidCode)
}

/// Calls its first argument in a protected call, as `pcall` does.
fn pcall(call: &mut NativeCall<'_>) -> Result<(), Error> {
    let function = argument(call, 0);
    call.heap().increment(function)?;
    call.push(function)?;
    call.protected_call(None)
}

/// Calls its first argument, and passes on its error.
fn passes(call: &mut NativeCall<'_>) -> Result<(), Error> {
    let function = argument(call, 0);
    call.call(function, &[]).map(drop)
}

/// Calls its first argument, and raises an error of its own when the call fails.
fn replaces(call: &mut NativeCall<'_>) -> Result<(), Error> {
    passes(call).map_err(|_| Error::InvalidKeyToNext)
}

/// Calls its first argument, and stops with an internal error when the call fails.
fn stops(call: &mut NativeCall<'_>) -> Result<(), Error> {
    passes(call).map_err(|_| Error::InvalidCode)
}

/// Calls its first argument, drops its error, and passes on that of its second.
fn drops(call: &mut NativeCall<'_>) -> Result<(), Error> {
    let second = argument(call, 1);
    passes(call).or(Ok::<_, Error>(()))?;
    call.call(second, &[]).map(drop)
}

/// Calls its first argument, and drops its error.
fn ignores(call: &mut NativeCall<'_>) -> Result<(), Error> {
    passes(call).or(Ok(()))
}

/// Calls its first argument, takes its error's frames, and raises the error again: with those
/// frames when its second argument is `true`, and without them otherwise.
fn takes(call: &mut NativeCall<'_>) -> Result<(), Error> {
    let raised = passes(call);
    let frames = call.take_traceback();
    if argument(call, 1) == Value::Boolean(true) {
        call.set_traceback(frames);
    }
    raised
}

/// The native functions a test's globals hold.
const NATIVES: [(&str, NativeFunction); 11] = [
    ("raise", raise),
    ("next_fails", next_fails),
    ("exhausts", exhausts),
    ("breaks", breaks),
    ("pcall", pcall),
    ("passes", passes),
    ("replaces", replaces),
    ("stops", stops),
    ("drops", drops),
    ("ignores", ignores),
    ("takes", takes),
];

/// Returns a state whose globals hold [`NATIVES`].
fn state() -> Vm {
    let mut vm = Vm::with_seed(0).expect("a state");
    let Value::Table(globals) = vm.globals() else {
        unreachable!("the globals are a table");
    };
    for (name, function) in NATIVES {
        let heap = vm.heap_mut();
        let native = heap.create_native(function).expect("a native function");
        let key = heap.create_string(name.as_bytes()).expect("a string");
        heap.table_set(globals, key, native).expect("a store");
        heap.release(key).expect("a release");
        heap.release(native).expect("a release");
    }
    vm
}

/// Runs `source`, the chunk `@t.lit`, in `vm`, and returns its error, or `None` when it gave none.
fn run(vm: &mut Vm, source: &str) -> Option<Error> {
    let chunk = vm
        .load_text(source.as_bytes(), b"@t.lit", None)
        .expect("the source compiles");
    let error = vm.call(chunk, &[]).err();
    vm.heap_mut().release(chunk).expect("a release");
    error
}

/// Returns the lines of the traceback that waits in `vm`, which forgets it.
fn taken(vm: &mut Vm) -> Vec<String> {
    let frames = vm.take_traceback();
    frames.iter().map(ToString::to_string).collect()
}

/// Checks that `source` raises an error in a new state, and that its frames are `expected`.
#[track_caller]
fn leaves(source: &str, expected: &[&str]) {
    let mut vm = state();
    assert!(run(&mut vm, source).is_some(), "{source}");
    assert_eq!(taken(&mut vm), expected, "{source}");
    // The host took them.
    assert_eq!(taken(&mut vm), [""; 0], "{source}");
}

#[test]
fn an_error_of_an_instruction_or_a_native_function_leaves_every_call_in_progress() {
    leaves(
        "local function f(t)\n  return t.x + 1\nend\nlocal y = f({})\n",
        &["t.lit:2: in local 'f'", "t.lit:4: in main chunk"],
    );
    leaves(
        "local function f()\n  raise({})\nend\nf()\n",
        &[
            "[C]: in global 'raise'",
            "t.lit:2: in local 'f'",
            "t.lit:4: in main chunk",
        ],
    );
    leaves(
        "next_fails()",
        &["[C]: in global 'next_fails'", "t.lit:1: in main chunk"],
    );
}

#[test]
fn a_frame_holds_its_chunk_its_line_and_its_function() {
    let mut vm = state();
    run(&mut vm, "\nraise(1)");
    let frames = vm.take_traceback();
    let parts: Vec<_> = frames
        .iter()
        .map(|frame| (&frame.chunk[..], frame.line, &frame.function[..]))
        .collect();
    assert_eq!(
        parts,
        [
            (&b"[C]"[..], None, &b"global 'raise'"[..]),
            (&b"t.lit"[..], Some(2), &b"main chunk"[..]),
        ]
    );
}

#[test]
fn an_error_that_a_protected_call_catches_gathers_no_frames() {
    let mut vm = state();
    for source in [
        "pcall(raise)",
        "pcall(function() local t t.x = 1 end)",
        "pcall(function() passes(raise) end)",
        "pcall(function() replaces(raise) end)",
    ] {
        assert_eq!(run(&mut vm, source), None, "{source}");
        assert_eq!(taken(&mut vm), [""; 0], "{source}");
    }
}

#[test]
fn an_error_that_reaches_the_host_as_no_runtime_error_gathers_no_frames() {
    let mut vm = state();
    for (source, error) in [
        ("exhausts()", Error::OutOfMemory),
        ("breaks()", Error::InvalidCode),
        // The frames of the error that the function dropped go with it.
        ("stops(raise)", Error::InvalidCode),
    ] {
        assert_eq!(run(&mut vm, source), Some(error), "{source}");
        assert_eq!(taken(&mut vm), [""; 0], "{source}");
    }
    vm.heap_mut()
        .set_limits(Limits::default().instructions(100));
    assert_eq!(
        run(&mut vm, "while true do end"),
        Some(Error::InstructionLimit { limit: 100 })
    );
    assert_eq!(taken(&mut vm), [""; 0]);
}

#[test]
fn the_next_call_forgets_the_frames_the_host_left() {
    let mut vm = state();
    assert!(run(&mut vm, "raise(1)").is_some());
    assert_eq!(run(&mut vm, "local x = 1"), None);
    assert_eq!(taken(&mut vm), [""; 0]);
}

#[test]
fn an_error_a_native_function_passes_on_keeps_the_frames_of_its_call() {
    leaves(
        "local function f()\n  raise({})\nend\npasses(f)",
        &[
            "[C]: in global 'raise'",
            "t.lit:2: in function <t.lit:1>",
            "[C]: in global 'passes'",
            "t.lit:4: in main chunk",
        ],
    );
    // An error of an instruction, through two native functions.
    leaves(
        "local function f()\n  local t\n  t.x = 1\nend\npasses(function() passes(f) end)",
        &[
            "t.lit:3: in function <t.lit:1>",
            "[C]: in global 'passes'",
            "t.lit:5: in function <t.lit:5>",
            "[C]: in global 'passes'",
            "t.lit:5: in main chunk",
        ],
    );
    // An error raised again with the frames that were taken from it.
    leaves(
        "takes(function()\n  raise(1)\nend, true)",
        &[
            "[C]: in global 'raise'",
            "t.lit:2: in function <t.lit:1>",
            "[C]: in global 'takes'",
            "t.lit:1: in main chunk",
        ],
    );
}

#[test]
fn an_error_a_native_function_raises_in_place_of_another_leaves_its_own_call() {
    let own = |name: &str| {
        [
            format!("[C]: in global '{name}'"),
            "t.lit:4: in main chunk".to_owned(),
        ]
    };
    for name in ["replaces", "takes"] {
        let mut vm = state();
        let source = format!("local function f()\n  raise({{}})\nend\n{name}(f)");
        assert!(run(&mut vm, &source).is_some());
        assert_eq!(taken(&mut vm), own(name));
    }
    // NaN isn't equal to itself, so the function that passes it on can't be told from one that
    // raises it.
    leaves(
        "local function f()\n  raise(1e308 * 10 - 1e308 * 10)\nend\npasses(f)",
        &["[C]: in global 'passes'", "t.lit:4: in main chunk"],
    );
}

#[test]
fn an_error_a_native_function_drops_leaves_no_frames_to_a_later_one() {
    // The two errors are equal, so only the frames tell them apart.
    leaves(
        "drops(function()\n  next_fails()\nend, function()\n  next_fails()\nend)",
        &[
            "[C]: in global 'next_fails'",
            "t.lit:4: in function <t.lit:3>",
            "[C]: in global 'drops'",
            "t.lit:1: in main chunk",
        ],
    );
    leaves(
        "ignores(next_fails)\nnext_fails()",
        &["[C]: in global 'next_fails'", "t.lit:2: in main chunk"],
    );
    let mut vm = state();
    assert_eq!(run(&mut vm, "ignores(next_fails)"), None);
    assert_eq!(taken(&mut vm), [""; 0]);
}

#[test]
fn a_native_function_the_host_calls_is_a_frame_without_a_name() {
    let mut vm = state();
    let native = vm.heap_mut().create_native(next_fails).expect("a function");
    assert_eq!(vm.call(native, &[]), Err(Error::InvalidKeyToNext));
    assert_eq!(taken(&mut vm), ["[C]: in ?"]);
    // A value that can't be called leaves no frame, since no call started.
    assert_eq!(
        vm.call(Value::Nil, &[])
            .map_err(|error| error.kind().clone()),
        Err(Error::NotCallable("nil"))
    );
    assert_eq!(taken(&mut vm), [""; 0]);
}

#[test]
fn a_coroutine_the_host_resumes_leaves_its_own_frames() {
    let mut vm = state();
    let source = b"local function f()\n  raise(1)\nend\nf()";
    let function = vm.load_text(source, b"@t.lit", None).expect("a chunk");
    let coroutine = vm.heap_mut().create_thread(function).expect("a thread");
    vm.heap_mut().release(function).expect("a release");
    let Value::Thread(thread) = coroutine else {
        unreachable!("a thread's value is a thread");
    };
    let resumed = vm.resume_coroutine(thread, &[], OnLimit::Stop);
    assert_eq!(
        resumed.map(|resumed| match resumed {
            Resumed::Failed(error) => Some(error),
            _ => None,
        }),
        Ok(Some(Error::Value(Value::Integer(1))))
    );
    assert_eq!(
        taken(&mut vm),
        [
            "[C]: in global 'raise'",
            "t.lit:2: in local 'f'",
            "t.lit:4: in main chunk",
        ]
    );
    vm.heap_mut().release(coroutine).expect("a release");
}

#[test]
fn a_function_without_its_debug_information_has_no_line() {
    let mut vm = state();
    let source = b"local function f()\n  raise(1)\nend\nf()";
    let function = vm.load_text(source, b"@t.lit", None).expect("a chunk");
    let stripped = vm
        .dump(function, Detail::Stripped)
        .expect("a dump")
        .expect("a Lua function's");
    let loaded = vm
        .load_binary(&stripped, b"=?", None)
        .expect("the chunk loads");
    assert!(vm.call(loaded, &[]).is_err());
    let frames = vm.take_traceback();
    let lines: Vec<_> = frames.iter().map(|frame| frame.line).collect();
    assert_eq!(lines, [None; 3]);
}

#[test]
fn a_long_name_is_cut_so_that_a_script_cant_fill_the_hosts_memory() {
    for (length, shown) in [(200, "a".repeat(200)), (201, "a".repeat(200) + "...")] {
        let name = "a".repeat(length);
        leaves(
            &format!("local {name} = raise\n{name}(1)"),
            &[
                &format!("[C]: in local '{shown}'"),
                "t.lit:2: in main chunk",
            ],
        );
    }
}

#[test]
fn frames_that_wait_for_the_host_count_no_bytes() {
    let mut vm = state();
    run(&mut vm, "raise(1)");
    let waiting = vm.heap().bytes();
    assert_eq!(vm.take_traceback().len(), 2);
    assert_eq!(vm.heap().bytes(), waiting);
}
