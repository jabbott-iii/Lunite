//! The list library (ADR-0063): the table `list`, which a call of builds a list, with Python's
//! list methods, as the [standard library spec] describes them. Positions count from 0, an
//! argument Python passes by keyword comes last by position, and each function counts a work unit
//! for each element it reads, writes, moves, or compares, before the work wherever it knows the
//! work's size first.
//!
//! `sort` is Python's: a stable merge sort that compares keys with `<`, calling `__lt`. The list
//! is empty while it sorts, as CPython empties it, and its elements go back when the sort ends,
//! sorted, or in their old order after an error; a list that something added to meanwhile raises
//! `list modified during sort`.
//!
//! [standard library spec]: https://github.com/jabbott-iii/Lunite/blob/main/docs/specs/stdlib.md#lists-tuples-and-sets

use std::mem;

use lunite_vm::{Arenas, Error, Handle, NativeCall, NativeFunction, Value, Vm};

use crate::arguments::{check_any, check_integer, opt_integer, raise, value};
use crate::base::first;
use crate::collection::{
    Names, VALUE_BYTES, built, check_list, constructor_values, length, list_of, open_collection,
    release_all, source_values,
};
use crate::sequence::{self, Kind, copy_of, find};
use crate::string::clamp;

/// The list functions, by name.
const FUNCTIONS: [(&[u8], NativeFunction); 13] = [
    (b"append", append),
    (b"extend", extend),
    (b"insert", insert),
    (b"pop", pop),
    (b"remove", remove),
    (b"clear", clear),
    (b"index", index),
    (b"count", count),
    (b"sort", sort),
    (b"reverse", reverse),
    (b"copy", copy),
    (b"slice", slice),
    (b"unpack", unpack),
];

/// The names that errors give the library's tables.
const NAMES: Names = Names {
    library: "list",
    callable: "getmetatable(list)",
    shared: "getmetatable([])",
};

/// The bytes that a position in a list takes at most on any target.
const POSITION_BYTES: u64 = 8;

/// The bytes `sort` holds for each element while it sorts, which it sets aside under the memory
/// limit first: two positions, of the order and of the merge's scratch space, and two values, a key
/// and the copy the sorted order is written from.
const SORT_BYTES: u64 = 2 * POSITION_BYTES + 2 * VALUE_BYTES;

/// Puts the list library in `vm`: the table `list`, with `append`, `extend`, `insert`, `pop`,
/// `remove`, `clear`, `index`, `count`, `sort`, `reverse`, `copy`, `slice`, and `unpack`, in the
/// table of globals and in the registry's `_LOADED`, which a call of builds a list, as `list(c)`,
/// and a metatable shared by every list whose `__index` is that table, so that `xs:append(v)`
/// calls `list.append(xs, v)` (ADR-0063).
///
/// # Errors
///
/// Returns [`Error::OutOfMemory`] when the system refuses an allocation, and [`Error::MemoryLimit`]
/// when the library would take the heap past its memory limit.
///
/// # Example
///
/// ```
/// use lunite_stdlib::{open_base, open_list};
/// use lunite_vm::{Error, Value, Vm};
///
/// # fn main() -> Result<(), Error> {
/// let mut vm = Vm::with_seed(1)?;
/// open_base(&mut vm)?;
/// open_list(&mut vm)?;
/// let source = b"local xs = list((3, 1)) xs:append(2) xs:sort() return xs[0], xs:pop(), #xs";
/// let chunk = vm.load_text(source, b"=demo", None)?;
/// let expected = [1, 3, 2].map(Value::Integer);
/// assert_eq!(vm.call(chunk, &[])?, expected);
/// # Ok(())
/// # }
/// ```
pub fn open_list(vm: &mut Vm) -> Result<(), Error> {
    open_collection(vm, NAMES, &FUNCTIONS, make_list, |heap| heap.create_list(0))
}

