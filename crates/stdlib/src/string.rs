//! The string library, §6.4 of the Lua 5.5 manual: `string.byte` through `string.upper`, as the
//! [standard library spec] describes them, with `dump` only in a state whose host granted binary
//! chunks (ADR-0073), and `join`, which Lunite adds (ADR-0063); `format` is in the
//! [`format`](crate::format) module, and
//! `pack`, `packsize`, and `unpack` in the [`pack`](crate::pack) module. Each returns what
//! PUC-Rio Lua 5.5.1's returns and raises the errors it raises, apart from the positions that count
//! from 0, the ranges that stop before their end, as Python's slices do, and the arguments that
//! convert nothing between strings and numbers (ADR-0023).
//!
//! Each function counts its work against the instruction limit before it does it (ADR-0060): a
//! unit for each byte that `sub`, `lower`, `upper`, `reverse`, `rep`, `char`, and `gsub` add to
//! their results, one for each value `byte` returns, and the steps of the pattern matcher, which
//! the [`pattern`](crate::pattern) module counts. `dump` counts a unit for each byte of its chunk
//! once it has written it, since the chunk's length isn't known before. A result built in a buffer
//! of the library's own makes room for the buffer under the memory limit first.
//!
//! [standard library spec]: https://github.com/jabbott-iii/Lunite/blob/main/docs/specs/stdlib.md#libraries

use std::iter;
use std::ops::Range;

use lunite_vm::{Arenas, Detail, Error, Handle, Heap, NativeCall, NativeFunction, Value, Vm};

use crate::arguments::{
    argument_error, check_integer, check_string, opt_integer, opt_string, raise, spend_bytes,
    table_handle, type_error, value,
};
use crate::base::{first, loaded, push_copy, set};
use crate::collection::{release_all, source_values};
use crate::format;
use crate::pack;
use crate::pattern::{Match, Matcher, Piece, Stop};

/// The string functions, by name, in the order of PUC-Rio Lua 5.5.1's `strlib`, without `dump`,
/// which [`DUMP`] holds, then the one Lunite adds.
const FUNCTIONS: [(&[u8], NativeFunction); 17] = [
    (b"byte", byte),
    (b"char", char_of),
    (b"find", find),
    (b"format", format::format),
    (b"gmatch", gmatch),
    (b"gsub", gsub),
    (b"len", len),
    (b"lower", lower),
    (b"match", pattern_match),
    (b"rep", rep),
    (b"reverse", reverse),
    (b"sub", sub),
    (b"upper", upper),
    (b"pack", pack::pack),
    (b"packsize", pack::packsize),
    (b"unpack", pack::unpack),
    (b"join", join),
];

/// `string.dump`, which a state has only when its host granted binary chunks (ADR-0073).
const DUMP: [(&[u8], NativeFunction); 1] = [(b"dump", dump)];

/// The largest size of a string: the largest integer, PUC-Rio's `MAX_SIZE` on a 64-bit target.
const MAX_SIZE: u128 = 9_223_372_036_854_775_807;

/// Puts the string library in `vm`: the table `string`, with each string function, in the table
/// of globals and in the registry's `_LOADED`, and a metatable for strings whose `__index` is the
/// table, so that `s:upper()` calls `string.upper(s)`, as PUC-Rio's `luaopen_string` leaves them.
/// The table has `string.dump` only when [`Vm::binary_chunks`] is on as the library is opened
/// (ADR-0073).
/// The metatable has no arithmetic metamethods, because no string converts to a number
/// (ADR-0023).
///
/// # Errors
///
/// Returns [`Error::OutOfMemory`] when the system refuses an allocation, and [`Error::MemoryLimit`]
/// when the library would take the heap past its memory limit.
///
/// # Example
///
/// ```
/// use lunite_stdlib::{open_base, open_string};
/// use lunite_vm::{Error, Value, Vm};
///
/// # fn main() -> Result<(), Error> {
/// let mut vm = Vm::with_seed(1)?;
/// open_base(&mut vm)?;
/// open_string(&mut vm)?;
/// let chunk = vm.load_text(b"return ('Lunite'):sub(0, 4):upper()", b"=demo", None)?;
/// let result = vm.call(chunk, &[])?[0];
/// if let Value::String(text) = result {
///     assert_eq!(vm.heap().string_bytes(text)?, b"LUNI");
/// }
/// # Ok(())
/// # }
/// ```
pub fn open_string(vm: &mut Vm) -> Result<(), Error> {
    let globals = vm.globals();
    let binary = vm.binary_chunks();
    vm.registry().and_then(|registry| {
        let heap = vm.heap_mut();
        heap.create_table(0, FUNCTIONS.len() + 1)
            .and_then(|library| {
                let opened = FUNCTIONS
                    .iter()
                    .chain(DUMP.iter().filter(|_| binary))
                    .try_for_each(|&(name, function)| {
                        heap.create_native(function).and_then(|native| {
                            let set = set(heap, library, name, native);
                            heap.release(native).and(set)
                        })
                    })
                    .and_then(|()| set(heap, globals, b"string", library))
                    .and_then(|()| loaded(heap, registry))
                    .and_then(|loaded| {
                        let set = set(heap, loaded, b"string", library);
                        heap.release(loaded).and(set)
                    })
                    .and_then(|()| set_string_metatable(heap, library));
                heap.release(library).and(opened)
            })
    })
}

