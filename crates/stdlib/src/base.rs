//! The base library, §6.1 of the Lua 5.5 manual: the functions a state's globals hold, such as
//! `print`, `pcall`, and `select`, as the [standard library spec] describes them. Each returns what
//! PUC-Rio Lua 5.5.1's returns and raises the errors it raises, apart from the positions that
//! count from 0, the arguments that convert nothing, and the object IDs in place of addresses.
//! `format`, which Lunite adds, writes a value as an f-string's field with that spec writes it
//! (ADR-0026: what f-strings leave open). `ipairs` and `pairs` take a list or a tuple as well,
//! walking it to its length, and `rawlen` gives any collection's length (ADR-0063). `dofile` and
//! `loadfile` come in M3.16 (ADR-0054). `list`, `tuple`, and `set` are libraries of their own,
//! which a call of builds a collection (ADR-0063).
//!
//! The module also holds what every library is opened with: [`open_library`] puts one in a state,
//! and [`put_global`] a global function, each read-only for scripts (ADR-0098: no script changes
//! the standard library).
//!
//! A function that copies or reads a whole string counts a work unit for each of its bytes first:
//! `print` each byte it writes, `error` and `assert` a message they put a place before, `warn` its
//! message, `tonumber` its string, and `load` its source, name, and mode. The others do a fixed
//! amount of work, or leave it to the VM, which counts it: the text of a value, the hash of a key,
//! a comparison of two strings, the arguments and results of a call, and a collection (ADR-0107).
//! `print` writes a string from where the heap holds it. A function that copies one, or joins
//! several, makes room for the whole copy under the memory limit first (ADR-0109).
//!
//! [standard library spec]: https://github.com/jabbott-iii/Lunite/blob/main/docs/specs/stdlib.md#libraries

use std::convert::identity;

use lunite_vm::{
    Arenas, CollectorMode, CollectorParam, Error, Event, Handle, Heap, NativeCall, NativeFunction,
    Value, Vm,
};

use crate::arguments::{
    Fragment, LOADED, Text, append, argument, argument_error, check_any, check_integer,
    check_option, check_string, check_table, copied, get, joined, opt_integer, opt_string, raise,
    raise_at, spend_bytes, table_handle, type_error, value,
};
use crate::string::text;

/// The registry's key for the iteration function that `pairs` returns, the base library's `next`.
const NEXT: &[u8] = b"_NEXT";

/// The registry's key for the iteration function that `ipairs` returns.
const IPAIRS: &[u8] = b"_IPAIRS";

/// The base functions, by name, in the order of PUC-Rio Lua 5.5.1's `base_funcs`, then the one
/// Lunite adds.
const FUNCTIONS: [(&[u8], NativeFunction); 22] = [
    (b"assert", assert),
    (b"collectgarbage", collectgarbage),
    (b"error", error),
    (b"getmetatable", getmetatable),
    (b"ipairs", ipairs),
    (b"load", load),
    (b"next", next),
    (b"pairs", pairs),
    (b"pcall", pcall),
    (b"print", print),
    (b"warn", warn),
    (b"rawequal", rawequal),
    (b"rawlen", rawlen),
    (b"rawget", rawget),
    (b"rawset", rawset),
    (b"select", select),
    (b"setmetatable", setmetatable),
    (b"tonumber", tonumber),
    (b"tostring", tostring),
    (b"type", type_of),
    (b"xpcall", xpcall),
    (b"format", format_value),
];

/// The options of `collectgarbage`, in the order of PUC-Rio's `opts`.
const GC_OPTIONS: [&[u8]; 9] = [
    b"stop",
    b"restart",
    b"collect",
    b"count",
    b"step",
    b"isrunning",
    b"generational",
    b"incremental",
    b"param",
];

/// What each of [`GC_OPTIONS`] does.
const GC_ACTIONS: [Gc; 9] = [
    Gc::Stop,
    Gc::Restart,
    Gc::Collect,
    Gc::Count,
    Gc::Step,
    Gc::IsRunning,
    Gc::Mode(CollectorMode::Generational),
    Gc::Mode(CollectorMode::Incremental),
    Gc::Param,
];

/// The parameters of `collectgarbage("param", name)`, in the order of PUC-Rio's `params`.
const GC_PARAMS: [&[u8]; 6] = [
    b"minormul",
    b"majorminor",
    b"minormajor",
    b"pause",
    b"stepmul",
    b"stepsize",
];

/// The parameter each of [`GC_PARAMS`] names.
const GC_PARAM_KINDS: [CollectorParam; 6] = [
    CollectorParam::MinorMul,
    CollectorParam::MajorMinor,
    CollectorParam::MinorMajor,
    CollectorParam::Pause,
    CollectorParam::StepMul,
    CollectorParam::StepSize,
];

/// An option of `collectgarbage`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Gc {
    Stop,
    Restart,
    Collect,
    Count,
    Step,
    IsRunning,
    Mode(CollectorMode),
    Param,
}

