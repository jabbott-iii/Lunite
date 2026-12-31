//! What the API copies out of a state for the host: the bytes of strings, handles, and the items of
//! Rust's collections. It is a module of its own because a script decides how many copies there are
//! and how long, such as those of a list that holds one long string many times, so each needs room
//! under the memory limit beside what the state holds (ADR-0109: the memory limit bounds the
//! process), and each counts its work (ADR-0107: one work unit for each 64 bytes in the VM).

use std::cell::Cell;
use std::rc::Rc;
use std::vec::IntoIter;

use lunite_vm::{Arenas, Heap};

use crate::error::Fault;
use crate::state::{Access, Shared, State, within};
use crate::{Error, ErrorKind, Value};

/// The bytes that an item of a Rust collection counts when its type takes at most [`SMALL_TYPE`]
/// bytes, as every type of this crate but a map or a set does: what a value counts in a list. The
/// count is the same on every target, though the sizes of the types aren't.
pub(crate) const ITEM: u64 = 16;

/// The most bytes that a type takes whose items count [`ITEM`] bytes each. An item of a larger type
/// counts the type's own size, which the host decides.
const SMALL_TYPE: u64 = 32;

/// The bytes that a handle counts, which holds a counted reference that its clones share: what one
/// takes on a 64-bit target.
const HANDLE: u64 = 48;

/// The bytes that the copies of one conversion take before they need room under the memory limit,
/// as a buffer of so many needs none ([`Heap::reserve`]).
const FREE: u64 = 1_024;

/// The bytes that the system is asked for at once before the handles of a conversion take them one
/// by one, since none of them can say that the system refused it.
const STEP: u64 = 65_536;

/// The bytes of a string that the API copies out of a state for each work unit it counts, as many
/// as the VM copies for one (ADR-0107).
const UNIT_BYTES: usize = 64;

/// What a conversion in progress has copied, those inside it included.
#[derive(Clone, Copy, Debug)]
struct Progress {
    /// The bytes copied so far.
    copied: u64,
    /// The bytes that handles may take before the system is asked for the next ones.
    ready: u64,
}

impl Progress {
    /// A conversion that begins.
    const START: Self = Self {
        copied: 0,
        ready: FREE,
    };
}

/// What the outermost conversion in progress has copied, which a state keeps for the ones inside
/// it, or `None` when there is none.
#[derive(Debug, Default)]
pub(crate) struct Copies(Cell<Option<Progress>>);

impl Copies {
    /// Runs `conversion` as the outermost one in progress, and then goes on with the one before it.
    pub(crate) fn converting<R>(&self, conversion: impl FnOnce() -> R) -> R {
        self.with(Some(Progress::START), conversion)
    }

    /// Runs `call`, a call of a host's function that a conversion in progress may have made, with
    /// none in progress, and then goes on with that one.
    pub(crate) fn calling<R>(&self, call: impl FnOnce() -> R) -> R {
        self.with(None, call)
    }

    /// Runs `operation` with `progress`, and then sets back what was there.
    fn with<R>(&self, progress: Option<Progress>, operation: impl FnOnce() -> R) -> R {
        let outer = self.0.replace(progress);
        let done = operation();
        self.0.set(outer);
        done
    }

    /// Returns the conversion in progress, which every caller is in.
    fn progress(&self) -> Progress {
        self.0.get().unwrap_or(Progress::START)
    }

    /// Sets `bytes` aside in `heap` for a copy, until the outermost conversion in progress ends.
    /// The first [`FREE`] bytes that it copies need no room.
    fn set_aside(&self, heap: &mut Heap, bytes: u64) -> Result<(), ErrorKind> {
        let progress = self.progress();
        let copied = progress.copied.saturating_add(bytes);
        heap.set_aside(copied.saturating_sub(FREE) - progress.copied.saturating_sub(FREE))
            .map(|()| self.0.set(Some(Progress { copied, ..progress })))
    }