/// `list([c])`, the `__call` of the library: returns a new list of the values of `c`, or an empty
/// one when `c` is `nil` or absent.
fn make_list(call: &mut NativeCall<'_>) -> Result<(), Error> {
    constructor_values(call, "list")
        .and_then(|values| built(call, values, |call, values| list_of(call.heap(), values)))
        .and_then(|list| call.push(list))
}

/// `list.append(xs, v)`: adds `v` at the end of `xs`.
fn append(call: &mut NativeCall<'_>) -> Result<(), Error> {
    let list = check_list(call, 1)?;
    let appended = check_any(call, 2)?;
    call.heap()
        .spend(1)
        .and_then(|()| call.heap().list_append(list, appended))
}

/// `list.extend(xs, c)`: adds the values of `c` at the end of `xs`, in order, as they were before
/// the first is added, so `xs:extend(xs)` doubles `xs`.
fn extend(call: &mut NativeCall<'_>) -> Result<(), Error> {
    let list = check_list(call, 1)?;
    let values = source_values(call, 2)?;
    let appended = values
        .iter()
        .try_for_each(|&appended| call.heap().list_append(list, appended));
    release_all(call.heap(), values).and(appended)
}

/// `list.insert(xs, i, v)`: inserts `v` before position `i`, which counts back from the end when
/// negative, at the start for an `i` before it, and at the end for one past it.
fn insert(call: &mut NativeCall<'_>) -> Result<(), Error> {
    let list = check_list(call, 1)?;
    let position = check_integer(call, 2)?;
    let inserted = check_any(call, 3)?;
    let len = length(call.heap(), list);
    let position = clamp(position, len);
    call.heap()
        .spend(len - position + 1)
        .and_then(|()| call.heap().list_insert(list, position, inserted))
}

/// `list.pop(xs [, i])`: removes and returns the element at `i`, the last by default, which counts
/// back from the end when negative; raises `pop from empty list` for an empty list and
/// `pop index out of range` for an `i` outside it.
fn pop(call: &mut NativeCall<'_>) -> Result<(), Error> {
    let list = check_list(call, 1)?;
    let position = opt_integer(call, 2, -1)?;
    let len = length(call.heap(), list);
    if len == 0 {
        return Err(raise(call, b"pop from empty list"));
    }
    let size = i64::try_from(len).unwrap_or(i64::MAX);
    let at = if position < 0 {
        position + size
    } else {
        position
    };
    let Some(at) = usize::try_from(at).ok().filter(|&at| at < len) else {
        return Err(raise(call, b"pop index out of range"));
    };
    call.heap()
        .spend(len - at)
        .and_then(|()| call.heap().list_pop(list, at))
        .and_then(|popped| call.push(popped))
}

/// `list.remove(xs, x)`: removes the first element that equals `x`, as `in` compares them, or
/// raises `list.remove(x): x not in list`. An element whose `__eq` empties the list as it finds it
/// equal leaves nothing to remove, as in CPython.
fn remove(call: &mut NativeCall<'_>) -> Result<(), Error> {
    let list = check_list(call, 1)?;
    let wanted = check_any(call, 2)?;
    let len = length(call.heap(), list);
    match find(call, list, wanted, 0, len)? {
        Some(at) => {
            let moves = length(call.heap(), list).saturating_sub(at);
            call.heap().spend(moves).and_then(|()| {
                call.heap()
                    .list_pop(list, at)
                    .map_or(Ok(()), |removed| call.heap().release(removed))
            })
        }
        None => Err(raise(call, b"list.remove(x): x not in list")),
    }
}

/// `list.clear(xs)`: removes every element.
fn clear(call: &mut NativeCall<'_>) -> Result<(), Error> {
    let list = check_list(call, 1)?;
    let len = length(call.heap(), list);
    call.heap()
        .spend(len)
        .and_then(|()| call.heap().list_clear(list))
}

/// `list.index(xs, x [, i [, j]])`.
fn index(call: &mut NativeCall<'_>) -> Result<(), Error> {
    sequence::index(call, Kind::List)
}

/// `list.count(xs, x)`.
fn count(call: &mut NativeCall<'_>) -> Result<(), Error> {
    sequence::count(call, Kind::List)
}