/// Puts the base library in `vm`: each base function in the table of globals, `_G`, which names
/// the table of globals, and `_VERSION`, which is `"Lua 5.5"`. The registry's `_LOADED` names the
/// table of globals `_G`, as PUC-Rio's `luaL_openlibs` leaves it, and keeps the iteration functions
/// that `pairs` and `ipairs` return, so that each call returns the same function (ADR-0054).
///
/// # Errors
///
/// Returns [`Error::OutOfMemory`] when the system refuses an allocation.
///
/// # Example
///
/// ```
/// use std::cell::RefCell;
/// use std::rc::Rc;
///
/// use lunite_stdlib::open_base;
/// use lunite_vm::{Error, Vm};
///
/// # fn main() -> Result<(), Error> {
/// let mut vm = Vm::with_seed(1)?;
/// open_base(&mut vm)?;
/// let printed = Rc::new(RefCell::new(Vec::new()));
/// let sink = Rc::clone(&printed);
/// vm.set_output_sink(move |line| sink.borrow_mut().extend_from_slice(line));
/// let chunk = vm.load_text(b"print(select(-1, 'a', 'b'), tostring(nil))", b"=demo", None)?;
/// vm.call(chunk, &[])?;
/// assert_eq!(*printed.borrow(), b"b\tnil\n");
/// # Ok(())
/// # }
/// ```
pub fn open_base(vm: &mut Vm) -> Result<(), Error> {
    let globals = vm.globals();
    vm.registry().and_then(|registry| {
        let heap = vm.heap_mut();
        FUNCTIONS
            .iter()
            .try_for_each(|&(name, function)| {
                heap.create_native(function).and_then(|native| {
                    let set = set_global(heap, globals, name, native).and_then(|()| {
                        if name == b"next" {
                            set(heap, registry, NEXT, native)
                        } else {
                            Ok(())
                        }
                    });
                    heap.release(native).and(set)
                })
            })
            .and_then(|()| {
                heap.create_native(ipairs_next).and_then(|native| {
                    let set = set(heap, registry, IPAIRS, native);
                    heap.release(native).and(set)
                })
            })
            .and_then(|()| set_global(heap, globals, b"_G", globals))
            .and_then(|()| {
                let version = heap.create_string(b"Lua 5.5");
                put_global(heap, globals, b"_VERSION", version)
            })
            .and_then(|()| set_loaded(heap, registry, b"_G", globals))
    })
}

/// Returns the registry's `_LOADED`, a counted reference that the caller owns, made first when the
/// registry has none, as PUC-Rio's `luaL_getsubtable` does.
pub(crate) fn loaded(heap: &mut Heap, registry: Value) -> Result<Value, Error> {
    subtable(heap, registry, LOADED)
}

/// Returns the table that the field `name` of `table` holds, a counted reference that the caller
/// owns, made first when the field holds no table, as PUC-Rio's `luaL_getsubtable` does.
pub(crate) fn subtable(heap: &mut Heap, table: Value, name: &[u8]) -> Result<Value, Error> {
    get(heap, table, name).and_then(|found| {
        if table_handle(found).is_some() {
            Ok(found)
        } else {
            heap.create_table(0, 1)
                .and_then(|made| set(heap, table, name, made).map(|()| made))
        }
    })
}

/// Puts a library in `vm` as PUC-Rio's `luaL_newlib` and `luaL_requiref` leave one: a table with
/// room for `fields` keys, holding a new native function for each of `functions`, by name, and the
/// fields `more` sets, which is `name` in the table of globals and in the registry's `_LOADED`. No
/// script may change it but for the fields that `settings` names, as [`publish`] says.
pub(crate) fn open_library(
    vm: &mut Vm,
    name: &'static str,
    settings: &'static [&'static str],
    functions: &[(&[u8], NativeFunction)],
    fields: usize,
    more: impl FnOnce(&mut Heap, Value) -> Result<(), Error>,
) -> Result<(), Error> {
    let globals = vm.globals();
    vm.registry().and_then(|registry| {
        let heap = vm.heap_mut();
        heap.create_table(0, fields).and_then(|library| {
            let opened = functions
                .iter()
                .try_for_each(|&(name, function)| {
                    heap.create_native(function).and_then(|native| {
                        let set = set(heap, library, name, native);
                        heap.release(native).and(set)
                    })
                })
                .and_then(|()| more(heap, library))
                .and_then(|()| publish(heap, [globals, registry], library, name, settings));
            heap.release(library).and(opened)
        })
    })
}

/// Puts the table `library` in the table of globals and in the registry's `_LOADED`, both given in
/// that order, as `name`, and makes it and both entries read-only for scripts, but for the fields
/// that `settings` names (ADR-0098: no script changes the standard library).
pub(crate) fn publish(
    heap: &mut Heap,
    [globals, registry]: [Value; 2],
    library: Value,
    name: &'static str,
    settings: &'static [&'static str],
) -> Result<(), Error> {
    set_global(heap, globals, name.as_bytes(), library)
        .and_then(|()| set_loaded(heap, registry, name.as_bytes(), library))
        .and_then(|()| make_read_only(heap, library, name, settings))
}

