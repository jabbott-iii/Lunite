//! Tests of the loop collector (M2.12) through the heap's and the state's public APIs: loops of
//! each kind freed by one collection, what the host and the registers reach kept, ephemerons, weak
//! tables swept, finalizers queued by a collection in the reverse of the order their tables were
//! marked, §2.5.4 of the Lua 5.5 manual for objects being finalized, the schedule by allocation
//! count and its options, the work units of collections and finalizers (ADR-0107), and the
//! collection log.

use std::cell::RefCell;
use std::rc::Rc;
use std::thread;

use lunite_compiler::compile;
use lunite_syntax::{CompactTree, Limits, Origin, SourceId, lex, parse};
use lunite_testkit::{Config, Source};
use lunite_vm::{
    Arenas, Collectable, CollectorMode, CollectorParam, Error, Handle, Heap, NativeCall,
    NativeFunction, OnLimit, Value, Vm,
};

thread_local! {
    /// What the running script said, one entry for each call of `say`.
    static SAID: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
    /// The host's references to the tables only the registers of `check`'s call are to hold.
    static PASSED: RefCell<Vec<Value>> = const { RefCell::new(Vec::new()) };
}

/// Returns the text of `value` for `say`: `nil`, a boolean, a number, a string, or the type of
/// any other value.
fn text(heap: &Heap, value: Value) -> String {
    match value {
        Value::Nil => "nil".to_owned(),
        Value::Boolean(value) => value.to_string(),
        Value::String(handle) => {
            String::from_utf8_lossy(heap.string_bytes(handle).expect("a live string")).into_owned()
        }
        Value::Integer(_) | Value::Float(_) => value.to_number_text().expect("a number"),
        other => other.type_name().to_owned(),
    }
}

/// Records its arguments, separated by spaces, as one thing said.
fn say(call: &mut NativeCall<'_>) -> Result<(), Error> {
    let arguments = call.arguments().to_vec();
    let line = arguments
        .iter()
        .map(|&argument| text(call.heap(), argument))
        .collect::<Vec<_>>()
        .join(" ");
    SAID.with_borrow_mut(|said| said.push(line));
    Ok(())
}

/// Returns the argument at `index`, `nil` past the last.
fn argument(call: &NativeCall<'_>, index: usize) -> Value {
    call.arguments().get(index).copied().unwrap_or(Value::Nil)
}

/// Gives the table that is its first argument the metatable that is its second, and returns the
/// table.
fn setmetatable(call: &mut NativeCall<'_>) -> Result<(), Error> {
    let table = argument(call, 0);
    let metatable = match argument(call, 1) {
        Value::Table(metatable) => Some(metatable),
        _ => None,
    };
    call.heap().set_metatable(table, metatable)?;
    call.heap().increment(table)?;
    call.push(table)
}

/// Runs a loop collection and returns whether it ran, as `collectgarbage("step")` does.
fn collect(call: &mut NativeCall<'_>) -> Result<(), Error> {
    let ran = call.heap().collect()?;
    call.push(Value::Boolean(ran))
}

/// Runs a loop collection, and returns the bytes the heap counts after it.
fn measure(call: &mut NativeCall<'_>) -> Result<(), Error> {
    call.heap().collect()?;
    let bytes = i64::try_from(call.heap().bytes()).expect("a small heap");
    call.push(Value::Integer(bytes))
}

/// Returns the entries of the table that is its argument, without metamethods.
fn entries(call: &mut NativeCall<'_>) -> Result<(), Error> {
    let Value::Table(table) = argument(call, 0) else {
        return Err(Error::NotIndexable("a non-table"));
    };
    let entries = call.heap().table_entries(table)?;
    call.push(Value::Integer(
        i64::try_from(entries).expect("a small table"),
    ))
}

/// Returns whether its two arguments are the same value, without metamethods.
fn same(call: &mut NativeCall<'_>) -> Result<(), Error> {
    let (a, b) = (argument(call, 0), argument(call, 1));
    let equal = call.heap().raw_equal(a, b)?;
    call.push(Value::Boolean(equal))
}

/// Does nothing: a native function for a script to hold.
fn nothing(_: &mut NativeCall<'_>) -> Result<(), Error> {
    Ok(())
}

/// The native functions the scripts call by name.
const NATIVES: [(&str, NativeFunction); 7] = [
    ("say", say),
    ("setmetatable", setmetatable),
    ("collect", collect),
    ("measure", measure),
    ("entries", entries),
    ("same", same),
    ("nothing", nothing),
];

/// Returns a state with seed 0, its log on, whose globals hold [`NATIVES`].
fn state() -> Vm {
    let mut vm = Vm::with_seed(0).expect("a state");
    vm.heap_mut().record_collections();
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
    vm.set_warning_sink(|warning| {
        SAID.with_borrow_mut(|said| {
            said.push(format!("warning: {}", String::from_utf8_lossy(warning)))
        });
    });
    SAID.with_borrow_mut(Vec::clear);
    vm
}

/// Compiles `source` and runs it in `vm`, and returns its results.
fn run(vm: &mut Vm, source: &str) -> Vec<Value> {
    let bytes = source.as_bytes();
    let lexed =
        lex(bytes, SourceId::new(0), Origin::String, &Limits::default()).expect("the source lexes");
    let tree = CompactTree::build(
        bytes,
        &lexed,
        &parse(bytes, &lexed).expect("the source reads within the budget"),
    )
    .expect("the source parses");
    let chunk = vm
        .load(compile(bytes, &lexed, &tree).expect("the source compiles"))
        .expect("the chunk loads");
    let results = vm.call(chunk, &[]).expect("the chunk runs");
    vm.heap_mut().release(chunk).expect("a release");
    results
}

/// Returns what the scripts run so far said, and forgets it.
fn said() -> Vec<String> {
    SAID.with_borrow_mut(std::mem::take)
}

/// Returns a new empty table in `heap`, and its handle.
fn table(heap: &mut Heap) -> Handle {
    match heap.create_table(0, 0).expect("a table") {
        Value::Table(handle) => handle,
        other => panic!("{other:?} isn't a table"),
    }
}

/// Sets `table[key] = value`, where `key` is a string, without metamethods.
fn set_field(heap: &mut Heap, table: Handle, key: &[u8], value: Value) {
    let key = heap.create_string(key).expect("a string");
    heap.table_set(table, key, value).expect("a store");
    heap.release(key).expect("a release");
}

/// Returns a new table whose metatable has `__mode` set to `mode`.
fn weak_table(heap: &mut Heap, mode: &[u8]) -> Handle {
    let weak = table(heap);
    let metatable = table(heap);
    let mode = heap.create_string(mode).expect("a string");
    set_field(heap, metatable, b"__mode", mode);
    heap.release(mode).expect("a release");
    heap.set_metatable(Value::Table(weak), Some(metatable))
        .expect("a metatable");
    heap.release(Value::Table(metatable)).expect("a release");
    weak
}

/// Returns whether `table` names a live table.
fn alive(heap: &Heap, table: Handle) -> bool {
    heap.table_entries(table).is_ok()
}