    /// Sets the bytes of a handle aside in `heap`, and makes sure that the system has those of the
    /// next ones.
    fn count_handle(&self, heap: &mut Heap) -> Result<(), ErrorKind> {
        self.set_aside(heap, HANDLE).and_then(|()| {
            let progress = self.progress();
            match progress.ready.checked_sub(HANDLE) {
                Some(ready) => Ok(ready),
                None => heap.ask_in_parts(STEP).map(|()| STEP),
            }
            .map(|ready| self.0.set(Some(Progress { ready, ..progress })))
        })
    }

    /// Sets the bytes that `value`, a copy, takes on top of its place in a list aside in `heap`.
    fn count(&self, heap: &mut Heap, value: &Value) -> Result<(), ErrorKind> {
        match value {
            Value::Nil | Value::Boolean(_) | Value::Integer(_) | Value::Float(_) => Ok(()),
            Value::String(bytes) => self.set_aside(heap, charge(bytes.len(), 1)),
            Value::Table(_)
            | Value::Function(_)
            | Value::List(_)
            | Value::Tuple(_)
            | Value::Set(_)
            | Value::UserData(_)
            | Value::Thread(_) => self.count_handle(heap),
        }
    }

    /// Makes room in `items`, which is empty, for `count` items of `each` bytes, and sets it aside.
    pub(crate) fn reserve<T>(
        &self,
        heap: &mut Heap,
        items: &mut Vec<T>,
        count: usize,
        each: u64,
    ) -> Result<(), ErrorKind> {
        heap.reserve_exact(items, count, each)
            .and_then(|()| self.set_aside(heap, charge(count, each)))
    }

    /// Sets room aside in `heap` for a hash table of `count` entries, each of the type `E`, which
    /// counts twice what they do in a list, for the entries that the table leaves empty.
    pub(crate) fn hash_room<E>(&self, heap: &mut Heap, count: usize) -> Result<(), ErrorKind> {
        self.set_aside(heap, charge(count, item_bytes::<E>().saturating_mul(2)))
    }
}

/// Returns the bytes that `count` items count at `each` bytes apiece.
pub(crate) fn charge(count: usize, each: u64) -> u64 {
    u64::try_from(count).map_or(u64::MAX, |count| count.saturating_mul(each))
}

/// Returns a copy of `bytes`, once the memory limit of `heap` and the system have room for it.
pub(crate) fn copy(heap: &mut Heap, bytes: &[u8]) -> Result<Vec<u8>, ErrorKind> {
    let mut copy = Vec::new();
    heap.reserve_exact(&mut copy, bytes.len(), 1).map(|()| {
        copy.extend_from_slice(bytes);
        copy
    })
}

/// Returns the bytes that an item of the type `T` counts in a collection.
fn item_bytes<T>() -> u64 {
    match charge(size_of::<T>(), 1) {
        0..=SMALL_TYPE => ITEM,
        size => size,
    }
}

/// Runs `conversion`, which copies values out of `lua`'s state, and then gives back the room under
/// the memory limit that its copies took, since they belong to the host from then on.
///
/// A conversion inside another one, such as that of a list in a list, leaves its copies to the
/// outer one, so that the room they take adds up.
pub(crate) fn copying<S, R>(lua: &mut S, conversion: impl FnOnce(&mut S) -> R) -> R
where
    S: State + ?Sized,
{
    let (shared, access) = lua.parts();
    if shared.copies.0.get().is_some() {
        return conversion(lua);
    }
    let shared = Rc::clone(shared);
    let before = access.heap().aside();
    let converted = shared.copies.converting(|| conversion(lua));
    lua.parts().1.heap().give_back(before);
    converted
}

/// Makes room in `items`, which is empty, for `count` items of a conversion in progress in `lua`.
pub(crate) fn reserve<S, T>(lua: &mut S, items: &mut Vec<T>, count: usize) -> Result<(), Error>
where
    S: State + ?Sized,
{
    within(lua, |shared, access| {
        shared
            .copies
            .reserve(access.heap(), items, count, item_bytes::<T>())
            .map_err(Fault::Vm)
    })
}

/// The bytes of the strings that an operation copied, whose work units count all of them together.
#[derive(Debug, Default)]
struct Copied(usize);