/// Sets `name` in the registry's `_LOADED`, which `package.loaded` is, to `library`, and makes the
/// entry read-only for scripts, so that `require` gives every script the same library.
fn set_loaded(heap: &mut Heap, registry: Value, name: &[u8], library: Value) -> Result<(), Error> {
    loaded(heap, registry).and_then(|loaded| {
        let set = set_read_only(heap, loaded, "package.loaded", name, library);
        heap.release(loaded).and(set)
    })
}

/// Sets the global `name` to `value`, and makes it read-only for scripts, as each global that names
/// a part of the library is.
fn set_global(heap: &mut Heap, globals: Value, name: &[u8], value: Value) -> Result<(), Error> {
    set_read_only(heap, globals, "_G", name, value)
}

/// Sets the global `name`, as [`set_global`] does, to `made`, a new value that the caller owns,
/// which it then releases.
pub(crate) fn put_global(
    heap: &mut Heap,
    globals: Value,
    name: &[u8],
    made: Result<Value, Error>,
) -> Result<(), Error> {
    made.and_then(|value| {
        let set = set_global(heap, globals, name, value);
        heap.release(value).and(set)
    })
}

/// Sets the field `name` of `table`, which errors call `shown`, to `value`, as [`set`] does, and
/// makes it read-only for scripts, as [`Heap::make_entry_read_only`] does.
fn set_read_only(
    heap: &mut Heap,
    table: Value,
    shown: &'static str,
    name: &[u8],
    value: Value,
) -> Result<(), Error> {
    heap.create_string(name).and_then(|key| {
        let set = table_handle(table).map_or(Ok(()), |handle| {
            heap.table_set(handle, key, value)
                .and_then(|()| heap.make_entry_read_only(handle, key, shown))
        });
        heap.release(key).and(set)
    })
}

/// Makes `table`, which errors call `shown`, read-only for scripts but for the fields that
/// `settings` names, as [`Heap::make_read_only`] does; does nothing when `table` isn't a table.
pub(crate) fn make_read_only(
    heap: &mut Heap,
    table: Value,
    shown: &'static str,
    settings: &'static [&'static str],
) -> Result<(), Error> {
    table_handle(table).map_or(Ok(()), |handle| {
        heap.make_read_only(handle, shown, settings)
    })
}

/// Sets the field `name` of `table` to `value`, without metamethods; does nothing when `table`
/// isn't a table.
pub(crate) fn set(heap: &mut Heap, table: Value, name: &[u8], value: Value) -> Result<(), Error> {
    heap.create_string(name).and_then(|key| {
        let set = table_handle(table).map_or(Ok(()), |handle| heap.table_set(handle, key, value));
        heap.release(key).and(set)
    })
}

/// Pushes a copy of `value`, with a counted reference of its own, as a result.
pub(crate) fn push_copy(call: &mut NativeCall<'_>, value: Value) -> Result<(), Error> {
    call.heap().increment(value).and_then(|()| call.push(value))
}

/// Pushes copies of the arguments from argument `from` on, counting from 1, as results.
pub(crate) fn push_arguments(call: &mut NativeCall<'_>, from: usize) -> Result<(), Error> {
    (from..=call.arguments().len()).try_for_each(|n| {
        let copied = value(call, n);
        push_copy(call, copied)
    })
}

/// Returns the first of `results`, which the caller owns, releasing the others, or `nil`.
pub(crate) fn first(call: &mut NativeCall<'_>, results: Vec<Value>) -> Result<Value, Error> {
    let mut results = results.into_iter();
    let first = results.next().unwrap_or(Value::Nil);
    results
        .try_for_each(|other| call.heap().release(other))
        .map(|()| first)
}

/// Returns whether `byte` is one of PUC-Rio's `SPACECHARS`, the spaces of C's `isspace`.
const fn is_space(byte: u8) -> bool {
    matches!(byte, b' ' | b'\t' | b'\n' | 0x0b | 0x0c | b'\r')
}

/// Raises `value` as an error, as `error` does: a string gets the chunk and line of the Lua
/// function `level` levels up before it when `level` is above 0, and any other value stays as it
/// is.
fn raise_value(call: &mut NativeCall<'_>, value: Value, level: i64) -> Error {
    match value {
        Value::String(message) if level > 0 => {
            let level = usize::try_from(level).unwrap_or(usize::MAX);
            spend_bytes(call, message)
                .map_or_else(identity, |()| raise_at(call, level, &[message.into()]))
        }
        other => call
            .heap()
            .increment(other)
            .map_or_else(identity, |()| Error::Value(other)),
    }
}

/// `assert(v [, message, ...])`: returns its arguments when `v` is true, as an `if` tests it
/// (ADR-0025), and otherwise raises `message`, or `assertion failed!`, as `error` raises it.
fn assert(call: &mut NativeCall<'_>) -> Result<(), Error> {
    let condition = value(call, 1);
    if call.truth(condition)? {
        return push_arguments(call, 1);
    }
    check_any(call, 1)?;
    match argument(call, 2) {
        Some(message) => Err(raise_value(call, message, 1)),
        None => Err(raise(call, b"assertion failed!")),
    }
}