/// `string.dump(function [, strip])`: returns `function`, a Lua function, as a precompiled chunk
/// that `load` reads back, with no debug information but the lines the function starts and ends on
/// when `strip` is true, as an `if` tests it (ADR-0025), as PUC-Rio's `str_dump` does. A native
/// function raises `unable to dump given function`. It counts a work unit for each byte of the
/// chunk.
fn dump(call: &mut NativeCall<'_>) -> Result<(), Error> {
    let function = value(call, 1);
    if !matches!(function, Value::Function(_) | Value::Native(_)) {
        return Err(type_error(call, 1, "function"));
    }
    let detail = if call.truth(value(call, 2))? {
        Detail::Stripped
    } else {
        Detail::Full
    };
    match call.dump(function, detail)? {
        Some(chunk) => call
            .heap()
            .spend(chunk.len())
            .and_then(|()| push_buffer(call, chunk)),
        None => Err(raise(call, b"unable to dump given function")),
    }
}

/// Gives strings a metatable whose `__index` is `library`, as PUC-Rio's `createmetatable` does.
fn set_string_metatable(heap: &mut Heap, library: Value) -> Result<(), Error> {
    heap.create_table(0, 1).and_then(|metatable| {
        let set = set(heap, metatable, b"__index", library).and_then(|()| {
            heap.create_string(b"").and_then(|string| {
                let set = heap.set_metatable(string, table_handle(metatable));
                heap.release(string).and(set)
            })
        });
        heap.release(metatable).and(set)
    })
}

/// Returns the bytes of the string `handle`, which an argument of the running call or a value of
/// its function keeps alive.
pub(crate) fn text(heap: &Heap, handle: Handle) -> &[u8] {
    heap.string_bytes(handle).unwrap_or_default()
}

/// Returns `n`, a size or a position, as an integer value.
pub(crate) fn integer(n: usize) -> Value {
    Value::Integer(i64::try_from(n).unwrap_or(i64::MAX))
}

/// Returns position `i` in a string of `len` bytes, as Python's slices place it: a negative `i`
/// counts back from the end, and a position before the start or past the end is cut to fit.
pub(crate) fn clamp(i: i64, len: usize) -> usize {
    let len = i64::try_from(len).unwrap_or(i64::MAX);
    let at = if i < 0 { (i + len).max(0) } else { i.min(len) };
    usize::try_from(at).unwrap_or_default()
}

/// Returns where a search from `init` starts in a subject of `len` bytes, as `string.find`,
/// `string.match`, and `string.gmatch` place it: a negative `init` counts back from the end, cut to
/// 0, and an `init` past the end gives `None`, because no match starts there.
pub(crate) fn search_start(init: i64, len: usize) -> Option<usize> {
    let after = i64::try_from(len).unwrap_or(i64::MAX);
    (init <= after).then(|| clamp(init, len))
}

/// `string.join(sep, c)`: returns the strings of `c`, a list, a tuple, a set, or a table's sequence
/// read without metamethods, with `sep` between each two, as Python's `sep.join(c)` does, so that
/// `(", "):join(xs)` works; or raises `sequence item 1: expected string instance, number found` for
/// the first value that isn't a string, at its position from 0 (ADR-0063).
fn join(call: &mut NativeCall<'_>) -> Result<(), Error> {
    let separator = check_string(call, 1)?;
    let values = source_values(call, 2)?;
    let joined = joined(call, separator, &values);
    release_all(call.heap(), values)
        .and(joined)
        .and_then(|string| call.push(string))
}

/// Returns a new string of the strings `values` holds, with the string `separator` between each
/// two, after counting a work unit for each of its bytes and making room for it, or raises the
/// error of [`join`] for a value that isn't a string, before any is joined.
fn joined(call: &mut NativeCall<'_>, separator: Handle, values: &[Value]) -> Result<Value, Error> {
    let strings = values.iter().filter_map(string_in);
    let other = (0..)
        .zip(values)
        .find(|(_, value)| string_in(value).is_none());
    if let Some((i, other)) = other {
        let message = format!(
            "sequence item {i}: expected string instance, {} found",
            other.type_name()
        );
        return Err(raise(call, message.as_bytes()));
    }
    let heap = call.heap();
    let gaps = wide(values.len().saturating_sub(1));
    let total = strings
        .clone()
        .map(|string| wide(text(heap, string).len()))
        .fold(
            wide(text(heap, separator).len()).saturating_mul(gaps),
            u64::saturating_add,
        );
    let mut out = long_buffer(call, total)?;
    let heap = call.heap();
    for (i, string) in strings.enumerate() {
        if i > 0 {
            out.extend_from_slice(text(heap, separator));
        }
        out.extend_from_slice(text(heap, string));
    }
    heap.create_string_from(out)
}

/// Returns the handle of `value` when it is a string.
pub(crate) const fn string_in(value: &Value) -> Option<Handle> {
    match value {
        Value::String(handle) => Some(*handle),
        _ => None,
    }
}

/// Returns `len`, a length of something in memory, as a `u64`, which holds it on every target.
pub(crate) fn wide(len: usize) -> u64 {
    u64::try_from(len).unwrap_or(u64::MAX)
}