/// `list.reverse(xs)`: reverses the order of the elements, in place.
fn reverse(call: &mut NativeCall<'_>) -> Result<(), Error> {
    let list = check_list(call, 1)?;
    let len = length(call.heap(), list);
    call.heap()
        .spend(len)
        .and_then(|()| call.heap().list_reverse(list))
}

/// `list.copy(xs)`: returns a new list of the elements of `xs`.
fn copy(call: &mut NativeCall<'_>) -> Result<(), Error> {
    let list = check_list(call, 1)?;
    let len = length(call.heap(), list);
    copy_of(call, Kind::List, list, 0, len)
}

/// `list.slice(xs [, i [, j]])`.
fn slice(call: &mut NativeCall<'_>) -> Result<(), Error> {
    sequence::slice(call, Kind::List)
}

/// `list.unpack(xs [, i [, j]])`.
fn unpack(call: &mut NativeCall<'_>) -> Result<(), Error> {
    sequence::unpack(call, Kind::List)
}

/// `list.sort(xs [, key [, reverse]])`: sorts the elements in place, stably, by `<`, or by the
/// results of `key`, called once for each element before any is compared, and in descending order
/// when `reverse` is true, with equal elements in their old order still (ADR-0063).
fn sort(call: &mut NativeCall<'_>) -> Result<(), Error> {
    let list = check_list(call, 1)?;
    let key = value(call, 2);
    let reverse = call.truth(value(call, 3))?;
    call.heap().list_take(list).and_then(|mut values| {
        let sorted = sort_values(call, &mut values, key, reverse);
        put_back(call, list, values, sorted)
    })
}

/// Gives `list` back its `values`, whose sort ended with `sorted`, and raises an error when
/// something changed the list meanwhile.
#[inline(never)]
fn put_back(
    call: &mut NativeCall<'_>,
    list: Handle,
    values: Vec<Value>,
    sorted: Result<(), Error>,
) -> Result<(), Error> {
    call.heap().list_restore(list, values).and_then(|held| {
        // Anything added meanwhile gave the list a buffer of its own.
        let modified = held.capacity() > 0;
        release_all(call.heap(), held).and(sorted).and_then(|()| {
            if modified {
                Err(raise(call, b"list modified during sort"))
            } else {
                Ok(())
            }
        })
    })
}

/// Sorts `values` as [`sort`] does, or leaves them in their order after an error. Its buffers are
/// held to the end, because `key` and `__lt` run script code (ADR-0109).
fn sort_values(
    call: &mut NativeCall<'_>,
    values: &mut [Value],
    key: Value,
    reverse: bool,
) -> Result<(), Error> {
    let len = values.len();
    call.holding(len, SORT_BYTES, |call| {
        call.heap()
            .spend(len)
            .and_then(|()| Buffers::new(len))
            .and_then(|mut buffers| sort_in(call, values, key, reverse, &mut buffers))
    })
}

/// The buffers of a sort, each with room for every element.
#[derive(Default)]
struct Buffers {
    /// The key of each element.
    keys: Vec<Value>,
    /// The elements in the order they had.
    old: Vec<Value>,
    /// The positions of the elements in the order that the sort finds.
    order: Vec<usize>,
    /// The merge's scratch space.
    scratch: Vec<usize>,
}

impl Buffers {
    /// Returns empty buffers for `len` elements, or [`Error::OutOfMemory`] when the system refuses
    /// one.
    #[inline(never)]
    fn new(len: usize) -> Result<Self, Error> {
        let mut buffers = Self::default();
        buffers
            .keys
            .try_reserve_exact(len)
            .and_then(|()| buffers.old.try_reserve_exact(len))
            .and_then(|()| buffers.order.try_reserve_exact(len))
            .and_then(|()| buffers.scratch.try_reserve_exact(len))
            .map_err(Error::from)
            .map(|()| buffers)
    }
}