/// `collectgarbage([option [, arg]])`: runs `option` on the loop collector, as the memory spec's
/// `collectgarbage` describes. Inside a finalizer every option returns `fail`, and `param` returns
/// -1, as PUC-Rio Lua 5.5.1's do.
fn collectgarbage(call: &mut NativeCall<'_>) -> Result<(), Error> {
    let action = GC_ACTIONS[check_option(call, 1, Some(b"collect"), &GC_OPTIONS)?];
    // Each option checks its own arguments before the collector is asked, as in PUC-Rio.
    let param = match action {
        Gc::Step => opt_integer(call, 2, 0).map(|_| None),
        Gc::Param => check_option(call, 2, None, &GC_PARAMS).and_then(|param| {
            opt_integer(call, 3, -1).map(|value| Some((GC_PARAM_KINDS[param], value)))
        }),
        Gc::Stop | Gc::Restart | Gc::Collect | Gc::Count | Gc::IsRunning | Gc::Mode(_) => Ok(None),
    }?;
    if call.heap().is_finalizing() {
        let fail = if action == Gc::Param {
            Value::Integer(-1)
        } else {
            Value::Nil
        };
        return call.push(fail);
    }
    let heap = call.heap();
    let result = match action {
        Gc::Stop | Gc::Restart => {
            heap.set_automatic(action == Gc::Restart);
            Ok(Value::Integer(0))
        }
        Gc::Collect => heap.collect().map(|_| Value::Integer(0)),
        Gc::Count => Ok(Value::Float(kilobytes(heap.bytes()))),
        Gc::Step => heap.collect().map(Value::Boolean),
        Gc::IsRunning => Ok(Value::Boolean(heap.is_automatic())),
        Gc::Mode(mode) => {
            let name: &[u8] = match heap.set_collector_mode(mode) {
                CollectorMode::Incremental => b"incremental",
                CollectorMode::Generational => b"generational",
            };
            heap.create_string(name)
        }
        Gc::Param => Ok(param.map_or(Value::Nil, |(param, value)| {
            let previous = if value < 0 {
                heap.collector_param(param)
            } else {
                heap.set_collector_param(param, u32::try_from(value).unwrap_or(u32::MAX))
            };
            Value::Integer(i64::from(previous))
        })),
    };
    result.and_then(|result| call.push(result))
}

/// Returns `bytes` in kilobytes of 1,024 bytes, as `collectgarbage("count")` gives them: PUC-Rio's
/// whole kilobytes plus the rest divided by 1,024.
fn kilobytes(bytes: u64) -> f64 {
    let whole = u32::try_from(bytes / 1024).unwrap_or(u32::MAX);
    let rest = u32::try_from(bytes % 1024).unwrap_or_default();
    f64::from(whole) + f64::from(rest) / 1024.0
}

/// `error(message [, level])`: raises `message`, with the chunk and line of the Lua function
/// `level` levels up before a string, 1 by default, the function that called `error`.
fn error(call: &mut NativeCall<'_>) -> Result<(), Error> {
    let level = opt_integer(call, 2, 1)?;
    let message = value(call, 1);
    Err(raise_value(call, message, level))
}

/// `getmetatable(object)`: returns `object`'s metatable, or its `__metatable` field when it has
/// one, or `nil`.
fn getmetatable(call: &mut NativeCall<'_>) -> Result<(), Error> {
    let object = check_any(call, 1)?;
    let heap = call.heap();
    heap.metatable(object)
        .and_then(|metatable| match metatable {
            None => Ok(Value::Nil),
            Some(metatable) => heap.metamethod(object, Event::Metatable).map(|field| {
                if field == Value::Nil {
                    Value::Table(metatable)
                } else {
                    field
                }
            }),
        })
        .and_then(|result| push_copy(call, result))
}

/// `ipairs(t)`: returns the iteration function, `t`, and -1, so that a generic `for` visits `t[0]`,
/// `t[1]`, and so on, to the first `nil`.
fn ipairs(call: &mut NativeCall<'_>) -> Result<(), Error> {
    let object = check_any(call, 1)?;
    call.registry()
        .and_then(|registry| get(call.heap(), registry, IPAIRS))
        .and_then(|function| call.push(function))
        .and_then(|()| push_copy(call, object))
        .and_then(|()| call.push(Value::Integer(-1)))
}