#[test]
fn a_hundred_thousand_tables_that_refer_to_themselves_are_freed_by_one_collection() {
    let mut vm = state();
    vm.heap_mut().set_automatic(false);
    let results = run(
        &mut vm,
        "local function make()
           for i = 0, 100000 do
             local t = {}
             t.self = t
           end
         end
         make()
         local before = measure()
         make()
         return before, measure()",
    );
    let [Value::Integer(before), Value::Integer(after)] = results[..] else {
        panic!("{results:?} aren't two counts");
    };
    assert_eq!(after, before);
    let log = vm.heap().collections();
    let last = log.last().expect("a collection");
    assert_eq!(log.len(), 2);
    assert_eq!(last.freed.len(), 100_000);
    assert!(
        last.freed
            .iter()
            .all(|object| matches!(object, Collectable::Table(_)))
    );
    assert_eq!(u64::try_from(after).expect("a count"), last.after);
}

/// A generated graph of tables, and which of them the host, a register, and the registry hold.
#[derive(Clone, Debug)]
struct Graph {
    /// Each table's weak mode: 0 strong, 1 weak keys, 2 weak values, 3 both.
    modes: Vec<u8>,
    /// The entries: the table, its key, and its value. A key or a value below the number of
    /// tables names a table; one above names the string or the integer it is less that number.
    entries: Vec<(usize, usize, usize)>,
    /// What holds each table: 0 nothing, 1 the host, 2 a register, 3 the registry.
    holders: Vec<u8>,
}

/// Generates a graph of 1 to 24 tables.
fn graph(source: &mut Source) -> Graph {
    let tables = usize::try_from(source.below(24)).expect("a small count") + 1;
    let pick = |source: &mut Source, bound: usize| {
        usize::try_from(source.below(u64::try_from(bound).expect("a bound"))).expect("a choice")
    };
    let modes = (0..tables)
        .map(|_| u8::try_from(source.below(4)).expect("a mode"))
        .collect();
    let edges = pick(source, tables * 3 + 1);
    let entries = (0..edges)
        .map(|_| {
            (
                pick(source, tables),
                pick(source, tables + 3),
                pick(source, tables + 3),
            )
        })
        .collect();
    let holders = (0..tables)
        .map(|_| u8::try_from(source.below(4)).expect("a holder"))
        .collect();
    Graph {
        modes,
        entries,
        holders,
    }
}

/// Returns the tables reachable from `roots` through `entries`, each a table, a key, and a value
/// given as positions in the graph, where a weak part keeps nothing alive, and an ephemeron table's
/// value of a table key is reachable only once its key is.
fn reachable(
    modes: &[u8],
    entries: &[(usize, Option<usize>, Option<usize>)],
    roots: &[usize],
) -> Vec<bool> {
    let mut reached = vec![false; modes.len()];
    for &root in roots {
        reached[root] = true;
    }
    loop {
        let mut changed = false;
        for &(owner, key, value) in entries {
            if !reached[owner] {
                continue;
            }
            let mode = modes[owner];
            let strong_keys = mode == 0 || mode == 2;
            let strong_values = mode == 0 || mode == 1;
            let key_alive = key.is_none_or(|key| reached[key]);
            let targets = [
                key.filter(|_| strong_keys),
                value.filter(|_| strong_values && (mode == 0 || key_alive)),
            ];
            for target in targets.into_iter().flatten() {
                if !reached[target] {
                    reached[target] = true;
                    changed = true;
                }
            }
        }
        if !changed {
            return reached;
        }
    }
}

/// What `check` needs to know of the graph, and what it found.
#[derive(Default)]
struct Watch {
    handles: Vec<Handle>,
    modes: Vec<u8>,
    roots: Vec<usize>,
    /// Which tables were live after the first collection.
    first: Vec<bool>,
    /// Which tables were live once more collections changed nothing.
    last: Vec<bool>,
    /// Which tables the roots reach in the heap as it was then.
    reached: Vec<bool>,
}

thread_local! {
    static WATCH: RefCell<Watch> = RefCell::new(Watch::default());
}

/// Returns which of `handles` are live tables.
fn liveness(heap: &Heap, handles: &[Handle]) -> Vec<bool> {
    handles.iter().map(|&table| alive(heap, table)).collect()
}

/// Returns the tables that the roots reach in `heap`, walking the entries each live table holds
/// with `next`, which fails on a reference to a freed object.
fn walk(heap: &mut Heap, watch: &Watch) -> Result<Vec<bool>, Error> {
    let position = |value: Value| match value {
        Value::Table(handle) => watch.handles.iter().position(|&table| table == handle),
        _ => None,
    };
    let mut entries = Vec::new();
    for (owner, &table) in watch.handles.iter().enumerate() {
        if !alive(heap, table) {
            continue;
        }
        let mut key = Value::Nil;
        while let Some((next, value)) = heap.table_next(table, key)? {
            entries.push((owner, position(next), position(value)));
            heap.release(value)?;
            heap.release(key)?;
            key = next;
        }
        heap.release(key)?;
    }
    Ok(reachable(&watch.modes, &entries, &watch.roots))
}

/// Collects with the arguments in the registers of this call, which hold the only references the
/// tables passed to it have: the host's own go first. Then records which watched tables are live
/// after one collection and once more collections change nothing, and which the roots reach then.
fn check(call: &mut NativeCall<'_>) -> Result<(), Error> {
    for passed in PASSED.with_borrow_mut(std::mem::take) {
        call.heap().release(passed)?;
    }
    let mut watch = WATCH.with_borrow_mut(std::mem::take);
    let heap = call.heap();
    heap.collect()?;
    watch.first = liveness(heap, &watch.handles);
    watch.last = watch.first.clone();
    for _ in 0..=watch.handles.len() {
        heap.collect()?;
        let now = liveness(heap, &watch.handles);
        if now == watch.last {
            break;
        }
        watch.last = now;
    }
    watch.reached = walk(heap, &watch)?;
    WATCH.with_borrow_mut(|stored| *stored = watch);
    Ok(())
}