impl Copied {
    /// Adds a string of `len` bytes, and returns the work units that it takes past those of the
    /// strings before it.
    fn add(&mut self, len: usize) -> usize {
        let before = self.0 / UNIT_BYTES;
        self.0 = self.0.saturating_add(len);
        self.0 / UNIT_BYTES - before
    }
}

/// Returns `value`, a counted reference that the caller owned, as one of the API's values, once its
/// work units are counted and its copy has room, or releases it when a limit refuses either.
fn owned<A: Access + ?Sized>(
    shared: &Rc<Shared>,
    access: &mut A,
    copied: &mut Copied,
    value: lunite_vm::Value,
) -> Result<Value, ErrorKind> {
    let len = match value {
        lunite_vm::Value::String(string) => {
            access.heap().string_bytes(string).map_or(0, <[u8]>::len)
        }
        _ => 0,
    };
    let counted = access.spend(copied.add(len));
    let heap = access.heap();
    match counted {
        Ok(()) => Value::from_owned(shared, heap, value)
            .and_then(|value| shared.copies.count(heap, &value).map(|()| value)),
        Err(limit) => heap.release(value).and(Err(limit)),
    }
}

/// Returns the `count` values that `next` gives, each a counted reference, as the API's values, as
/// [`owned`] returns each, or the first failure.
pub(crate) fn values<A: Access + ?Sized>(
    shared: &Rc<Shared>,
    access: &mut A,
    count: usize,
    mut next: impl FnMut(&mut A, usize) -> Result<lunite_vm::Value, ErrorKind>,
) -> Result<Vec<Value>, Fault> {
    let mut copied = Copied::default();
    let mut values = Vec::new();
    shared
        .copies
        .reserve(access.heap(), &mut values, count, ITEM)
        .and_then(|()| {
            (0..count).try_for_each(|at| {
                next(access, at)
                    .and_then(|value| owned(shared, access, &mut copied, value))
                    .map(|value| values.push(value))
            })
        })
        .map(|()| values)
        .map_err(Fault::Vm)
}

/// Counted references that the API took out of a state, to copy for the host one at a time. Those
/// left when it is dropped are released at the state's next operation, as a dropped handle's is.
pub(crate) struct References {
    /// The state that the references are of.
    shared: Rc<Shared>,
    /// The references left.
    values: IntoIter<lunite_vm::Value>,
}

impl References {
    /// Returns `values`, counted references that the caller owned, of the state that `shared` links
    /// to.
    pub(crate) fn new(shared: &Rc<Shared>, values: Vec<lunite_vm::Value>) -> Self {
        Self {
            shared: Rc::clone(shared),
            values: values.into_iter(),
        }
    }

    /// Returns how many references are left.
    pub(crate) fn len(&self) -> usize {
        self.values.len()
    }

    /// Returns the values of the references left, as [`values`] returns them.
    pub(crate) fn copies<A: Access + ?Sized>(
        mut self,
        access: &mut A,
    ) -> Result<Vec<Value>, Fault> {
        let shared = Rc::clone(&self.shared);
        values(&shared, access, self.len(), |_, _| {
            Ok(self.values.next().unwrap_or(lunite_vm::Value::Nil))
        })
    }

    /// Passes the value of each reference left to `convert`, in order, once it is copied as
    /// [`owned`] copies it, and returns the first failure. So only one copy at a time waits to be
    /// converted.
    pub(crate) fn each<S: State>(
        mut self,
        lua: &mut S,
        mut convert: impl FnMut(Value, &mut S) -> Result<(), Error>,
    ) -> Result<(), Error> {
        let mut copied = Copied::default();
        self.values.by_ref().try_for_each(|value| {
            within(lua, |shared, access| {
                owned(shared, access, &mut copied, value).map_err(Fault::Vm)
            })
            .and_then(|value| convert(value, lua))
        })
    }
}

impl Drop for References {
    fn drop(&mut self) {
        for value in self.values.by_ref() {
            self.shared.release(value);
        }
    }
}