/// The iteration function of `ipairs`: returns `i + 1` and `t[i + 1]`, read through `__index`, or
/// `nil` alone when that is `nil`. For a list or a tuple, it returns `i + 1` and its element, `nil`
/// included, until `i + 1` is the length, and `nil` alone after (ADR-0063).
fn ipairs_next(call: &mut NativeCall<'_>) -> Result<(), Error> {
    let position = check_integer(call, 2)?.wrapping_add(1);
    match value(call, 1) {
        Value::List(sequence) | Value::Tuple(sequence) => {
            let element = usize::try_from(position).ok().and_then(|at| {
                call.heap()
                    .elements(sequence)
                    .ok()
                    .and_then(|values| values.get(at).copied())
            });
            match element {
                Some(element) => call
                    .push(Value::Integer(position))
                    .and_then(|()| push_copy(call, element)),
                None => call.push(Value::Nil),
            }
        }
        object => {
            let element = call.index(object, Value::Integer(position))?;
            if element == Value::Nil {
                call.push(Value::Nil)
            } else {
                call.push(Value::Integer(position))
                    .and_then(|()| call.push(element))
            }
        }
    }
}

/// `load(chunk [, chunkname [, mode [, env]]])`: compiles `chunk`, a string or a function that
/// returns its pieces, or reads it as a precompiled chunk when the mode and the host allow it, and
/// returns a function of it, or `nil` and the message of its first error. Each byte of the chunk
/// counts a work unit before it is compiled, and one more as a function returns it.
///
/// The compiler reads the chunk and its name while it changes the heap, so both are copies, which
/// are held while anything else allocates (ADR-0109).
fn load(call: &mut NativeCall<'_>) -> Result<(), Error> {
    let mode = opt_string(call, 3)?;
    if let Some(mode) = mode {
        spend_bytes(call, mode)?;
        if text(call.heap(), mode).contains(&b'B') {
            return Err(argument_error(call, 3, b"invalid mode"));
        }
    }
    let env = argument(call, 4);
    let name = opt_string(call, 2)?
        .map(|name| copied(call, name))
        .transpose()?;
    let given = value(call, 1);
    let named = name.as_ref().map_or(0, Vec::len);
    call.holding(named, 1, |call| {
        let (source, default) = match given {
            // `load_chunk` counts these bytes, which are the name too when the call gives none.
            Value::String(chunk) => (joined(call.heap(), &[chunk.into()]), None),
            Value::Function(_) | Value::Native(_) => (read(call, given), Some(&b"=(load)"[..])),
            _ => return Ok(None),
        };
        let loaded = source.and_then(|source| {
            let name = name.as_deref().or(default).unwrap_or(&source);
            load_chunk(call, &source, name, mode.map(Fragment::from), env)
        });
        Ok(Some(loaded))
    })
    .and_then(|loaded| match loaded {
        Some(loaded) => push_loaded(call, loaded),
        None => Err(type_error(call, 1, "function")),
    })
}

/// Pushes what `load` and `loadfile` return for `loaded`: the function, or `nil` and the message
/// of the error that kept the chunk from loading, a limit's apart, which is returned.
pub(crate) fn push_loaded(
    call: &mut NativeCall<'_>,
    loaded: Result<Value, Error>,
) -> Result<(), Error> {
    match loaded {
        Ok(function) => call.push(function),
        Err(Error::Syntax(message)) => call
            .heap()
            .create_string_from(message.into_vec())
            .and_then(|message| failed(call, message)),
        Err(other) => call
            .error_value(other)
            .and_then(|message| failed(call, message)),
    }
}

/// Pushes `nil` and `message`, a counted reference the call takes over, as `load` returns an
/// error.
pub(crate) fn failed(call: &mut NativeCall<'_>, message: Value) -> Result<(), Error> {
    call.push(Value::Nil).and_then(|()| call.push(message))
}

/// The byte every precompiled chunk starts with: 27, the escape character, which no source text
/// starts with.
pub(crate) const CHUNK_START: u8 = 27;

/// Loads `source`, a chunk named `name`, with `env` as its `_ENV`, as `load` does under `mode`: a
/// precompiled chunk, which starts with the byte 27, through [`NativeCall::load_binary`], and text
/// through [`NativeCall::load_text`], each only when `mode` allows its kind, as PUC-Rio's
/// `checkmode` checks it. A state whose host didn't grant binary chunks checks a precompiled chunk
/// against the mode without `b` (ADR-0054, ADR-0073), so its scripts never load one. Each byte of
/// `source` counts a work unit, whether its mode allows it or not. `source`, a copy that the caller
/// made, is held while the chunk is made of it (ADR-0109).
pub(crate) fn load_chunk(
    call: &mut NativeCall<'_>,
    source: &[u8],
    name: &[u8],
    mode: Option<Fragment<'_>>,
    env: Option<Value>,
) -> Result<Value, Error> {
    let binary = source.first() == Some(&CHUNK_START);
    match check_mode(call, binary, mode) {
        // The functions that load a chunk count its bytes themselves.
        Ok(()) => call.holding(source.len(), 1, |call| {
            if binary {
                call.load_binary(source, name, env)
            } else {
                call.load_text(source, name, env)
            }
        }),
        Err(refused) => call.spend(source.len()).and(Err(refused)),
    }
}