/// Returns an empty buffer for `len` bytes about to be made, after counting a work unit for each
/// and making room for them under the memory limit, so that the work stops at either limit before
/// it starts (ADR-0060).
pub(crate) fn buffer(call: &mut NativeCall<'_>, len: usize) -> Result<Vec<u8>, Error> {
    long_buffer(call, wide(len))
}

/// Returns an empty buffer as [`buffer`] does, for a length that a script chooses, which can be
/// more than a `usize` of 32 bits holds.
fn long_buffer(call: &mut NativeCall<'_>, len: u64) -> Result<Vec<u8>, Error> {
    let heap = call.heap();
    let mut buffer = Vec::new();
    heap.spend_units(len)
        .and_then(|()| long_len(heap, &buffer, len, 1))
        .and_then(|len| heap.reserve_exact(&mut buffer, len, 1))
        .map(|()| buffer)
}

/// Returns `more`, the elements of `each` bytes about to be added to `buffer`, as the `usize` that
/// [`Heap::reserve`] takes. A script can choose more of them than a `usize` of 32 bits holds, as in
/// a browser. The largest `usize`, for which no memory there has room, then stands for the number,
/// once the memory limit has checked the whole of it. So the script gets the same error on every
/// target.
///
/// # Errors
///
/// Returns [`Error::MemoryLimit`] when a number of more than 32 bits would pass the memory limit.
pub(crate) fn long_len<T>(
    heap: &mut Heap,
    buffer: &[T],
    more: u64,
    each: u64,
) -> Result<usize, Error> {
    if more > u64::from(u32::MAX) {
        let needed = wide(buffer.len()).saturating_add(more);
        heap.make_room(needed.saturating_mul(each))?;
    }
    Ok(usize::try_from(more).unwrap_or(usize::MAX))
}

/// Pushes a new string of `bytes` as a result.
pub(crate) fn push_bytes(call: &mut NativeCall<'_>, bytes: &[u8]) -> Result<(), Error> {
    call.heap()
        .create_string(bytes)
        .and_then(|string| call.push(string))
}

/// Pushes a new string of the bytes in `buffer` as a result. A long string takes the buffer over,
/// so that no second copy of the bytes is made (ADR-0109).
pub(crate) fn push_buffer(call: &mut NativeCall<'_>, buffer: Vec<u8>) -> Result<(), Error> {
    call.heap()
        .create_string_from(buffer)
        .and_then(|string| call.push(string))
}

/// Pushes a new string of the bytes of the string `handle`, in `range`, each changed by `change`,
/// counting a work unit for each.
fn push_changed(
    call: &mut NativeCall<'_>,
    handle: Handle,
    range: Range<usize>,
    change: impl Fn(&[u8], &mut Vec<u8>),
) -> Result<(), Error> {
    let mut buffer = buffer(call, range.len())?;
    change(
        text(call.heap(), handle).get(range).unwrap_or_default(),
        &mut buffer,
    );
    push_buffer(call, buffer)
}

/// `string.byte(s [, i [, j]])`: returns the bytes of `s` at positions i to j − 1, as integers. i
/// is 0 by default, and j is i + 1, or `#s` when i is -1, so that a lone i names one byte at either
/// end.
fn byte(call: &mut NativeCall<'_>) -> Result<(), Error> {
    let string = check_string(call, 1)?;
    let i = opt_integer(call, 2, 0)?;
    let len = text(call.heap(), string).len();
    let after = if i == -1 {
        i64::try_from(len).unwrap_or(i64::MAX)
    } else {
        i.saturating_add(1)
    };
    let j = opt_integer(call, 3, after)?;
    let range = clamp(i, len)..clamp(j, len);
    let mut bytes = buffer(call, range.len())?;
    bytes.extend_from_slice(text(call.heap(), string).get(range).unwrap_or_default());
    let pushed = bytes
        .into_iter()
        .try_for_each(|byte| call.push(Value::Integer(i64::from(byte))));
    match pushed {
        Err(Error::StackOverflow) => Err(raise(call, b"stack overflow (string slice too long)")),
        other => other,
    }
}

/// `string.char(...)`: returns the string of its arguments, each an integer from 0 to 255.
fn char_of(call: &mut NativeCall<'_>) -> Result<(), Error> {
    let count = call.arguments().len();
    let mut bytes = Vec::new();
    call.heap().reserve_exact(&mut bytes, count, 1)?;
    for n in 1..=count {
        let code = check_integer(call, n)?;
        let byte =
            u8::try_from(code).map_err(|_| argument_error(call, n, b"value out of range"))?;
        bytes.push(byte);
    }
    call.heap().spend(count)?;
    push_buffer(call, bytes)
}

/// `string.len(s)`: returns the number of bytes in `s`.
fn len(call: &mut NativeCall<'_>) -> Result<(), Error> {
    let string = check_string(call, 1)?;
    let len = text(call.heap(), string).len();
    call.push(integer(len))
}

/// `string.lower(s)`: returns `s` with each uppercase ASCII letter made lowercase.
fn lower(call: &mut NativeCall<'_>) -> Result<(), Error> {
    let string = check_string(call, 1)?;
    let len = text(call.heap(), string).len();
    push_changed(call, string, 0..len, |bytes, buffer| {
        buffer.extend(bytes.iter().map(u8::to_ascii_lowercase));
    })
}