/// Sorts `values` as [`sort_values`] does, in `buffers`. What it calls stays out of its frame,
/// which is on the native stack while `key` and `__lt` run.
#[inline(never)]
fn sort_in(
    call: &mut NativeCall<'_>,
    values: &mut [Value],
    key: Value,
    reverse: bool,
    buffers: &mut Buffers,
) -> Result<(), Error> {
    let len = values.len();
    keys_of(call, values, key, &mut buffers.keys)?;
    if reverse {
        buffers.order.extend((0..len).rev());
    } else {
        buffers.order.extend(0..len);
    }
    buffers.scratch.resize(len, 0);
    let merged = merge_sort(
        call,
        &buffers.keys,
        &mut buffers.order,
        &mut buffers.scratch,
    );
    let released = if key == Value::Nil {
        Ok(())
    } else {
        release_all(call.heap(), mem::take(&mut buffers.keys))
    };
    merged.and(released).map(|()| {
        if reverse {
            buffers.order.reverse();
        }
        buffers.old.extend_from_slice(values);
        for (slot, &at) in values.iter_mut().zip(&buffers.order) {
            *slot = buffers.old.get(at).copied().unwrap_or_default();
        }
    })
}

/// Fills `keys`, an empty buffer, with the keys that `values` sort by: the values themselves
/// without a `key`, borrowed, or the first result of `key` called with each, which the caller owns.
#[inline(never)]
fn keys_of(
    call: &mut NativeCall<'_>,
    values: &[Value],
    key: Value,
    keys: &mut Vec<Value>,
) -> Result<(), Error> {
    if key == Value::Nil {
        keys.extend_from_slice(values);
        return Ok(());
    }
    for &value in values {
        match call
            .call(key, &[value])
            .and_then(|results| first(call, results))
        {
            Ok(sorted_by) => keys.push(sorted_by),
            Err(error) => return release_all(call.heap(), mem::take(keys)).and(Err(error)),
        }
    }
    Ok(())
}

/// Sorts `order`, positions in `keys`, by the keys at them, stably, with a merge sort that merges
/// runs of 1, 2, 4, and so on into `scratch`, which is as long.
#[inline(never)]
fn merge_sort(
    call: &mut NativeCall<'_>,
    keys: &[Value],
    order: &mut Vec<usize>,
    scratch: &mut Vec<usize>,
) -> Result<(), Error> {
    let len = order.len();
    let mut width = 1;
    while width < len {
        let mut start = 0;
        while start < len {
            let middle = start.saturating_add(width).min(len);
            let end = middle.saturating_add(width).min(len);
            let (left, right) = order.split_at(middle);
            let runs = (
                left.get(start..).unwrap_or_default(),
                right.get(..end - middle).unwrap_or_default(),
            );
            let out = scratch.get_mut(start..end).unwrap_or_default();
            merge(call, keys, runs, out)?;
            start = end;
        }
        std::mem::swap(order, scratch);
        width = width.saturating_mul(2);
    }
    Ok(())
}

/// Merges the sorted runs `left` and `right` into `out`, taking from `right` only an element whose
/// key is less than the key of the next of `left`, so that equal keys keep their order.
fn merge(
    call: &mut NativeCall<'_>,
    keys: &[Value],
    (left, right): (&[usize], &[usize]),
    out: &mut [usize],
) -> Result<(), Error> {
    let (mut i, mut j) = (0, 0);
    for slot in out {
        let from_right = match (left.get(i), right.get(j)) {
            (Some(&a), Some(&b)) => less(call, keys, b, a)?,
            (Some(_), None) => false,
            (None, _) => true,
        };
        let (run, at) = if from_right {
            (right, &mut j)
        } else {
            (left, &mut i)
        };
        *slot = run.get(*at).copied().unwrap_or_default();
        *at += 1;
    }
    Ok(())
}

/// Returns whether the key at `a` is less than the key at `b`, as `<` finds it, after counting a
/// work unit.
fn less(call: &mut NativeCall<'_>, keys: &[Value], a: usize, b: usize) -> Result<bool, Error> {
    let key = |at: usize| keys.get(at).copied().unwrap_or_default();
    call.heap()
        .spend(1)
        .and_then(|()| call.less_than(key(a), key(b)))
}