/// Returns [`Error::Syntax`] with the message `load` gives when `mode` doesn't allow a chunk of
/// its kind, `binary` or text, as PUC-Rio's `checkmode` writes it. A binary chunk's check uses
/// the mode without `b` unless the host granted binary chunks; a text chunk's uses the mode as
/// given; and no mode allows either.
fn check_mode(
    call: &mut NativeCall<'_>,
    binary: bool,
    mode: Option<Fragment<'_>>,
) -> Result<(), Error> {
    let mode = mode.unwrap_or(Fragment::Bytes(b"bt"));
    let refused = binary && !call.binary_chunks();
    let (kind, letter) = if binary {
        ("binary", b'b')
    } else {
        ("text", b't')
    };
    if !refused && mode.bytes(call.heap()).contains(&letter) {
        return Ok(());
    }
    joined(
        call.heap(),
        &[
            "attempt to load a ".into(),
            kind.into(),
            " chunk (mode is '".into(),
        ],
    )
    .and_then(|mut message| {
        let start = message.len();
        append(call.heap(), &mut message, &[mode])
            .map(|()| {
                if refused {
                    message
                        .extract_if(start.., |byte| *byte == letter)
                        .for_each(drop);
                }
            })
            .and_then(|()| append(call.heap(), &mut message, &["')".into()]))
            .and_then(|()| Err(Error::Syntax(message.into_boxed_slice())))
    })
}

/// Reads the pieces of a chunk from `reader`, a function that `load` calls until it returns `nil`
/// or an empty string, and returns them joined, or the error that stopped it: the reader's, or
/// `reader function must return a string` for a piece of another type.
///
/// It stops reading once the pieces pass the state's source length, so that the lexer refuses the
/// chunk without the reader's pieces piling up past it. Each byte of a piece counts a work unit as
/// it is read, and the pieces read so far are held while the reader runs (ADR-0109).
fn read(call: &mut NativeCall<'_>, reader: Value) -> Result<Vec<u8>, Error> {
    let longest = usize::try_from(call.heap().limits().source_len).unwrap_or(usize::MAX);
    let mut source = Vec::new();
    loop {
        let piece = call.holding(source.capacity(), 1, |call| {
            call.call(reader, &[])
                .and_then(|results| first(call, results))
        })?;
        // The bytes that the piece adds, or `None` for a piece that isn't a string.
        let added = match piece {
            Value::Nil => Ok(Some(0)),
            Value::String(string) => spend_bytes(call, string)
                .and_then(|()| append(call.heap(), &mut source, &[string.into()]))
                .map(|()| Some(text(call.heap(), string).len())),
            _ => Ok(None),
        };
        match call.heap().release(piece).and(added)? {
            Some(0) => return Ok(source),
            Some(_) if source.len() > longest => return Ok(source),
            Some(_) => {}
            None => return Err(raise(call, b"reader function must return a string")),
        }
    }
}

/// `next(table [, key])`: returns the entry after `key` in `table`, or its first entry, or `nil`
/// after the last.
fn next(call: &mut NativeCall<'_>) -> Result<(), Error> {
    let table = check_table(call, 1)?;
    let key = value(call, 2);
    match call.heap().table_next(table, key)? {
        Some((key, value)) => call.push(key).and_then(|()| call.push(value)),
        None => call.push(Value::Nil),
    }
}

/// `pairs(t)`: returns `next`, `t`, `nil`, and `nil`, or the first four results of `t`'s
/// `__pairs`, called by a plain call (ADR-0054). For a list or a tuple without `__pairs`, it
/// returns what `ipairs` returns, and `nil`, so that it visits each position and its element
/// (ADR-0063).
fn pairs(call: &mut NativeCall<'_>) -> Result<(), Error> {
    let object = check_any(call, 1)?;
    call.heap()
        .metamethod(object, Event::Pairs)
        .and_then(|handler| {
            if handler == Value::Nil {
                let (iterator, control) = match object {
                    Value::List(_) | Value::Tuple(_) => (IPAIRS, Value::Integer(-1)),
                    _ => (NEXT, Value::Nil),
                };
                call.registry()
                    .and_then(|registry| get(call.heap(), registry, iterator))
                    .and_then(|iterator| call.push(iterator))
                    .and_then(|()| push_copy(call, object))
                    .and_then(|()| call.push(control))
                    .and_then(|()| call.push(Value::Nil))
            } else {
                call.call(handler, &[object]).and_then(|results| {
                    let mut results = results.into_iter();
                    (0..4)
                        .try_for_each(|_| call.push(results.next().unwrap_or(Value::Nil)))
                        .and_then(|()| results.try_for_each(|extra| call.heap().release(extra)))
                })
            }
        })
}

/// `pcall(f, ...)`: calls `f` with the other arguments in a protected call, and returns `true`
/// and its results, or `false` and the error's value. The arguments are called where they lie,
/// with no copy, as PUC-Rio's are (ADR-0069).
fn pcall(call: &mut NativeCall<'_>) -> Result<(), Error> {
    check_any(call, 1)?;
    call.protected_call_of_arguments(None)
}