/// `string.upper(s)`: returns `s` with each lowercase ASCII letter made uppercase.
fn upper(call: &mut NativeCall<'_>) -> Result<(), Error> {
    let string = check_string(call, 1)?;
    let len = text(call.heap(), string).len();
    push_changed(call, string, 0..len, |bytes, buffer| {
        buffer.extend(bytes.iter().map(u8::to_ascii_uppercase));
    })
}

/// `string.reverse(s)`: returns the bytes of `s` in reverse order.
fn reverse(call: &mut NativeCall<'_>) -> Result<(), Error> {
    let string = check_string(call, 1)?;
    let len = text(call.heap(), string).len();
    push_changed(call, string, 0..len, |bytes, buffer| {
        buffer.extend(bytes.iter().rev());
    })
}

/// `string.sub(s, i [, j])`: returns the bytes of `s` at positions i to j − 1, as Python's
/// `s[i:j]` does; j is `#s` by default.
fn sub(call: &mut NativeCall<'_>) -> Result<(), Error> {
    let string = check_string(call, 1)?;
    let i = check_integer(call, 2)?;
    let len = text(call.heap(), string).len();
    let j = opt_integer(call, 3, i64::try_from(len).unwrap_or(i64::MAX))?;
    push_changed(
        call,
        string,
        clamp(i, len)..clamp(j, len),
        |bytes, buffer| {
            buffer.extend_from_slice(bytes);
        },
    )
}

/// `string.rep(s, n [, sep])`: returns `n` copies of `s` with `sep` between them, or the empty
/// string when `n` is 0 or less, and raises `resulting string too large` when the result would
/// be longer than the largest integer, as PUC-Rio does.
fn rep(call: &mut NativeCall<'_>) -> Result<(), Error> {
    let string = check_string(call, 1)?;
    let n = check_integer(call, 2)?;
    let separator = opt_string(call, 3)?;
    let heap: &Heap = call.heap();
    let (len, sep_len) = (
        text(heap, string).len(),
        separator.map_or(0, |separator| text(heap, separator).len()),
    );
    if n <= 0 || len + sep_len == 0 {
        return push_bytes(call, b"");
    }
    let total =
        repeated_len(len, sep_len, n).ok_or_else(|| raise(call, b"resulting string too large"))?;
    let mut buffer = long_buffer(call, total)?;
    let heap: &Heap = call.heap();
    let (string, separator) = (
        text(heap, string),
        separator.map_or(&[][..], |separator| text(heap, separator)),
    );
    buffer.extend_from_slice(string);
    for _ in 1..n {
        buffer.extend_from_slice(separator);
        buffer.extend_from_slice(string);
    }
    push_buffer(call, buffer)
}

/// Returns the length of `n` copies, `n` above 0, of a string of `len` bytes with a separator of
/// `sep` bytes between them, or `None` when PUC-Rio's `str_rep` refuses it: when `n` copies of the
/// string and the separator together would be longer than the largest integer.
fn repeated_len(len: usize, sep: usize, n: i64) -> Option<u64> {
    let (len, sep) = (u128::from(wide(len)), u128::from(wide(sep)));
    let whole = (len + sep) * u128::from(n.unsigned_abs());
    (whole <= MAX_SIZE)
        .then_some(whole - sep)
        .and_then(|total| u64::try_from(total).ok())
}

/// Runs `task` on a matcher of the string `pattern` in the string `subject`, whose budget is the
/// work units left, then counts the matcher's steps as work units, which stops a matcher that ran
/// out of steps at the instruction limit, and returns what `task` found, or the error of the
/// pattern that stopped it.
fn with_matcher<T>(
    call: &mut NativeCall<'_>,
    subject: Handle,
    pattern: Handle,
    task: impl FnOnce(&mut Matcher<'_>) -> Result<T, Stop>,
) -> Result<T, Error> {
    let heap: &Heap = call.heap();
    let budget = heap.work_left().unwrap_or(u64::MAX);
    let mut matcher = Matcher::new(text(heap, subject), text(heap, pattern), budget);
    let found = task(&mut matcher);
    let steps = matcher.steps();
    call.heap().spend_units(steps)?;
    found.map_err(|stop| stopped(call, stop))
}

/// Returns the error value of `stop`, PUC-Rio's message after the position of the caller.
fn stopped(call: &mut NativeCall<'_>, stop: Stop) -> Error {
    raise(call, &stop.message().unwrap_or_default())
}

/// Returns the value of `piece` of a match in the string `subject`: a new string of its bytes, or
/// its position as an integer, as a counted reference that the caller owns.
fn piece_value(call: &mut NativeCall<'_>, subject: Handle, piece: Piece) -> Result<Value, Error> {
    match piece {
        Piece::Position(at) => Ok(integer(at)),
        // The matcher's steps count the work of reading these bytes, so no more is counted here.
        Piece::Text(range) => {
            let mut bytes = Vec::new();
            call.heap()
                .reserve_exact(&mut bytes, range.len(), 1)
                .and_then(|()| {
                    bytes.extend_from_slice(
                        text(call.heap(), subject).get(range).unwrap_or_default(),
                    );
                    call.heap().create_string_from(bytes)
                })
        }
    }
}

/// Pushes the values of `pieces`, the captures of a match in the string `subject`, as results.
fn push_pieces(
    call: &mut NativeCall<'_>,
    subject: Handle,
    pieces: Result<Vec<Piece>, Stop>,
) -> Result<(), Error> {
    pieces
        .map_err(|stop| stopped(call, stop))?
        .into_iter()
        .try_for_each(|piece| piece_value(call, subject, piece).and_then(|value| call.push(value)))
}

/// What `find` and `match` return for a match.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Report {
    /// The match's start and end, then its captures, as `string.find` returns them.
    Bounds,
    /// The match's captures, or the whole match when there are none, as `string.match` returns
    /// them.
    Captures,
}