/// Builds `graph` in a state, collects with its roots held, and checks that one collection frees
/// every table the roots never reached, and that once more collections change nothing, the live
/// tables are exactly those the roots reach in the heap as it is then, which holds no reference to
/// a freed table. The second can't be the reach before the first collection: a table of weak values
/// lets go of a strong key at the collection after its value went, and counting frees that value,
/// and so the key, earlier than PUC-Rio Lua 5.5.1's collector does.
fn collects_exactly_the_unreachable(graph: &Graph) -> bool {
    let mut vm = Vm::with_seed(0).expect("a state");
    let heap = vm.heap_mut();
    heap.set_automatic(false);
    let tables = graph.modes.len();
    let handles: Vec<Handle> = (0..tables).map(|_| table(heap)).collect();
    for (&handle, &mode) in handles.iter().zip(&graph.modes) {
        if mode > 0 {
            let metatable = table(heap);
            let name = [b"k".as_slice(), b"v", b"kv"][usize::from(mode - 1)];
            let mode = heap.create_string(name).expect("a string");
            set_field(heap, metatable, b"__mode", mode);
            heap.release(mode).expect("a release");
            heap.set_metatable(Value::Table(handle), Some(metatable))
                .expect("a metatable");
            heap.release(Value::Table(metatable)).expect("a release");
        }
    }
    let value = |heap: &mut Heap, index: usize| -> Value {
        if index < tables {
            Value::Table(handles[index])
        } else if index == tables {
            Value::Integer(7)
        } else {
            heap.create_string(format!("s{index}").as_bytes())
                .expect("a string")
        }
    };
    for &(owner, key, entry) in &graph.entries {
        let (key, entry) = (value(heap, key), value(heap, entry));
        heap.table_set(handles[owner], key, entry).expect("a store");
        // Only the strings were made with a reference of their own.
        for part in [key, entry] {
            if let Value::String(_) = part {
                heap.release(part).expect("a release");
            }
        }
    }
    let registry = table(heap);
    let mut registers = Vec::new();
    let mut held = Vec::new();
    for (index, (&handle, &holder)) in handles.iter().zip(&graph.holders).enumerate() {
        match holder {
            1 => held.push(Value::Table(handle)),
            2 => registers.push(Value::Table(handle)),
            3 => {
                let slot = Value::Integer(i64::try_from(index).expect("a small index"));
                heap.table_set(registry, slot, Value::Table(handle))
                    .expect("a store");
            }
            _ => {}
        }
        if holder == 0 || holder == 3 {
            heap.release(Value::Table(handle)).expect("a release");
        }
    }
    let roots: Vec<usize> = (0..tables)
        .filter(|&index| graph.holders[index] != 0)
        .collect();
    // A later store to the same table and key replaces the value an earlier one stored.
    let mut stored: Vec<(usize, usize, usize)> = Vec::new();
    for &entry in &graph.entries {
        stored.retain(|&(owner, key, _)| (owner, key) != (entry.0, entry.1));
        stored.push(entry);
    }
    let entries: Vec<_> = stored
        .into_iter()
        .map(|(owner, key, value)| {
            let table = |index: usize| (index < tables).then_some(index);
            (owner, table(key), table(value))
        })
        .collect();
    let before = reachable(&graph.modes, &entries, &roots);
    WATCH.with_borrow_mut(|watch| {
        *watch = Watch {
            handles: handles.clone(),
            modes: graph.modes.clone(),
            roots: roots.clone(),
            ..Watch::default()
        };
    });
    PASSED.with_borrow_mut(|passed| passed.clone_from(&registers));
    let check = vm
        .heap_mut()
        .create_native(check)
        .expect("a native function");
    let results = vm.call(check, &registers).expect("the check runs");
    assert_eq!(results, []);
    let watch = WATCH.with_borrow_mut(std::mem::take);
    let heap = vm.heap_mut();
    for value in held.into_iter().chain([check, Value::Table(registry)]) {
        heap.release(value).expect("a release");
    }
    let unreachable_freed = (0..tables).all(|index| before[index] || !watch.first[index]);
    unreachable_freed && watch.last == watch.reached && roots.iter().all(|&root| watch.last[root])
}

#[test]
fn a_collection_frees_exactly_what_the_host_the_registers_and_the_registry_no_longer_reach() {
    Config::default().assert(graph, collects_exactly_the_unreachable);
}

/// The length of the loop that the stack test builds.
const LOOP_LENGTH: usize = 1_000_000;

/// The stack of the thread that runs the stack test: far too small for a recursion `LOOP_LENGTH`
/// deep.
const SMALL_STACK: usize = 256 * 1024;

#[test]
fn collecting_a_loop_of_a_million_tables_does_not_overflow_the_stack() {
    let (freed, bytes) = thread::Builder::new()
        .stack_size(SMALL_STACK)
        .spawn(|| {
            let mut heap = Heap::with_seed(4);
            let first = table(&mut heap);
            let mut last = first;
            for _ in 1..LOOP_LENGTH {
                let next = table(&mut heap);
                heap.table_set(last, Value::Integer(0), Value::Table(next))
                    .expect("a store");
                heap.release(Value::Table(next)).expect("a release");
                last = next;
            }
            heap.table_set(last, Value::Integer(0), Value::Table(first))
                .expect("a store");
            heap.release(Value::Table(first)).expect("a release");
            heap.record_collections();
            heap.collect().expect("a collection");
            (heap.collections()[0].freed.len(), heap.bytes())
        })
        .expect("the thread starts")
        .join()
        .expect("the test thread doesn't panic");
    assert_eq!((freed, bytes), (LOOP_LENGTH, 0));
}

/// Returns the kinds of the objects the last collection in `vm`'s log freed, in order.
fn freed_kinds(vm: &Vm) -> Vec<&'static str> {
    let log = vm.heap().collections();
    log.last()
        .expect("a collection")
        .freed
        .iter()
        .map(|object| match object {
            Collectable::Table(_) => "table",
            Collectable::Function(_) => "function",
            Collectable::Native(_) => "native",
            Collectable::Cell(_) => "cell",
            _ => "other",
        })
        .collect()
}

#[test]
fn a_loop_through_a_closure_frees_its_cells_but_not_one_a_live_closure_shares() {
    let mut vm = state();
    vm.heap_mut().set_automatic(false);
    run(
        &mut vm,
        "global keep = nil
         local function make()
           local shared = {}
           local t = {}
           t.f = function() return t, shared end
           keep = function() return shared end
         end
         make()
         collect()
         say(keep() != nil)",
    );
    // The table, its function, and the function's cell of `t` go; the cell of `shared` stays,
    // because `keep` holds it too.
    assert_eq!(freed_kinds(&vm), ["table", "function", "cell"]);
    assert_eq!(said(), ["true"]);
}

#[test]
fn a_loop_frees_the_open_cell_of_a_local_whose_frame_still_runs() {
    let mut vm = state();
    vm.heap_mut().set_automatic(false);
    let results = run(
        &mut vm,
        "local function g()
           local a = 41
           do
             local t = {}
             t.f = function() return a, t end
           end
           local z = nil
           collect()
           a = a + 1
           return a
         end
         return g()",
    );
    assert_eq!(results, [Value::Integer(42)]);
    // `a`'s cell was open when the collection freed it: only the loop's function held it.
    assert_eq!(freed_kinds(&vm), ["table", "function", "cell", "cell"]);
}

/// Calls the chunk `source` in `vm` with `values`, and returns its one result.
fn result(vm: &mut Vm, source: &str, values: &[Value]) -> Value {
    let chunk = vm
        .load_text(source.as_bytes(), b"=result", None)
        .expect("the source compiles");
    let results = vm.call(chunk, values).expect("the chunk runs");
    vm.heap_mut().release(chunk).expect("a release");
    results[0]
}

/// Makes an object in a state that holds two values, with references of its own.
type Holder = fn(&mut Vm, [Value; 2]) -> Value;

/// The kinds of object that a collection frees, each with a [`Holder`]. That of a function holds the
/// values in its cells.
const HOLDERS: [(&str, Holder); 8] = [
    ("table", |vm, values| {
        result(vm, "local a, b = ... return {a, b}", &values)
    }),
    ("list", |vm, values| {
        result(vm, "local a, b = ... return [a, b]", &values)
    }),
    ("tuple", |vm, values| {
        result(vm, "local a, b = ... return (a, b)", &values)
    }),
    ("set", |vm, values| {
        let set = vm.heap_mut().create_set(2).expect("a set");
        for member in values {
            let Value::Set(handle) = set else {
                panic!("{set:?} isn't a set");
            };
            vm.heap_mut().set_add(handle, member).expect("a member");
        }
        set
    }),
    ("function", |vm, values| {
        let source = "local a, b = ... return function() return a, b end";
        result(vm, source, &values)
    }),
    ("native", |vm, values| {
        let native = vm.heap_mut().create_native_with_upvalues(nothing, &values);
        native.expect("a native function")
    }),
    ("userdata", |vm, values| {
        let userdata = vm.heap_mut().create_userdata(Rc::new(()), 2);
        let userdata = userdata.expect("a userdata");
        for (n, value) in [0, 1].into_iter().zip(values) {
            let Value::Userdata(handle) = userdata else {
                panic!("{userdata:?} isn't a userdata");
            };
            assert_eq!(vm.heap_mut().set_user_value(handle, n, value), Ok(true));
        }
        userdata
    }),
    ("thread", |vm, [a, b]| {
        let source = "local wait, a, b = ... wait() return a, b";
        let chunk = vm.load_text(source.as_bytes(), b"=thread", None);
        let chunk = chunk.expect("the source compiles");
        let heap = vm.heap_mut();
        let thread = heap.create_thread(chunk).expect("a thread");
        heap.release(chunk).expect("a release");
        let wait = heap.create_native(|call| call.yield_values());
        let wait = wait.expect("a native function");
        let Value::Thread(handle) = thread else {
            panic!("{thread:?} isn't a thread");
        };
        vm.resume_coroutine(handle, &[wait, a, b], OnLimit::Stop)
            .expect("the thread waits");
        vm.heap_mut().release(wait).expect("a release");
        thread
    }),
];