/// `print(...)`: writes the text of each argument, as `tostring` gives it, separated by tabs and
/// followed by a line feed, to the state's output sink. Each argument's text is written once it is
/// made, as PUC-Rio's `print` writes it, so an error in a later argument's `__tostring` leaves the
/// earlier ones written. A sink that stops the script stops `print` at that piece (ADR-0079). Each
/// byte it writes counts a work unit: the tabs and the line feed first, then each text.
fn print(call: &mut NativeCall<'_>) -> Result<(), Error> {
    let count = call.arguments().len();
    call.spend(count.max(1))?;
    for n in 1..=count {
        let shown = call.tostring(value(call, n))?;
        let text = Text::of(shown);
        let len = text.bytes(call.heap()).len();
        let written = call
            .spend(len)
            .and_then(|()| {
                if n > 1 {
                    call.write_output(b"\t")
                } else {
                    Ok(())
                }
            })
            .and_then(|()| match &text {
                Text::String(string) => call.write_output_string(*string),
                Text::Number(digits) => call.write_output(digits.as_bytes()),
            });
        call.heap().release(shown).and(written)?;
    }
    call.write_output(b"\n")
}

/// `rawequal(a, b)`: returns whether `a` and `b` are equal without metamethods.
fn rawequal(call: &mut NativeCall<'_>) -> Result<(), Error> {
    let a = check_any(call, 1)?;
    let b = check_any(call, 2)?;
    call.raw_equal(a, b)
        .and_then(|equal| call.push(Value::Boolean(equal)))
}

/// `rawlen(v)`: returns the border of a table without `__len`, a string's length in bytes, or the
/// length of a list, a tuple, or a set.
fn rawlen(call: &mut NativeCall<'_>) -> Result<(), Error> {
    let size = |len: usize| i64::try_from(len).unwrap_or(i64::MAX);
    let length = match argument(call, 1) {
        Some(Value::Table(table)) => call.heap().table_length(table),
        Some(Value::String(string)) => call
            .heap()
            .string_bytes(string)
            .map(|bytes| size(bytes.len())),
        Some(Value::List(sequence) | Value::Tuple(sequence)) => call
            .heap()
            .elements(sequence)
            .map(|values| size(values.len())),
        Some(Value::Set(set)) => call.heap().set_len(set).map(size),
        _ => Err(type_error(call, 1, "table or string")),
    };
    length.and_then(|length| call.push(Value::Integer(length)))
}

/// `rawget(table, key)`: returns `table[key]` without metamethods.
fn rawget(call: &mut NativeCall<'_>) -> Result<(), Error> {
    let table = check_table(call, 1)?;
    let key = check_any(call, 2)?;
    call.heap()
        .table_get(table, key)
        .and_then(|value| call.push(value))
}

/// `rawset(table, key, value)`: sets `table[key]` to `value` without metamethods, and returns
/// `table`.
fn rawset(call: &mut NativeCall<'_>) -> Result<(), Error> {
    let table = check_table(call, 1)?;
    let key = check_any(call, 2)?;
    let value = check_any(call, 3)?;
    call.raw_set(table, key, value)
        .and_then(|()| push_copy(call, Value::Table(table)))
}

/// `select(index, ...)`: returns the arguments after `index` from position `index` on, counting
/// from 0, or from the end for a negative `index`, so `select(-1, ...)` is the last; or their
/// number for a string that starts with `#`.
fn select(call: &mut NativeCall<'_>) -> Result<(), Error> {
    let count = call.arguments().len().saturating_sub(1);
    let counted = i64::try_from(count).unwrap_or(i64::MAX);
    if let Value::String(first) = value(call, 1)
        && text(call.heap(), first).first() == Some(&b'#')
    {
        return call.push(Value::Integer(counted));
    }
    let index = check_integer(call, 1)?;
    let start = if index < 0 {
        counted.saturating_add(index)
    } else {
        index.min(counted)
    };
    if start < 0 {
        return Err(argument_error(call, 1, b"index out of range"));
    }
    push_arguments(call, usize::try_from(start).unwrap_or(count) + 2)
}

/// `setmetatable(table, metatable)`: gives `table` the metatable `metatable`, or none for `nil`,
/// and returns `table`; raises `cannot change a protected metatable` when its metatable has
/// `__metatable`.
fn setmetatable(call: &mut NativeCall<'_>) -> Result<(), Error> {
    let handle = check_table(call, 1)?;
    let table = Value::Table(handle);
    let metatable = match argument(call, 2) {
        Some(Value::Nil) => None,
        Some(Value::Table(metatable)) => Some(metatable),
        _ => return Err(type_error(call, 2, "nil or table")),
    };
    call.heap()
        .metamethod(table, Event::Metatable)
        .and_then(|protected| {
            if protected == Value::Nil {
                call.set_metatable(handle, metatable)
                    .and_then(|()| push_copy(call, table))
            } else {
                Err(raise(call, b"cannot change a protected metatable"))
            }
        })
}