/// `string.find(s, pattern [, init [, plain]])`: returns where the first match of `pattern` in `s`
/// from `init` on starts and ends, so that `s:sub(start, stop)` is the match, and its captures; or
/// `nil`. A true `plain`, as an `if` tests it (ADR-0025), or a pattern without special bytes
/// searches for the pattern as plain text.
fn find(call: &mut NativeCall<'_>) -> Result<(), Error> {
    find_or_match(call, Report::Bounds)
}

/// `string.match(s, pattern [, init])`: returns the captures of the first match of `pattern` in `s`
/// from `init` on, or the whole match when it has none, or `nil`.
fn pattern_match(call: &mut NativeCall<'_>) -> Result<(), Error> {
    find_or_match(call, Report::Captures)
}

/// Runs `string.find` or `string.match`, as PUC-Rio's `str_find_aux` does, which `report`
/// chooses.
fn find_or_match(call: &mut NativeCall<'_>, report: Report) -> Result<(), Error> {
    let subject = check_string(call, 1)?;
    let pattern = check_string(call, 2)?;
    let init = opt_integer(call, 3, 0)?;
    let len = text(call.heap(), subject).len();
    let Some(from) = search_start(init, len) else {
        return call.push(Value::Nil);
    };
    let asked = report == Report::Bounds && call.truth(value(call, 4))?;
    push_match(call, subject, pattern, from, report, asked)
}

/// Pushes what `report` asks of the first match of `pattern` in the string `subject` from `from`
/// on, for which a pattern is plain text when `asked` says so. It is a function of its own so that
/// the matcher isn't on the native stack while a `__bool` runs.
#[inline(never)]
fn push_match(
    call: &mut NativeCall<'_>,
    subject: Handle,
    pattern: Handle,
    from: usize,
    report: Report,
    asked: bool,
) -> Result<(), Error> {
    let found = with_matcher(call, subject, pattern, |matcher| {
        if report == Report::Bounds && (asked || matcher.is_plain()?) {
            matcher.search_plain(from)
        } else {
            matcher.strip_anchor();
            matcher.search(from, None)
        }
    })?;
    match found {
        Some(found) if report == Report::Bounds => call
            .push(integer(found.start))
            .and_then(|()| call.push(integer(found.end)))
            .and_then(|()| push_pieces(call, subject, found.captures.all())),
        Some(found) => push_pieces(call, subject, found.captures.all_or_whole()),
        None => call.push(Value::Nil),
    }
}

/// `string.gmatch(s, pattern [, init])`: returns an iteration function that returns the captures of
/// each match of `pattern` in `s` from `init` on in turn, or the whole match when it has none. The
/// function keeps the subject, the pattern, where the next search starts, and where the last match
/// ended, -1 before the first, in its values (ADR-0060). A `^` in the pattern is a byte, as in
/// PUC-Rio.
fn gmatch(call: &mut NativeCall<'_>) -> Result<(), Error> {
    let subject = check_string(call, 1)?;
    let pattern = check_string(call, 2)?;
    let init = opt_integer(call, 3, 0)?;
    let len = text(call.heap(), subject).len();
    // A start past the end gives one past it, where no search tries a match.
    let from = search_start(init, len).unwrap_or(len + 1);
    let state = [
        Value::String(subject),
        Value::String(pattern),
        integer(from),
        Value::Integer(-1),
    ];
    call.heap()
        .create_native_with_upvalues(gmatch_step, &state)
        .and_then(|iterator| call.push(iterator))
}

/// The iteration function of `gmatch`: returns the captures of the next match from where the last
/// search left off whose end isn't the last match's end, as PUC-Rio's `gmatch_aux` finds it, or
/// nothing when there is none.
fn gmatch_step(call: &mut NativeCall<'_>) -> Result<(), Error> {
    let state = (
        call.upvalue(0),
        call.upvalue(1),
        call.upvalue(2),
        call.upvalue(3),
    );
    let (
        Some(Value::String(subject)),
        Some(Value::String(pattern)),
        Some(Value::Integer(from)),
        Some(Value::Integer(last)),
    ) = state
    else {
        return Ok(());
    };
    let from = usize::try_from(from).unwrap_or(usize::MAX);
    let skip = usize::try_from(last).ok();
    let found = with_matcher(call, subject, pattern, |matcher| matcher.search(from, skip))?;
    let Some(found) = found else {
        return Ok(());
    };
    let end = integer(found.end);
    call.set_upvalue(2, end)
        .and_then(|_| call.set_upvalue(3, end))
        .and_then(|_| push_pieces(call, subject, found.captures.all_or_whole()))
}

/// What `gsub` replaces each match with.
#[derive(Clone, Copy, Debug)]
enum Replacement {
    /// A replacement string, with `%0` to `%9` for the match and its captures.
    Text(Handle),
    /// A function, called with the captures.
    Call(Value),
    /// A table, indexed by the first capture.
    Index(Value),
}