#[test]
fn a_collection_lets_go_of_what_each_kind_of_object_that_it_frees_held() {
    for (kind, holder) in HOLDERS {
        let mut vm = state();
        vm.heap_mut().set_automatic(false);
        // The first round leaves the lists that it made grow, so the last two are the ones to
        // compare.
        let [_, before, after] = [(); 3].map(|()| {
            let hub = table(vm.heap_mut());
            let text = vm.heap_mut().create_string(&[b'x'; 100]);
            let text = text.expect("a string");
            let object = holder(&mut vm, [Value::Table(hub), text]);
            let heap = vm.heap_mut();
            set_field(heap, hub, b"object", object);
            // Only the loop of the two holds them now, and only the object holds the string.
            for value in [object, text, Value::Table(hub)] {
                heap.release(value).expect("a release");
            }
            heap.collect().expect("a collection");
            let freed = &heap.collections().last().expect("a collection").freed;
            let named = |object: &Collectable| object.to_string().starts_with(kind);
            assert!(freed.iter().any(named), "{kind}: {freed:?}");
            heap.bytes()
        });
        assert_eq!(after, before, "{kind}");
    }
}

#[test]
fn a_native_function_that_only_an_ephemeron_value_holds_is_freed_with_it() {
    let mut heap = Heap::with_seed(2);
    let before = heap.bytes();
    let ephemerons = weak_table(&mut heap, b"k");
    let native = heap.create_native(nothing).expect("a native function");
    let value = table(&mut heap);
    set_field(&mut heap, value, b"key", native);
    heap.table_set(ephemerons, native, Value::Table(value))
        .expect("a store");
    heap.release(native).expect("a release");
    heap.release(Value::Table(value)).expect("a release");
    heap.record_collections();
    heap.collect().expect("a collection");
    assert_eq!(heap.table_entries(ephemerons), Ok(0));
    assert!(!alive(&heap, value));
    let freed = &heap.collections()[0].freed;
    assert_eq!(
        freed
            .iter()
            .filter(|object| matches!(object, Collectable::Native(_)))
            .count(),
        1
    );
    heap.release(Value::Table(ephemerons)).expect("a release");
    heap.collect().expect("a collection");
    // The names `__mode` and `key` stay with the heap's events and the dead entry's node.
    assert!(heap.bytes() > before);
}

#[test]
fn ephemeron_values_live_while_their_table_and_key_both_do() {
    let mut heap = Heap::with_seed(3);
    let ephemerons = weak_table(&mut heap, b"k");
    // A value that refers back to its key keeps neither alive.
    let (key, value) = (table(&mut heap), table(&mut heap));
    set_field(&mut heap, value, b"key", Value::Table(key));
    heap.table_set(ephemerons, Value::Table(key), Value::Table(value))
        .expect("a store");
    // A key the host holds keeps its value.
    let (held, kept) = (table(&mut heap), table(&mut heap));
    set_field(&mut heap, kept, b"key", Value::Table(held));
    heap.table_set(ephemerons, Value::Table(held), Value::Table(kept))
        .expect("a store");
    // Two entries whose values refer to each other's keys keep nothing alive.
    let (k1, v1, k2, v2) = (
        table(&mut heap),
        table(&mut heap),
        table(&mut heap),
        table(&mut heap),
    );
    set_field(&mut heap, v1, b"next", Value::Table(k2));
    set_field(&mut heap, v2, b"next", Value::Table(k1));
    heap.table_set(ephemerons, Value::Table(k1), Value::Table(v1))
        .expect("a store");
    heap.table_set(ephemerons, Value::Table(k2), Value::Table(v2))
        .expect("a store");
    // A string key holds its value as any table does.
    let named = table(&mut heap);
    named_loop(&mut heap, named);
    set_field(&mut heap, ephemerons, b"name", Value::Table(named));
    for handle in [key, value, kept, k1, v1, k2, v2, named] {
        heap.release(Value::Table(handle)).expect("a release");
    }
    heap.collect().expect("a collection");
    assert_eq!(heap.table_entries(ephemerons), Ok(2));
    let live = [key, value, held, kept, k1, v1, k2, v2, named].map(|handle| alive(&heap, handle));
    assert_eq!(
        live,
        [false, false, true, true, false, false, false, false, true]
    );
}

/// Makes `table` refer to itself.
fn named_loop(heap: &mut Heap, table: Handle) {
    set_field(heap, table, b"self", Value::Table(table));
}

#[test]
fn an_ephemeron_table_that_nothing_reaches_takes_the_values_of_live_keys_with_it() {
    let mut heap = Heap::with_seed(5);
    let ephemerons = weak_table(&mut heap, b"k");
    named_loop(&mut heap, ephemerons);
    let (key, value) = (table(&mut heap), table(&mut heap));
    named_loop(&mut heap, value);
    heap.table_set(ephemerons, Value::Table(key), Value::Table(value))
        .expect("a store");
    // The table also uses itself as a key, which it holds weakly.
    heap.table_set(ephemerons, Value::Table(ephemerons), Value::Integer(1))
        .expect("a store");
    heap.release(Value::Table(value)).expect("a release");
    heap.release(Value::Table(ephemerons)).expect("a release");
    heap.collect().expect("a collection");
    assert_eq!(
        [ephemerons, key, value].map(|handle| alive(&heap, handle)),
        [false, true, false]
    );
}

#[test]
fn an_entry_whose_weak_key_went_releases_its_value_at_the_next_collection() {
    let mut heap = Heap::with_seed(6);
    let ephemerons = weak_table(&mut heap, b"k");
    let (key, value) = (table(&mut heap), table(&mut heap));
    named_loop(&mut heap, value);
    heap.table_set(ephemerons, Value::Table(key), Value::Table(value))
        .expect("a store");
    heap.release(Value::Table(value)).expect("a release");
    // Counting frees the key at once, and the entry is dead, but the table still counts its value.
    heap.release(Value::Table(key)).expect("a release");
    assert!(!alive(&heap, key));
    assert!(alive(&heap, value));
    heap.collect().expect("a collection");
    assert!(!alive(&heap, value));
}