/// `tonumber(e [, base])`: returns `e` when it is a number, the number a string writes, or with
/// `base`, the integer a string writes in that base, from 2 to 36; `nil` when there is none.
/// Nothing but a string reads as a number, and with `base` only a string is taken.
fn tonumber(call: &mut NativeCall<'_>) -> Result<(), Error> {
    if matches!(argument(call, 2), None | Some(Value::Nil)) {
        let number = match argument(call, 1) {
            Some(number @ (Value::Integer(_) | Value::Float(_))) => Ok(number),
            Some(Value::String(handle)) => numeral(call, handle),
            _ => check_any(call, 1).map(|_| Value::Nil),
        };
        return number.and_then(|number| call.push(number));
    }
    let base = check_integer(call, 2)?;
    let Some(Value::String(handle)) = argument(call, 1) else {
        return Err(type_error(call, 1, "string"));
    };
    let Some(base) = u32::try_from(base)
        .ok()
        .filter(|base| (2..=36).contains(base))
    else {
        return Err(argument_error(call, 2, b"base out of range"));
    };
    spend_bytes(call, handle)?;
    let number = integer_in_base(text(call.heap(), handle), base);
    call.push(number.map_or(Value::Nil, Value::Integer))
}

/// Returns the number that the string `handle` writes, or `nil` when it writes none, after counting
/// a work unit for each of its bytes.
fn numeral(call: &mut NativeCall<'_>, handle: Handle) -> Result<Value, Error> {
    spend_bytes(call, handle)
        .map(|()| Value::from_number_text(text(call.heap(), handle)).unwrap_or(Value::Nil))
}

/// Returns the integer that `text` writes in `base`, as PUC-Rio's `b_str2int` reads it: spaces, a
/// sign, the digits 0 to 9 and the letters A to Z of either case for 10 to 35, each below `base`,
/// wrapping around modulo 2^64, then spaces; `None` for any other text.
fn integer_in_base(text: &[u8], base: u32) -> Option<i64> {
    let start = text
        .iter()
        .position(|&byte| !is_space(byte))
        .unwrap_or(text.len());
    let text = &text[start..];
    let (negative, digits) = match text.split_first() {
        Some((b'-', rest)) => (true, rest),
        Some((b'+', rest)) => (false, rest),
        _ => (false, text),
    };
    let end = digits
        .iter()
        .position(|byte| !byte.is_ascii_alphanumeric())
        .unwrap_or(digits.len());
    let (numeral, rest) = digits.split_at(end);
    if numeral.is_empty() || !rest.iter().copied().all(is_space) {
        return None;
    }
    numeral
        .iter()
        .try_fold(0_u64, |number, &byte| {
            char::from(byte)
                .to_digit(36)
                .filter(|&digit| digit < base)
                .map(|digit| {
                    number
                        .wrapping_mul(u64::from(base))
                        .wrapping_add(u64::from(digit))
                })
        })
        .map(|number| {
            if negative {
                number.wrapping_neg().cast_signed()
            } else {
                number.cast_signed()
            }
        })
}

/// `tostring(v)`: returns the text of `v`, as `print` writes it.
fn tostring(call: &mut NativeCall<'_>) -> Result<(), Error> {
    let value = check_any(call, 1)?;
    call.tostring(value).and_then(|text| call.push(text))
}

/// `format(value [, spec])`: returns the text of `value` by `spec`, as an f-string's field with
/// that spec writes it (ADR-0026, ADR-0061). With no spec, or `nil`, it is what `tostring` gives,
/// as for a field with no spec. With a spec, even an empty one, it is the result of `value`'s
/// `__format`, called with `value` and `spec`, which must be a string; for a number or a string,
/// its text by Python's format specification mini-language; and for an empty spec on any other
/// value, what `tostring` gives.
fn format_value(call: &mut NativeCall<'_>) -> Result<(), Error> {
    let value = check_any(call, 1)?;
    let spec = opt_string(call, 2)?;
    call.format(value, spec).and_then(|text| call.push(text))
}

/// `type(v)`: returns the name of `v`'s type.
fn type_of(call: &mut NativeCall<'_>) -> Result<(), Error> {
    let value = check_any(call, 1)?;
    call.heap()
        .create_string(value.type_name().as_bytes())
        .and_then(|name| call.push(name))
}

/// `warn(message, ...)`: sends the strings it gets, joined, as one warning to the state's warning
/// sink.
fn warn(call: &mut NativeCall<'_>) -> Result<(), Error> {
    let count = call.arguments().len().max(1);
    let mut message = Vec::new();
    for n in 1..=count {
        let piece = check_string(call, n)?;
        spend_bytes(call, piece)?;
        append(call.heap(), &mut message, &[piece.into()])?;
    }
    call.warn(&message);
    Ok(())
}

/// `xpcall(f, msgh, ...)`: calls `f` with the arguments after `msgh` in a protected call whose
/// message handler is `msgh`, and returns what `pcall` returns. The arguments are called where they
/// lie, with `msgh` taken out from among them, as PUC-Rio's are (ADR-0069).
fn xpcall(call: &mut NativeCall<'_>) -> Result<(), Error> {
    match argument(call, 2) {
        Some(Value::Function(_) | Value::Native(_)) => call.protected_call_of_arguments(Some(1)),
        _ => Err(type_error(call, 2, "function")),
    }
}