/// A piece of what `gsub` adds to its result.
#[derive(Debug, PartialEq, Eq)]
enum Part<'t> {
    /// The bytes of the subject in this range.
    Subject(Range<usize>),
    /// Bytes of the replacement string.
    Bytes(&'t [u8]),
    /// The decimal text of a position capture.
    Position(String),
    /// The string that a replacement function or table gave.
    String(Handle),
}

/// Returns the bytes of `part`, a piece of a result for a match in the string `subject`.
fn part_bytes<'a>(heap: &'a Heap, subject: Handle, part: &'a Part<'_>) -> &'a [u8] {
    match part {
        Part::Subject(range) => text(heap, subject).get(range.clone()).unwrap_or_default(),
        Part::Bytes(bytes) => bytes,
        Part::Position(digits) => digits.as_bytes(),
        Part::String(string) => text(heap, *string),
    }
}

/// Adds `parts` to `buffer`, a result for matches in the string `subject`, after counting a work
/// unit for each byte and making room for the buffer under the memory limit (ADR-0060).
fn add(
    call: &mut NativeCall<'_>,
    buffer: &mut Vec<u8>,
    subject: Handle,
    parts: &[Part<'_>],
) -> Result<(), Error> {
    let heap: &Heap = call.heap();
    let len = parts.iter().fold(0, |len: usize, part| {
        len.saturating_add(part_bytes(heap, subject, part).len())
    });
    call.heap()
        .spend(len)
        .and_then(|()| call.heap().reserve(buffer, len, 1))
        .map(|()| {
            let heap: &Heap = call.heap();
            for part in parts {
                buffer.extend_from_slice(part_bytes(heap, subject, part));
            }
        })
}

/// Returns the parts that the replacement string `template` makes for `found`, one at a time, as
/// PUC-Rio's `add_s` reads it: `%0` is the match, `%1` to `%9` its captures, a position capture
/// written as its decimal text, and `%%` a `%`; or, in place of a part, PUC-Rio's message for any
/// other byte after a `%`, a capture that doesn't exist, or one that was never closed.
///
/// Each `%` makes two parts, what is before it and what it stands for, and what is after the last
/// makes one more. They come one at a time because a list of them would take many times the
/// template's bytes (ADR-0109).
fn expand<'t>(
    template: &'t [u8],
    found: &'t Match,
) -> impl Iterator<Item = Result<Part<'t>, Vec<u8>>> {
    let mut rest = Some(template);
    let mut escape = false;
    iter::from_fn(move || {
        let text = rest?;
        if escape {
            escape = false;
            rest = Some(text.get(2..).unwrap_or_default());
            // As in C, a `%` at the end reads the string's terminator.
            return Some(escaped(text.get(1).copied().unwrap_or(0), found));
        }
        let end = text.iter().position(|&byte| byte == b'%');
        escape = end.is_some();
        rest = end.and_then(|end| text.get(end..));
        Some(Ok(Part::Bytes(
            text.get(..end.unwrap_or(text.len())).unwrap_or_default(),
        )))
    })
}

/// Returns the part that a `%` and `byte` after it make for `found`, or the message of [`expand`]'s
/// error.
fn escaped<'t>(byte: u8, found: &Match) -> Result<Part<'t>, Vec<u8>> {
    match byte {
        b'%' => Ok(Part::Bytes(b"%")),
        b'0' => Ok(Part::Subject(found.start..found.end)),
        digit @ b'1'..=b'9' => match found.captures.get(usize::from(digit - b'1')) {
            Ok(Piece::Text(range)) => Ok(Part::Subject(range)),
            Ok(Piece::Position(at)) => Ok(Part::Position(at.to_string())),
            Err(stop) => Err(stop.message().unwrap_or_default()),
        },
        _ => Err(b"invalid use of '%' in replacement string".to_vec()),
    }
}

/// Adds to `buffer` the bytes of the string `subject` in `before`, and what the replacement string
/// `template` makes for `found`, after counting a work unit for each byte and each `%` and making
/// room for the buffer under the memory limit.
fn add_template(
    call: &mut NativeCall<'_>,
    buffer: &mut Vec<u8>,
    subject: Handle,
    before: Range<usize>,
    template: Handle,
    found: &Match,
) -> Result<(), Error> {
    let heap: &Heap = call.heap();
    let measured =
        expand(text(heap, template), found).try_fold((0_u64, 0), |(len, parts), part| {
            part.map(|part| {
                let more = wide(part_bytes(heap, subject, &part).len());
                (len.saturating_add(more), parts + 1)
            })
        });
    let (len, parts): (_, usize) = measured.map_err(|message| raise(call, &message))?;
    // The two parts of a `%` may both be empty, so their bytes may count nothing for it.
    call.heap()
        .spend(parts / 2)
        .and_then(|()| add(call, buffer, subject, &[Part::Subject(before)]))
        .and_then(|()| format::long_room(call, buffer, len))
        .map(|()| {
            let heap: &Heap = call.heap();
            // The first pass found no error in the template.
            for part in expand(text(heap, template), found).flatten() {
                buffer.extend_from_slice(part_bytes(heap, subject, &part));
            }
        })
}