#[test]
fn a_weak_value_freed_by_a_collection_releases_its_strong_key_for_the_next() {
    let mut heap = Heap::with_seed(7);
    let values = weak_table(&mut heap, b"v");
    let (key, value) = (table(&mut heap), table(&mut heap));
    named_loop(&mut heap, key);
    named_loop(&mut heap, value);
    heap.table_set(values, Value::Table(key), Value::Table(value))
        .expect("a store");
    heap.release(Value::Table(key)).expect("a release");
    heap.release(Value::Table(value)).expect("a release");
    heap.collect().expect("a collection");
    // The value went, and the entry with it; its key, a loop the table held, waits for the next.
    assert_eq!(
        [key, value].map(|handle| alive(&heap, handle)),
        [true, false]
    );
    assert_eq!(heap.table_entries(values), Ok(0));
    heap.collect().expect("a collection");
    assert!(!alive(&heap, key));
}

#[test]
fn an_ephemeron_entry_whose_key_and_value_a_collection_frees_goes_with_them() {
    let mut heap = Heap::with_seed(8);
    let ephemerons = weak_table(&mut heap, b"k");
    let (key, value) = (table(&mut heap), table(&mut heap));
    named_loop(&mut heap, key);
    set_field(&mut heap, value, b"key", Value::Table(key));
    heap.table_set(ephemerons, Value::Table(key), Value::Table(value))
        .expect("a store");
    heap.release(Value::Table(key)).expect("a release");
    heap.release(Value::Table(value)).expect("a release");
    let entries = heap.bytes();
    heap.collect().expect("a collection");
    assert_eq!(
        [key, value].map(|handle| alive(&heap, handle)),
        [false, false]
    );
    assert_eq!(heap.table_entries(ephemerons), Ok(0));
    assert!(heap.bytes() < entries);
}

/// Returns the bytes that `heap` counts once `count` weak tables came and went: the names of the
/// metatables' events, and the list of weak tables.
fn after_weak_tables(heap: &mut Heap, count: usize) -> u64 {
    let tables: Vec<Handle> = (0..count).map(|_| weak_table(heap, b"k")).collect();
    for table in tables {
        heap.release(Value::Table(table)).expect("a release");
    }
    heap.collect().expect("a collection");
    heap.bytes()
}

#[test]
fn an_ephemeron_table_that_is_its_own_key_keeps_the_value_while_something_reaches_it() {
    let mut heap = Heap::with_seed(11);
    let empty = after_weak_tables(&mut heap, 1);
    let own = weak_table(&mut heap, b"k");
    let value = table(&mut heap);
    set_field(&mut heap, value, b"table", Value::Table(own));
    heap.table_set(own, Value::Table(own), Value::Table(value))
        .expect("a store");
    heap.release(Value::Table(value)).expect("a release");
    let both = |heap: &Heap| [own, value].map(|handle| alive(heap, handle));
    heap.collect().expect("a collection");
    assert_eq!(both(&heap), [true, true]);
    // The value refers to the table, and the table to the value for as long as it lives itself.
    heap.release(Value::Table(own)).expect("a release");
    assert_eq!(both(&heap), [true, true]);
    heap.collect().expect("a collection");
    assert_eq!(both(&heap), [false, false]);
    assert_eq!(heap.bytes(), empty);
}

#[test]
fn a_loop_through_an_ephemeron_is_freed_whichever_of_its_objects_the_collector_finds_first() {
    for order in [
        [0, 1, 2],
        [0, 2, 1],
        [1, 0, 2],
        [1, 2, 0],
        [2, 0, 1],
        [2, 1, 0],
    ] {
        let mut heap = Heap::with_seed(14);
        let empty = after_weak_tables(&mut heap, 1);
        let ephemerons = weak_table(&mut heap, b"k");
        let (key, value) = (table(&mut heap), table(&mut heap));
        set_field(&mut heap, value, b"key", Value::Table(key));
        set_field(&mut heap, value, b"table", Value::Table(ephemerons));
        heap.table_set(ephemerons, Value::Table(key), Value::Table(value))
            .expect("a store");
        let tables = [ephemerons, key, value];
        // The collector goes through the tables in the order in which they lose a reference.
        for position in order {
            heap.release(Value::Table(tables[position]))
                .expect("a release");
        }
        heap.collect().expect("a collection");
        let live = tables.map(|handle| alive(&heap, handle));
        assert_eq!((live, heap.bytes()), ([false; 3], empty), "{order:?}");
    }
}

#[test]
fn a_key_of_several_ephemeron_tables_keeps_its_value_while_one_of_them_lives() {
    let mut heap = Heap::with_seed(12);
    let [first, second] = [(); 2].map(|()| weak_table(&mut heap, b"k"));
    // Only a collection frees the first table, since it holds itself under a key that is no object.
    named_loop(&mut heap, first);
    let (key, value) = (table(&mut heap), table(&mut heap));
    set_field(&mut heap, value, b"key", Value::Table(key));
    for ephemerons in [first, second] {
        heap.table_set(ephemerons, Value::Table(key), Value::Table(value))
            .expect("a store");
    }
    heap.release(Value::Table(value)).expect("a release");
    let all = |heap: &Heap| [first, second, key, value].map(|handle| alive(heap, handle));
    heap.collect().expect("a collection");
    assert_eq!(all(&heap), [true; 4]);
    heap.release(Value::Table(first)).expect("a release");
    heap.collect().expect("a collection");
    assert_eq!(all(&heap), [false, true, true, true]);
    // Now the value keeps its key, and the table the value only as long as the key lives.
    heap.release(Value::Table(key)).expect("a release");
    heap.collect().expect("a collection");
    assert_eq!(all(&heap), [false, true, false, false]);
    assert_eq!(heap.table_entries(second), Ok(0));
}

#[test]
fn a_loop_of_ephemeron_tables_through_each_other_s_keys_is_freed_whole() {
    let mut heap = Heap::with_seed(13);
    let empty = after_weak_tables(&mut heap, 5);
    // Table n maps key n to key n + 1, and every key holds every table.
    let tables = [(); 5].map(|()| weak_table(&mut heap, b"k"));
    let keys = [(); 5].map(|()| table(&mut heap));
    for n in 0..5 {
        heap.table_set(
            tables[n],
            Value::Table(keys[n]),
            Value::Table(keys[(n + 1) % 5]),
        )
        .expect("a store");
        for (held, name) in tables.iter().zip([b"a", b"b", b"c", b"d", b"e"]) {
            set_field(&mut heap, keys[n], name, Value::Table(*held));
        }
    }
    let live = |heap: &Heap| {
        tables
            .into_iter()
            .chain(keys)
            .filter(|&handle| alive(heap, handle))
            .count()
    };
    for handle in tables {
        heap.release(Value::Table(handle)).expect("a release");
    }
    for &handle in &keys[1..] {
        heap.release(Value::Table(handle)).expect("a release");
    }
    // One key keeps the tables, which pass on from each key to the next.
    heap.collect().expect("a collection");
    assert_eq!(live(&heap), 10);
    heap.release(Value::Table(keys[0])).expect("a release");
    heap.collect().expect("a collection");
    assert_eq!((live(&heap), heap.bytes()), (0, empty));
}

#[test]
fn a_full_list_of_candidates_drops_the_freed_ones_before_it_grows() {
    let mut heap = Heap::with_seed(9);
    let copy_and_drop = |heap: &mut Heap, handle: Handle| {
        heap.increment(Value::Table(handle)).expect("a copy");
        heap.release(Value::Table(handle)).expect("a release");
    };
    let tables: Vec<Handle> = (0..4).map(|_| table(&mut heap)).collect();
    for &handle in &tables {
        copy_and_drop(&mut heap, handle);
    }
    // Four candidates fill a list of 4 entries of 16 bytes.
    assert_eq!(heap.bytes(), 4 * 104 + 4 * 16);
    for &handle in &tables {
        heap.release(Value::Table(handle)).expect("a release");
    }
    assert_eq!(heap.bytes(), 4 * 16);
    // A fifth candidate finds the list full of freed objects, and takes the room they leave.
    let fifth = table(&mut heap);
    copy_and_drop(&mut heap, fifth);
    assert_eq!(heap.bytes(), 104 + 4 * 16);
    // Full of live candidates, the list doubles.
    let more: Vec<Handle> = (0..4).map(|_| table(&mut heap)).collect();
    for &handle in &more {
        copy_and_drop(&mut heap, handle);
    }
    assert_eq!(heap.bytes(), 5 * 104 + 8 * 16);
    heap.collect().expect("a collection");
    assert_eq!(heap.bytes(), 5 * 104);
}

#[test]
fn a_full_list_of_weak_tables_drops_the_freed_ones_before_it_grows() {
    let mut heap = Heap::with_seed(10);
    // The string `v` stays interned throughout, so making and freeing tables doesn't change it.
    let mode = heap.create_string(b"v").expect("a string");
    let weak = |heap: &mut Heap| weak_table(heap, b"v");
    let first = weak(&mut heap);
    heap.release(Value::Table(first)).expect("a release");
    heap.collect().expect("a collection");
    let base = heap.bytes();
    // Four weak tables fill the list's 4 entries, and their metatables, which each table's own
    // reference keeps, the list of candidates' 4.
    let tables: Vec<Handle> = (0..4).map(|_| weak(&mut heap)).collect();
    for handle in tables {
        heap.release(Value::Table(handle)).expect("a release");
    }
    let freed = heap.bytes();
    // A fifth finds both lists full of freed objects, and takes the room they leave: it adds its
    // table, its metatable, and the metatable's one node, and neither list grows.
    let fifth = weak(&mut heap);
    assert_eq!(heap.bytes() - freed, 104 + 104 + 40);
    // A change from one weak mode to another keeps the table listed once; taking the mode away
    // takes it out.
    let metatable = table(&mut heap);
    let keys = heap.create_string(b"k").expect("a string");
    set_field(&mut heap, metatable, b"__mode", keys);
    heap.release(keys).expect("a release");
    heap.set_metatable(Value::Table(fifth), Some(metatable))
        .expect("a metatable");
    heap.set_metatable(Value::Table(fifth), None)
        .expect("no metatable");
    heap.release(Value::Table(metatable)).expect("a release");
    heap.release(Value::Table(fifth)).expect("a release");
    heap.collect().expect("a collection");
    assert_eq!(heap.bytes(), base);
    heap.release(mode).expect("a release");
}

/// A finalizer that says the name of its table, and what its table's `child` says.
const FINALIZE: &str =
    "local gc = {__gc = function(o) say('finalize', o.name, o.child and o.child.name) end}";

#[test]
fn a_finalized_table_keeps_what_it_reaches_until_the_collection_after_its_finalizer() {
    let mut vm = state();
    vm.heap_mut().set_automatic(false);
    run(
        &mut vm,
        &format!(
            "{FINALIZE}
             global weak = setmetatable({{}}, {{__mode = 'k'}})
             local function make()
               local parent = setmetatable({{name = 'parent'}}, gc)
               parent.child = {{name = 'child', parent = parent}}
               weak[parent.child] = true
             end
             make()
             collect()
             say('entries', entries(weak))
             collect()
             say('entries', entries(weak))"
        ),
    );
    assert_eq!(said(), ["finalize parent child", "entries 1", "entries 0"]);
}

#[test]
fn garbage_that_refers_to_a_finalized_table_is_freed_at_once_and_the_table_later() {
    let mut vm = state();
    vm.heap_mut().set_automatic(false);
    run(
        &mut vm,
        &format!(
            "{FINALIZE}
             local function make()
               local kept = setmetatable({{name = 'kept'}}, gc)
               kept.self = kept
               -- Nothing that the finalizer reaches refers to this one.
               local loop = {{name = 'loop', first = kept, second = kept}}
               loop.self = loop
             end
             make()
             collect()
             collect()"
        ),
    );
    assert_eq!(said(), ["finalize kept nil"]);
    let freed: Vec<usize> = vm
        .heap()
        .collections()
        .iter()
        .map(|collection| collection.freed.len())
        .collect();
    assert_eq!(freed, [1, 1]);
}

#[test]
fn a_finalized_table_and_what_it_alone_reaches_leave_the_weak_values_under_every_key() {
    let mut vm = state();
    vm.heap_mut().set_automatic(false);
    run(
        &mut vm,
        "global weak = setmetatable({}, {__mode = 'v'})
         global both = setmetatable({}, {__mode = 'kv'})
         global shared = {name = 'shared'}
         local gc = {__gc = function(o)
           say('in', weak[0], weak.parent, weak[o.key], weak.child, both[o.child], entries(both))
           say('still', weak[1].name, weak.shared.name)
         end}
         local function make()
           local parent = setmetatable({}, gc)
           parent.child, parent.shared, parent.key = {parent = parent}, shared, {}
           weak[0], weak[1] = parent, shared
           weak.parent, weak.child, weak.shared = parent, parent.child, shared
           weak[parent.key], both[parent.child] = parent, parent
         end
         make()
         say('before', entries(weak), entries(both))
         collect()
         say('after', entries(weak), entries(both))",
    );
    assert_eq!(
        said(),
        [
            "before 6 1",
            "in nil nil nil nil nil 0",
            "still shared shared",
            "after 2 0"
        ]
    );
}

#[test]
fn a_freed_weak_table_keeps_no_finalizer_from_running_or_its_object_in_the_weak_values() {
    // The list of weak tables keeps a freed one until it is full or a collection runs, so the
    // finalizer runs while the list holds the first table, which is gone, and the second.
    let mut vm = state();
    run(
        &mut vm,
        "local function weak() return setmetatable({}, {__mode = 'v'}) end\n\
         weak()\n\
         local kept = weak()\n\
         local function make()\n\
         kept.object = setmetatable({}, {__gc = function() say('finalized') say(kept.object) end})\n\
         end\n\
         make()\n\
         say('the end')",
    );
    assert_eq!(said(), ["finalized", "nil", "the end"]);
}

#[test]
fn collecting_from_the_host_runs_the_waiting_finalizers_then_its_own() {
    let mut vm = state();
    vm.heap_mut().set_automatic(false);
    let results = run(
        &mut vm,
        &format!(
            "{FINALIZE}
             local function make()
               local t = setmetatable({{name = 'in a loop'}}, gc)
               t.self = t
             end
             make()
             return setmetatable({{name = 'waiting'}}, gc)"
        ),
    );
    // Dropping the host's reference queues the table's finalizer, which waits for a safe point.
    vm.heap_mut().release(results[0]).expect("a release");
    assert_eq!(said(), Vec::<String>::new());
    vm.collect().expect("a collection");
    assert_eq!(said(), ["finalize waiting nil", "finalize in a loop nil"]);
    assert!(vm.heap_mut().collect().expect("a collection"));
}

#[test]
fn a_collection_asked_for_inside_a_finalizer_runs_nothing() {
    let mut vm = state();
    run(
        &mut vm,
        "local t = setmetatable({}, {__gc = function() say('inside', collect()) end}) \
         t = nil \
         say('outside', collect())",
    );
    assert_eq!(said(), ["inside false", "outside true"]);
}