/// `string.gsub(s, pattern, replacement [, n])`: returns a copy of `s` with each match of
/// `pattern`, or the first `n`, replaced, and the number of matches, as PUC-Rio's `str_gsub` does.
/// A replacement string's `%0` to `%9` name the match and its captures; a function is called with
/// the captures, and a table indexed by the first, and their `nil` or `false` keeps the match. A
/// number, as the replacement or from a function or table, raises an error, because no string
/// function converts a number to a string (ADR-0060).
fn gsub(call: &mut NativeCall<'_>) -> Result<(), Error> {
    let subject = check_string(call, 1)?;
    let pattern = check_string(call, 2)?;
    let len = text(call.heap(), subject).len();
    let most = opt_integer(
        call,
        4,
        i64::try_from(len).unwrap_or(i64::MAX).saturating_add(1),
    )?;
    let replacement = match value(call, 3) {
        Value::String(template) => {
            spend_bytes(call, template)?;
            Replacement::Text(template)
        }
        function @ (Value::Function(_) | Value::Native(_)) => Replacement::Call(function),
        table @ Value::Table(_) => Replacement::Index(table),
        _ => return Err(type_error(call, 3, "string/function/table")),
    };
    let anchored = text(call.heap(), pattern).first() == Some(&b'^');
    let mut buffer = Vec::new();
    let (mut src, mut last, mut count, mut changed) = (0, None, 0, false);
    while count < most {
        let Some(found) = next_match(call, subject, pattern, src, last)? else {
            break;
        };
        count += 1;
        changed |= replace(call, &mut buffer, subject, replacement, src, &found)?;
        (src, last) = (found.end, Some(found.end));
        if anchored {
            break;
        }
    }
    let replaced = if changed {
        add(call, &mut buffer, subject, &[Part::Subject(src..len)])
            .and_then(|()| push_buffer(call, buffer))
    } else {
        push_copy(call, Value::String(subject))
    };
    replaced.and_then(|()| call.push(Value::Integer(count)))
}

/// Returns the next match of `pattern` in the string `subject` from `src` on that doesn't end at
/// `last`, the end of the match before. It is a function of its own so that the matcher isn't on
/// the native stack while a replacement function runs.
#[inline(never)]
fn next_match(
    call: &mut NativeCall<'_>,
    subject: Handle,
    pattern: Handle,
    src: usize,
    last: Option<usize>,
) -> Result<Option<Match>, Error> {
    with_matcher(call, subject, pattern, |matcher| {
        matcher.strip_anchor();
        matcher.search(src, last)
    })
}

/// Adds to `buffer` the subject's bytes from `src` to the start of `found`, and what `replacement`
/// makes of `found`, and returns whether that changed the match, as PUC-Rio's `add_value` does. Each
/// `%` of a replacement string counts a work unit, on top of the bytes it adds. The buffer is held
/// while a function, or a table's `__index`, runs (ADR-0109).
#[inline(never)]
fn replace(
    call: &mut NativeCall<'_>,
    buffer: &mut Vec<u8>,
    subject: Handle,
    replacement: Replacement,
    src: usize,
    found: &Match,
) -> Result<bool, Error> {
    let held = buffer.capacity();
    let value = match replacement {
        Replacement::Text(template) => {
            let before = src..found.start;
            return add_template(call, buffer, subject, before, template, found).map(|()| true);
        }
        Replacement::Call(function) => call.holding(held, 1, |call| {
            call_replacement(call, subject, function, found)
        }),
        Replacement::Index(table) => call.holding(held, 1, |call| {
            index_replacement(call, subject, table, found)
        }),
    };
    value.and_then(|value| add_value(call, buffer, subject, src, found, value))
}

/// Adds to `buffer` the subject's bytes from `src` to the start of `found`, and `value`, what a
/// function or a table gave for `found`, or the match itself for `nil` or `false`, as [`replace`]
/// describes. It takes over `value`, a counted reference.
#[inline(never)]
fn add_value(
    call: &mut NativeCall<'_>,
    buffer: &mut Vec<u8>,
    subject: Handle,
    src: usize,
    found: &Match,
    value: Value,
) -> Result<bool, Error> {
    let whole = found.start..found.end;
    let before = Part::Subject(src..found.start);
    match value {
        Value::Nil | Value::Boolean(false) => {
            add(call, buffer, subject, &[before, Part::Subject(whole)]).map(|()| false)
        }
        Value::String(string) => {
            let added = add(call, buffer, subject, &[before, Part::String(string)]);
            call.heap().release(value).and(added).map(|()| true)
        }
        other => {
            let message = format!("invalid replacement value (a {})", other.type_name());
            call.heap()
                .release(other)
                .and(Err(raise(call, message.as_bytes())))
        }
    }
}

/// Returns the first result of `function` called with the captures of `found`, a match in the
/// string `subject`, as a counted reference that the caller owns.
fn call_replacement(
    call: &mut NativeCall<'_>,
    subject: Handle,
    function: Value,
    found: &Match,
) -> Result<Value, Error> {
    let mut arguments = Vec::new();
    let results = capture_values(call, subject, found, &mut arguments)
        .and_then(|()| call.call(function, &arguments));
    take_first(call, arguments, results)
}