#[test]
fn the_schedule_collects_once_the_bytes_allocated_pass_the_pause() {
    let source = "local function loops()
                    for i = 0, 2000 do
                      local t = {}
                      t.self = t
                    end
                  end
                  loops()";
    let mut vm = state();
    run(&mut vm, source);
    let scheduled = vm.heap().collections().len();
    assert!(scheduled > 1, "{scheduled} collections");
    // Every loop the schedule found is freed: the last ones go with the next collection.
    let freed: usize = vm
        .heap()
        .collections()
        .iter()
        .map(|collection| collection.freed.len())
        .sum();
    vm.collect().expect("a collection");
    let total = freed + freed_kinds(&vm).len();
    assert_eq!(total, 2000);
    // A smaller pause collects more often; a stopped schedule never does.
    let mut eager = state();
    assert_eq!(
        eager
            .heap_mut()
            .set_collector_param(CollectorParam::Pause, 10),
        100
    );
    run(&mut eager, source);
    assert!(eager.heap().collections().len() > scheduled);
    let mut stopped = state();
    stopped.heap_mut().set_automatic(false);
    assert!(!stopped.heap().is_automatic());
    run(&mut stopped, source);
    assert_eq!(stopped.heap().collections(), []);
    assert!(stopped.heap().instructions() > 2000);
}

#[test]
fn the_collector_stores_its_mode_and_parameters() {
    let mut heap = Heap::with_seed(11);
    assert_eq!(heap.collections(), []);
    assert_eq!(
        heap.set_collector_mode(CollectorMode::Generational),
        CollectorMode::Incremental
    );
    assert_eq!(
        heap.set_collector_mode(CollectorMode::Incremental),
        CollectorMode::Generational
    );
    let params = [
        (CollectorParam::MinorMul, 20),
        (CollectorParam::MajorMinor, 50),
        (CollectorParam::MinorMajor, 70),
        (CollectorParam::Pause, 100),
        (CollectorParam::StepMul, 200),
        (CollectorParam::StepSize, 20_800),
    ];
    for (param, value) in params {
        assert_eq!(heap.collector_param(param), value);
        assert_eq!(heap.set_collector_param(param, value + 1), value);
        assert_eq!(heap.collector_param(param), value + 1);
    }
    assert!(heap.is_automatic());
    heap.set_automatic(false);
    assert!(!heap.is_automatic());
}

#[test]
fn a_candidate_that_the_list_had_no_room_for_is_found_by_looking_at_every_object() {
    let mut heap = Heap::with_seed(9);
    // A table and a userdata that each hold themselves, and one of each that the host holds.
    let looped = table(&mut heap);
    set_field(&mut heap, looped, b"self", Value::Table(looped));
    let Value::Userdata(looped_userdata) = heap
        .create_userdata(std::rc::Rc::new(1_u8), 1)
        .expect("a userdata")
    else {
        unreachable!("a userdata is a userdata");
    };
    heap.set_user_value(looped_userdata, 0, Value::Userdata(looped_userdata))
        .expect("a user value");
    let held = table(&mut heap);
    let held_userdata = heap
        .create_userdata(std::rc::Rc::new(2_u8), 0)
        .expect("a userdata");
    let bytes = heap.bytes();
    // The list of candidates is empty, and the memory limit leaves no room for its first entries,
    // so the releases record no candidate, and still go through.
    heap.set_limits(lunite_vm::Limits::default().memory(bytes));
    heap.release(Value::Table(looped)).expect("a release");
    heap.release(Value::Userdata(looped_userdata))
        .expect("a release");
    assert_eq!(heap.bytes(), bytes);
    heap.set_limits(lunite_vm::Limits::default());
    heap.record_collections();
    assert_eq!(heap.collect(), Ok(true));
    assert_eq!(
        heap.collections()[0].freed,
        [
            Collectable::Table(looped),
            Collectable::Userdata(looped_userdata)
        ]
    );
    assert!(alive(&heap, held));
    assert_eq!(
        heap.user_value(looped_userdata, 0),
        Err(Error::StaleHandle(looped_userdata))
    );
    // The next collection goes back to the candidates the releases record.
    heap.release(Value::Table(held)).expect("a release");
    heap.release(held_userdata).expect("a release");
    assert_eq!(heap.collect(), Ok(true));
    assert_eq!(heap.collections()[1].freed, []);
    assert_eq!(heap.bytes(), 0);
}

/// The units that the list of candidates pays for, which [`touch`] gives room for four entries of 16
/// bytes, since a collection leaves it empty.
const CANDIDATES_PAY: u64 = 4;

/// Returns the work units that the next collection of `heap` counts, after one that leaves the
/// bytes allocated so far behind, so that they pay for none of them, and after `prepare`.
fn collection_units(heap: &mut Heap, prepare: impl FnOnce(&mut Heap)) -> u64 {
    heap.collect().expect("a collection");
    prepare(heap);
    let before = heap.work_units();
    heap.collect().expect("a collection");
    heap.work_units() - before
}

/// Makes the live table `handle` a candidate of the next collection, as a script does that stores
/// it in a local and drops it.
fn touch(heap: &mut Heap, handle: Handle) {
    heap.increment(Value::Table(handle)).expect("a copy");
    heap.release(Value::Table(handle)).expect("a release");
}

#[test]
fn a_collection_counts_a_unit_for_each_object_and_each_64_bytes_of_its_parts() {
    let mut heap = Heap::with_seed(12);
    // Nothing is a candidate, so the collection visits nothing.
    let first = table(&mut heap);
    assert_eq!(collection_units(&mut heap, |_| {}), 0);
    // A chain of 1,000 tables, each with one node of 40 bytes, which are less than 64.
    let mut last = first;
    for _ in 1..1_000 {
        let next = table(&mut heap);
        set_field(&mut heap, last, b"next", Value::Table(next));
        heap.release(Value::Table(next)).expect("a release");
        last = next;
    }
    let touched = |heap: &mut Heap| touch(heap, first);
    assert_eq!(collection_units(&mut heap, touched), 1_000 - CANDIDATES_PAY);
    // An array part of 4,096 slots of 16 bytes at the end of the chain takes 1,024 more.
    for index in 0..4_096 {
        heap.table_set(last, Value::Integer(index), Value::Boolean(true))
            .expect("a store");
    }
    assert_eq!(collection_units(&mut heap, touched), 2_024 - CANDIDATES_PAY);
    heap.release(Value::Table(first)).expect("a release");
}

#[test]
fn the_bytes_allocated_since_the_last_collection_pay_for_its_visits() {
    let mut heap = Heap::with_seed(13);
    let root = table(&mut heap);
    for index in 0..1_000 {
        let member = table(&mut heap);
        heap.table_set(root, Value::Integer(index), Value::Table(member))
            .expect("a store");
        heap.release(Value::Table(member)).expect("a release");
    }
    touch(&mut heap, root);
    // The first collection visits what the 1,001 tables' own bytes have paid for.
    let before = heap.work_units();
    heap.collect().expect("a collection");
    assert_eq!(heap.work_units(), before);
    // The next one visits as much: 1,001 objects, and an array part of 1,024 slots of 16 bytes.
    let visits = 1_001 + 256;
    assert_eq!(
        collection_units(&mut heap, |heap| touch(heap, root)),
        visits - CANDIDATES_PAY
    );
    // A string of 8,000 bytes made since counts 48 more bytes, and pays for one unit each 16.
    let paid = collection_units(&mut heap, |heap| {
        touch(heap, root);
        let bytes = heap.bytes();
        let text = heap.create_string(&[b'x'; 8_000]).expect("a string");
        assert_eq!(heap.bytes() - bytes, 8_048);
        heap.release(text).expect("a release");
    });
    assert_eq!(paid, visits - CANDIDATES_PAY - 503);
    heap.release(Value::Table(root)).expect("a release");
}

#[test]
fn a_collection_counts_each_weak_table_each_time_it_looks_through_it() {
    let mut heap = Heap::with_seed(14);
    // Even an empty one takes a unit three times: in the sweep before the collection, in the search
    // for the values that live keys keep, and in the sweep after it.
    let weak: Vec<Handle> = (0..100).map(|_| weak_table(&mut heap, b"v")).collect();
    assert_eq!(collection_units(&mut heap, |_| {}), 300);
    // Its parts count each time too: here 1,024 array slots of 16 bytes, 256 units.
    for index in 0..1_024 {
        heap.table_set(weak[0], Value::Integer(index), Value::Boolean(true))
            .expect("a store");
    }
    assert_eq!(collection_units(&mut heap, |_| {}), 300 + 3 * 256);
    for handle in weak {
        heap.release(Value::Table(handle)).expect("a release");
    }
}

#[test]
fn a_search_through_the_list_of_weak_tables_counts_a_unit_for_each_64_bytes_of_the_list() {
    let mut vm = state();
    vm.heap_mut().set_automatic(false);
    // The first finalizer makes the names that the later ones find.
    let finalize = |vm: &mut Vm| {
        let before = vm.heap().work_units();
        run(vm, "local t = setmetatable({}, {__gc = say})");
        assert_eq!(said().len(), 1);
        vm.heap().work_units() - before
    };
    finalize(&mut vm);
    let without = finalize(&mut vm);
    // The list takes 8 bytes for each of its 800 tables.
    let weak: Vec<Handle> = (0..800).map(|_| weak_table(vm.heap_mut(), b"k")).collect();
    // An object whose finalizer runs next leaves the tables of weak values, which takes a search.
    assert_eq!(finalize(&mut vm) - without, 100);
    // So does a table that stops being weak.
    let heap = vm.heap_mut();
    let before = heap.work_units();
    heap.set_metatable(Value::Table(weak[0]), None)
        .expect("no metatable");
    assert_eq!(heap.work_units() - before, 100);
    for handle in weak {
        heap.release(Value::Table(handle)).expect("a release");
    }
}

#[test]
fn a_collection_that_looks_at_every_object_counts_each_slot_it_walks() {
    let mut heap = Heap::with_seed(15);
    let held = table(&mut heap);
    // 2,000 tables made and freed leave their slots behind.
    let freed: Vec<Handle> = (0..2_000).map(|_| table(&mut heap)).collect();
    for handle in freed {
        heap.release(Value::Table(handle)).expect("a release");
    }
    let units = collection_units(&mut heap, |heap| {
        // The memory limit leaves no room for the list of candidates, so the next collection looks
        // at every object.
        heap.set_limits(lunite_vm::Limits::default().memory(heap.bytes()));
        touch(heap, held);
        heap.set_limits(lunite_vm::Limits::default());
    });
    // Each slot of the tables, and the visit of the one that is alive.
    assert_eq!(units, 2_001 + 1);
    heap.release(Value::Table(held)).expect("a release");
}

#[test]
fn a_script_pays_for_collections_that_its_allocations_did_not_call_for() {
    // The loop touches a chain of 1,000 tables and makes one table each time around.
    let source = "local chain = {} for i = 0, 1000 do chain = {next = chain} end
                  tune()
                  for i = 0, 100 do local touched = chain touched = nil local made = {} end";
    let units = |tune: NativeFunction| {
        let mut vm = state();
        let native = vm.heap_mut().create_native(tune).expect("a native");
        let Value::Table(globals) = vm.globals() else {
            unreachable!("the globals are a table");
        };
        set_field(vm.heap_mut(), globals, b"tune", native);
        vm.heap_mut().release(native).expect("a release");
        run(&mut vm, source);
        vm.heap().work_units()
    };
    // On the schedule that a state starts with, no collection costs the script anything.
    let scheduled = units(nothing);
    assert_eq!(scheduled, units(stop));
    // A pause of 0 collects after every allocation, each time with the whole chain to visit, for
    // which one small table doesn't pay.
    let eager = units(collect_at_once);
    assert!(eager > scheduled + 90_000, "{eager} units, {scheduled}");
}

/// Stops the automatic collections.
fn stop(call: &mut NativeCall<'_>) -> Result<(), Error> {
    call.heap().set_automatic(false);
    Ok(())
}

/// Has a collection run after each allocation, as `collectgarbage("param", "pause", 0)` does.
fn collect_at_once(call: &mut NativeCall<'_>) -> Result<(), Error> {
    call.heap().set_collector_param(CollectorParam::Pause, 0);
    Ok(())
}

#[test]
fn a_collection_the_host_asks_for_leaves_its_finalizers_the_whole_budget() {
    let mut vm = state();
    vm.heap_mut().set_automatic(false);
    // 2,000 live tables, one of which refers to a loop whose finalizer runs a few instructions.
    let results = run(
        &mut vm,
        &format!(
            "{FINALIZE}
             local all = {{}} for i = 0, 2000 do all[i] = {{}} end
             local t = setmetatable({{name = 'in a loop'}}, gc) t.self = t
             return all"
        ),
    );
    vm.collect().expect("a collection");
    assert_eq!(said(), ["finalize in a loop nil"]);
    run(
        &mut vm,
        "local t = setmetatable({name = 'the next'}, {__gc = function(o) say(o.name) end})
         t.self = t",
    );
    let Value::Table(all) = results[0] else {
        panic!("a table: {results:?}");
    };
    touch(vm.heap_mut(), all);
    vm.heap_mut()
        .set_limits(lunite_vm::Limits::default().instructions(20));
    let before = vm.heap().work_units();
    assert_eq!(vm.collect(), Ok(()));
    assert_eq!(said(), ["the next"]);
    // Only the finalizer's own unit is left of the collection's.
    assert_eq!(vm.heap().work_units() - before, 1);
    vm.heap_mut().release(results[0]).expect("a release");
}

#[test]
fn each_finalizer_counts_a_unit_before_it_runs_and_the_ones_left_wait_for_the_next_collection() {
    let mut vm = state();
    vm.heap_mut().set_automatic(false);
    // Native finalizers run no instruction of their own. Every table is in a loop, so that one
    // collection queues them all.
    let source = "local gc = {__gc = say}
                  for i = 0, 100 do local t = setmetatable({}, gc) t.self = t end";
    run(&mut vm, source);
    vm.heap_mut()
        .set_limits(lunite_vm::Limits::default().instructions(60));
    assert_eq!(vm.collect(), Err(Error::InstructionLimit { limit: 60 }));
    assert_eq!(said().len(), 60);
    // The collection of the next call runs the rest first.
    assert_eq!(vm.collect(), Ok(()));
    assert_eq!(said().len(), 40);
    assert_eq!(vm.collect(), Ok(()));
    assert_eq!(said(), Vec::<String>::new());
}