/// Adds to `arguments` the value of each capture of `found`, a match in the string `subject`, or of
/// the whole match when there are none, each a counted reference that the caller owns.
#[inline(never)]
fn capture_values(
    call: &mut NativeCall<'_>,
    subject: Handle,
    found: &Match,
    arguments: &mut Vec<Value>,
) -> Result<(), Error> {
    found
        .captures
        .all_or_whole()
        .map_err(|stop| stopped(call, stop))?
        .into_iter()
        .try_for_each(|piece| {
            piece_value(call, subject, piece).map(|argument| arguments.push(argument))
        })
}

/// Releases the `arguments` of a call that ended with `results`, and returns its first result.
#[inline(never)]
fn take_first(
    call: &mut NativeCall<'_>,
    arguments: Vec<Value>,
    results: Result<Vec<Value>, Error>,
) -> Result<Value, Error> {
    let released = arguments
        .into_iter()
        .try_for_each(|argument| call.heap().release(argument));
    released
        .and(results)
        .and_then(|results| first(call, results))
}

/// Returns `table[k]`, where k is the first capture of `found`, a match in the string `subject`,
/// as a counted reference that the caller owns.
fn index_replacement(
    call: &mut NativeCall<'_>,
    subject: Handle,
    table: Value,
    found: &Match,
) -> Result<Value, Error> {
    let piece = found.captures.get(0).map_err(|stop| stopped(call, stop))?;
    piece_value(call, subject, piece).and_then(|key| {
        let value = call.index(table, key);
        call.heap().release(key).and(value)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clamp_places_positions_as_python_s_slices_do() {
        assert_eq!(clamp(0, 5), 0);
        assert_eq!(clamp(3, 5), 3);
        assert_eq!(clamp(5, 5), 5);
        assert_eq!(clamp(6, 5), 5);
        assert_eq!(clamp(i64::MAX, 5), 5);
        assert_eq!(clamp(-1, 5), 4);
        assert_eq!(clamp(-5, 5), 0);
        assert_eq!(clamp(-6, 5), 0);
        assert_eq!(clamp(i64::MIN, 5), 0);
        assert_eq!(clamp(-1, 0), 0);
    }

    #[test]
    fn a_search_starts_at_its_init_or_finds_nothing_past_the_end() {
        assert_eq!(search_start(0, 3), Some(0));
        assert_eq!(search_start(3, 3), Some(3));
        assert_eq!(search_start(4, 3), None);
        assert_eq!(search_start(-1, 3), Some(2));
        assert_eq!(search_start(i64::MIN, 3), Some(0));
        assert_eq!(search_start(i64::MAX, 3), None);
    }

    #[test]
    fn a_repetition_longer_than_the_largest_integer_is_refused() {
        assert_eq!(repeated_len(3, 0, 4), Some(12));
        assert_eq!(repeated_len(3, 2, 4), Some(18));
        assert_eq!(repeated_len(0, 2, 4), Some(6));
        assert_eq!(
            repeated_len(1, 0, i64::MAX),
            Some(9_223_372_036_854_775_807)
        );
        assert_eq!(repeated_len(2, 0, i64::MAX), None);
        assert_eq!(
            repeated_len(1, 1, i64::MAX / 2),
            Some(9_223_372_036_854_775_805)
        );
        assert_eq!(repeated_len(1, 1, i64::MAX / 2 + 1), None);
    }

    #[test]
    fn a_replacement_string_expands_its_escapes() {
        let mut matcher = Matcher::new(b"key=value", b"(%w+)=()(%w+)", u64::MAX);
        let found = matcher
            .search(0, None)
            .ok()
            .flatten()
            .expect("the pattern matches the whole subject");
        assert_eq!((found.start, found.end), (0, 9));
        let expanded = |template| expand(template, &found).collect::<Result<Vec<_>, _>>();
        // "value: key at 4 (key=value) 100%", in the pieces `gsub` adds.
        assert_eq!(
            expanded(b"%3: %1 at %2 (%0) 100%%"),
            Ok(vec![
                Part::Bytes(b""),
                Part::Subject(4..9),
                Part::Bytes(b": "),
                Part::Subject(0..3),
                Part::Bytes(b" at "),
                Part::Position("4".to_owned()),
                Part::Bytes(b" ("),
                Part::Subject(0..9),
                Part::Bytes(b") 100"),
                Part::Bytes(b"%"),
                Part::Bytes(b""),
            ])
        );
        assert_eq!(expanded(b"plain"), Ok(vec![Part::Bytes(b"plain")]));
        let error = |text: &str| Err(text.as_bytes().to_vec());
        assert_eq!(expanded(b"%4"), error("invalid capture index %4"));
        assert_eq!(
            expanded(b"%x"),
            error("invalid use of '%' in replacement string")
        );
        assert_eq!(
            expanded(b"50%"),
            error("invalid use of '%' in replacement string")
        );
    }

    #[test]
    fn a_gmatch_iterator_without_its_values_returns_nothing() {
        // Only `gmatch` makes the iterator with its four values, but a host can make one without.
        let mut vm = Vm::with_seed(0).expect("a state");
        let bare = vm
            .heap_mut()
            .create_native(gmatch_step)
            .expect("a function");
        assert_eq!(vm.call(bare, &[]), Ok(Vec::new()));
        let wrong = vm
            .heap_mut()
            .create_native_with_upvalues(gmatch_step, &[Value::Nil; 4])
            .expect("a function");
        assert_eq!(vm.call(wrong, &[]), Ok(Vec::new()));
    }
}
