//! The loop collector: the candidates that decrements record, the trial deletion that finds the
//! objects only loops keep alive, the ephemeron rule, the removal of dead entries from weak tables,
//! the schedule by allocation count, and the collection log. It is a module of its own because it
//! looks at every kind of object that can be in a loop at once, and its rules come from the memory
//! spec's "The loop collector" rather than from any one kind of object.
//!
//! A collection follows the synchronous cycle collection of Bacon and Rajan's "Concurrent Cycle
//! Collection in Reference Counted Systems" (2001), with its trial counts in a table of its own, so
//! the real counts never change while it looks. Each object it visits names its entry in that
//! table through its slot's collector field, which outside a collection says only whether the
//! object is in the list of candidates.
//!
//! What a collection allocates comes on top of the memory limit, because one runs when the limit is
//! reached, so it needs little: the table takes 24 bytes for each object, never more than for every
//! live one, and it is also the queue of the objects whose references wait to be followed. The
//! collector reads the references where the objects hold them, and never copies them
//! (ADR-0109: a process stays within a multiple of its state's memory limit).

use std::cmp::Reverse;
use std::fmt;
use std::mem;
use std::num::NonZeroU32;

use crate::arena::{IDENTIFIED, Left};
use crate::collection::Sequence;
use crate::error::{keep_first, unless_refused};
use crate::function::{Cell, Closure, Native};
use crate::meta::Marked;
use crate::meter;
use crate::table::{Table, gather};
use crate::userdata::Userdata;
use crate::vm::Thread;
use crate::{Arenas, Error, Handle, Heap, Value};

/// The bytes each entry of the list of candidates counts: a [`Collectable`] takes 12, and the
/// charge is a value's 16 (ADR-0049: the collector's lists are counted).
const CANDIDATE_CHARGE: u64 = 16;

/// The bytes each entry of the list of weak tables counts: a [`Handle`].
const WEAK_CHARGE: u64 = 8;

/// The most entries the list of candidates or the list of weak tables holds.
const MAX_ENTRIES: usize = u32::MAX as usize;

/// The bytes allocated since the last collection that pay for one work unit of the next
/// (ADR-0107). A scheduled collection comes once a state has allocated as many bytes as the last
/// one left in use, at the `pause` a state starts with, so it visits at most twice what was
/// allocated: at most one object for each 16 bytes, since the smallest object a script makes, a
/// cell, counts 40. So the call that a scheduled collection falls in doesn't pay for it.
const PAID_BYTES: u64 = 16;

/// The collector field of an object that is neither a candidate nor visited.
const UNLISTED: u32 = 0;

/// The collector field of an object in the list of candidates.
const CANDIDATE: u32 = 1;

/// The collector field of the object at entry 0 of a collection's table: each entry's position
/// plus this.
const FIRST_ENTRY: u32 = 2;

/// The collector field of an object that the running collection frees. It is past the field of
/// every entry, and below the bit that says an object has an ID.
const GARBAGE: u32 = IDENTIFIED - 1;

/// The most entries that a collection's table grows past at once from nothing, so that a collection
/// of a few objects doesn't grow it at each.
const FIRST_ENTRIES: usize = 32;

/// The value of each parameter of [`CollectorParam`] in a new heap, in its order: those PUC-Rio Lua
/// 5.5.1 starts with, apart from `pause`, which is Lunite's, and `stepsize`, which is 200
/// tables of Lunite's charge where PUC-Rio's is 200 of its own `Table`, whose size depends on
/// the target.
const PARAMS: [u32; 6] = [20, 50, 70, 100, 200, 200 * 104];

/// An object of a kind that can be in a loop: a table, a list, a tuple, a set, a Lua function, a
/// native function, the cell of a captured local, a userdata, or a thread. The loop collector looks
/// only at these;
/// strings and prototypes refer to nothing that refers back to them, so they are never in a loop.
///
/// Its text, which the collection log writes, is the kind and the handle's slot and generation,
/// such as `table 3.0`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Collectable {
    /// A table.
    Table(Handle),
    /// A list.
    List(Handle),
    /// A tuple, which can't change but can hold a list that holds it.
    Tuple(Handle),
    /// A set.
    Set(Handle),
    /// A Lua function.
    Function(Handle),
    /// A native function.
    Native(Handle),
    /// The cell of a local that a closure captured.
    Cell(Handle),
    /// A userdata, which refers to its metatable and its user values.
    Userdata(Handle),
    /// A thread: a coroutine, which refers to the values of its stack, and which each cell open on
    /// one of its locals refers to.
    Thread(Handle),
}

impl Collectable {
    /// Returns the object `value` names, if it is of a kind that can be in a loop.
    pub(crate) const fn of(value: Value) -> Option<Self> {
        match value {
            Value::Table(handle) => Some(Self::Table(handle)),
            Value::List(handle) => Some(Self::List(handle)),
            Value::Tuple(handle) => Some(Self::Tuple(handle)),
            Value::Set(handle) => Some(Self::Set(handle)),
            Value::Function(handle) => Some(Self::Function(handle)),
            Value::Native(handle) => Some(Self::Native(handle)),
            Value::Userdata(handle) => Some(Self::Userdata(handle)),
            Value::Thread(handle) => Some(Self::Thread(handle)),
            Value::Nil
            | Value::Boolean(_)
            | Value::Integer(_)
            | Value::Float(_)
            | Value::String(_)
            | Value::Unassigned => None,
        }
    }

    /// Returns the name of the object's kind, the position of its arena in the memory spec's table
    /// of arenas, and its handle. Lists and tuples share an arena.
    const fn kind(self) -> (&'static str, u8, Handle) {
        match self {
            Self::Table(handle) => ("table", 0, handle),
            Self::List(handle) => ("list", 1, handle),
            Self::Tuple(handle) => ("tuple", 1, handle),
            Self::Set(handle) => ("set", 2, handle),
            Self::Function(handle) => ("function", 3, handle),
            Self::Native(handle) => ("native", 4, handle),
            Self::Cell(handle) => ("cell", 5, handle),
            Self::Userdata(handle) => ("userdata", 6, handle),
            Self::Thread(handle) => ("thread", 7, handle),
        }
    }

    /// Returns the position of the object's arena in the memory spec's table of arenas, and its slot
    /// and generation, by which the collector sorts the objects it frees.
    const fn order(self) -> (u8, u32, u32) {
        let (_, arena, handle) = self.kind();
        (arena, handle.index(), handle.generation())
    }
}

impl fmt::Display for Collectable {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let (name, _, handle) = self.kind();
        write!(f, "{name} {}.{}", handle.index(), handle.generation())
    }
}

/// What one loop collection did, as the collection log records it: where it ran, the bytes the
/// heap counted before and after it, and the objects it freed, in the order it freed them.
///
/// Its text is one line, such as `instruction 152: 9400 -> 8200 bytes, freed table 12.0 table
/// 13.0`, or `freed nothing`. Two runs of a script with the same hash seed, inputs, and calls give
/// the same log on every target (the memory spec's "Determinism").
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct Collection {
    /// The number of instructions the state's interpreter had run when the collection ran.
    pub instruction: u64,
    /// The bytes the heap counted when the collection started.
    pub before: u64,
    /// The bytes the heap counted when it ended.
    pub after: u64,
    /// The objects it freed, in the order it freed them: by kind, in the order of the memory spec's
    /// table of arenas, then by slot.
    pub freed: Vec<Collectable>,
}

impl fmt::Display for Collection {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "instruction {}: {} -> {} bytes, freed",
            self.instruction, self.before, self.after
        )
        .and_then(|()| {
            if self.freed.is_empty() {
                f.write_str(" nothing")
            } else {
                self.freed
                    .iter()
                    .try_for_each(|object| write!(f, " {object}"))
            }
        })
    }
}

/// The mode `collectgarbage("incremental")` and `collectgarbage("generational")` set and report.
/// The loop collector has one way of working, so the mode is only stored (the memory spec's
/// `collectgarbage`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CollectorMode {
    /// `"incremental"`, the mode a new heap reports.
    #[default]
    Incremental,
    /// `"generational"`.
    Generational,
}

/// A parameter that `collectgarbage("param", name, value)` reads and sets, named as in Lua 5.5.
/// Only [`CollectorParam::Pause`] changes what the loop collector does; the others are stored and
/// returned (the memory spec's `collectgarbage`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CollectorParam {
    /// `"minormul"`, 20 at first.
    MinorMul,
    /// `"majorminor"`, 50 at first.
    MajorMinor,
    /// `"minormajor"`, 70 at first.
    MinorMajor,
    /// `"pause"`: a collection runs once the bytes allocated since the last one pass this percent
    /// of the bytes in use after it; 100 at first.
    Pause,
    /// `"stepmul"`, 200 at first.
    StepMul,
    /// `"stepsize"`, 20,800 at first.
    StepSize,
}

/// The loop collector's part of a heap.
#[derive(Debug)]
pub(crate) struct Collector {
    /// The candidates, in the order their decrements happened. An entry whose object was since
    /// freed stays until the list is next compacted or a collection takes it.
    candidates: Vec<Collectable>,
    /// The tables whose mode is weak, uncounted. An entry whose table was since freed stays until
    /// the list is next compacted or swept.
    weak: Vec<Handle>,
    /// Whether the schedule by allocation count runs collections: `false` after
    /// `collectgarbage("stop")`.
    automatic: bool,
    /// The mode `collectgarbage` reports.
    mode: CollectorMode,
    /// The parameters, in the order of [`CollectorParam`].
    params: [u32; 6],
    /// The meter's total of charges when the last collection ended, or when the schedule started.
    allocated: u64,
    /// The bytes in use then.
    in_use: u64,
    /// The meter's total of charges past which the schedule by allocation count calls for a
    /// collection, as [`Collector::schedule`] works it out, so that the check after each
    /// instruction is one comparison.
    due_after: u64,
    /// The number of instructions the interpreter has run.
    pub(crate) instructions: u64,
    /// The collection log, when the host asked for one.
    log: Option<Vec<Collection>>,
    /// How many objects at the front of the part of the queue of pending finalizers that isn't held
    /// have left the tables of weak values already.
    pub(crate) cleared: usize,
    /// Whether the list of candidates lacks one, so that the next collection looks at every object
    /// instead: the list couldn't grow for a decrement that left a count above 0, or the system
    /// refused the last collection the memory it needed after it had taken the list.
    overflowed: bool,
}

impl Collector {
    /// Returns the collector of a new heap, with automatic collections on and no log.
    pub(crate) const fn new() -> Self {
        Self {
            candidates: Vec::new(),
            weak: Vec::new(),
            automatic: true,
            mode: CollectorMode::Incremental,
            params: PARAMS,
            allocated: 0,
            in_use: 0,
            due_after: 0,
            instructions: 0,
            log: None,
            cleared: 0,
            overflowed: false,
        }
    }

    /// Works out when the next collection is due, after a change to anything that decides it: once
    /// the bytes allocated since the last one pass `pause` percent of the bytes in use after it, or
    /// never while automatic collections are off.
    const fn schedule(&mut self) {
        let [a, b, c, d] = self.params[CollectorParam::Pause as usize].to_le_bytes();
        let pause = u64::from_le_bytes([a, b, c, d, 0, 0, 0, 0]);
        self.due_after = if self.automatic {
            let allowed = self.in_use.saturating_mul(pause) / 100;
            self.allocated.saturating_add(allowed)
        } else {
            u64::MAX
        };
    }
}

/// How far a collection got with a visited object.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum State {
    /// Visited; garbage unless something outside reaches it.
    Visited,
    /// Something outside the visited objects reaches it.
    Survivor,
    /// Garbage, kept for a finalizer: an object marked for finalization, or one it reaches.
    Kept,
}

/// Names an entry of a collection's table, as the collector field of the entry's object does: by
/// its position plus [`FIRST_ENTRY`]. The entries are ordered as the collection visited their
/// objects.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct Marker(NonZeroU32);

impl Marker {
    /// Returns the marker of the entry at `position`, or `None` for one that no collector field can
    /// name.
    fn at(position: usize) -> Option<Self> {
        u32::try_from(position)
            .ok()
            .and_then(|position| position.checked_add(FIRST_ENTRY))
            .and_then(Self::of_field)
    }

    /// Returns the marker in the collector field `field`, if it names an entry.
    fn of_field(field: u32) -> Option<Self> {
        NonZeroU32::new(field)
            .filter(|field| (FIRST_ENTRY..GARBAGE).contains(&field.get()))
            .map(Self)
    }

    /// Returns the position of the entry.
    fn position(self) -> usize {
        usize::try_from(self.0.get() - FIRST_ENTRY).unwrap_or(usize::MAX)
    }
}

/// A visited object and its trial count.
#[derive(Clone, Copy, Debug)]
struct Entry {
    object: Collectable,
    /// The object's count, less one for each reference to it from a visited object.
    trial: u32,
    /// The entry that waits after this one in a [`Walk`].
    next: Option<Marker>,
    state: State,
    /// Whether the object was a candidate before the visit, which a look outside a collection puts
    /// back.
    candidate: bool,
}

/// What only loops keep alive, as [`Heap::find_garbage`] finds it.
struct Garbage {
    /// The objects marked for finalization, each with its mark, in the reverse of the order they
    /// were marked.
    marked: Vec<(u32, Marked)>,
    /// The entries of the objects to free, in the order to free them, whose collector fields say
    /// [`GARBAGE`]. What a marked object reaches isn't among them, because the finalizer may use
    /// it.
    entries: Vec<Entry>,
}

/// What a collection finds out: the table of the objects it visits, in the order it visited them,
/// and the ephemerons.
#[derive(Debug, Default)]
struct Analysis {
    entries: Vec<Entry>,
    /// The entries of every ephemeron table whose key and value are objects, sorted by key.
    ephemerons: Vec<Ephemeron>,
}

/// An entry of an ephemeron table whose key and value are objects. The table holds a counted
/// reference to the value, which keeps the value alive only while both the table and the key are
/// alive (§2.5.4 of the Lua 5.5 manual).
#[derive(Clone, Copy, Debug)]
struct Ephemeron {
    key: Collectable,
    table: Handle,
    value: Collectable,
}

/// A walk along references that takes each visited object it reaches from one state to another. The
/// entries whose references it has yet to follow are a list that runs through the entries
/// themselves, so it needs no memory of its own.
#[derive(Debug)]
struct Walk<'a> {
    entries: &'a mut [Entry],
    waiting: Option<Marker>,
    from: State,
    to: State,
}

impl Walk<'_> {
    /// Takes the entry that `marker` names, if any, to the new state, and has its references
    /// followed, unless it isn't in the old one.
    fn reach(&mut self, marker: Option<Marker>) {
        let found = marker.filter(|marker| self.entries[marker.position()].state == self.from);
        if let Some(marker) = found {
            let entry = &mut self.entries[marker.position()];
            entry.state = self.to;
            entry.next = self.waiting.replace(marker);
        }
    }

    /// Returns the next object whose references to follow, or `None` at the end of the walk.
    fn next(&mut self) -> Option<Collectable> {
        self.waiting.map(|marker| {
            let entry = &mut self.entries[marker.position()];
            self.waiting = entry.next.take();
            entry.object
        })
    }

    /// Returns whether the entry that `marker` names is still in the old state.
    fn is_behind(&self, marker: Marker) -> bool {
        self.entries[marker.position()].state == self.from
    }
}

/// Adds `item` to `list`, a list of a collection that never needs room for more than `most` items.
/// A full list grows to [`list_size`] first, with `try_reserve_exact`, so that a refused allocation
/// is an error instead of an abort. A collection's lists live only while it runs, so they aren't
/// counted.
fn push<T>(list: &mut Vec<T>, item: T, most: impl FnOnce() -> usize) -> Result<(), Error> {
    let len = list.len();
    let room = if len < list.capacity() {
        Ok(())
    } else {
        list.try_reserve_exact(list_size(len, most()) - len)
            .map_err(Error::from)
    };
    room.map(|()| list.push(item))
}

/// Returns the size to which a full list of `len` items grows that never needs room for more than
/// `most`: the smallest of `most`, half of it, a quarter of it, and so on, that is more than `len`
/// and than [`FIRST_ENTRIES`]. So a list at most doubles each time, and it never takes more than
/// `most` items do, not even while the system moves it to its new place, but half as much again.
fn list_size(len: usize, most: usize) -> usize {
    let mut size = most.max(len + 1);
    while size / 2 > len.max(FIRST_ENTRIES) {
        size /= 2;
    }
    size
}

/// Returns the part of `ephemerons`, which are sorted by key, whose key is `object`.
fn with_key(
    ephemerons: &[Ephemeron],
    object: Collectable,
) -> impl Iterator<Item = &Ephemeron> + use<'_> {
    let order = object.order();
    let first = ephemerons.partition_point(|entry| entry.key.order() < order);
    ephemerons[first..]
        .iter()
        .take_while(move |entry| entry.key == object)
}

/// Returns the length `list` must have room for to take one more entry. A full list first drops
/// the entries that `keep` rejects, and grows only when more than half of it is left, so that
/// compacting a list costs a constant time for each entry added.
fn room_for_one<T>(list: &mut Vec<T>, keep: impl FnMut(&T) -> bool) -> usize {
    let capacity = list.capacity();
    let full = list.len() == capacity;
    if full {
        list.retain(keep);
    }
    if full && list.len() * 2 > capacity {
        capacity + 1
    } else {
        list.len() + 1
    }
}

/// Calls `visit` with each object that `table`, a table or a set, refers to, as [`Heap::follow`]
/// does, until a call fails, and returns its error.
fn follow_entries(
    table: &Table,
    mut visit: impl FnMut(Collectable) -> Result<(), Error>,
) -> Result<(), Error> {
    let mut followed = Ok(());
    table.visit_edges(|value| {
        if followed.is_ok()
            && let Some(child) = Collectable::of(value)
        {
            keep_first(&mut followed, visit(child));
        }
    });
    followed
}

impl Heap {
    /// Runs one loop collection, unless a finalizer is running, as PUC-Rio Lua 5.5.1 runs none
    /// inside a finalizer. Returns whether it ran.
    ///
    /// A collection frees every object that only loops keep alive, by trial deletion: it visits
    /// the candidates that decrements recorded and every object they reach, subtracts the
    /// references among them from their counts, keeps whatever something outside still reaches,
    /// and frees the rest, in the order of the memory spec's table of arenas and then by slot. It
    /// needs no list of roots: every register, the host's values, and the heap's own references
    /// hold counts. Objects marked for finalization, and what they reach, are kept instead and
    /// queued for their finalizers, in the reverse of the order they were marked; a
    /// [`Vm`](crate::Vm) runs them at its next safe point. A table with weak keys and strong
    /// values is an ephemeron table: its value of an object key counts as referenced by the key,
    /// not by the table, so a value that refers back to its own key keeps neither alive. Before
    /// and after, the collection removes the dead entries of every weak table and releases what
    /// they held.
    ///
    /// The list of candidates is freed, and the schedule by allocation count starts again from
    /// the bytes in use after the collection. The finalizers that a limit held for the next
    /// collection may run again, first, at the next safe point (ADR-0059).
    ///
    /// On top of the heap's memory, a collection takes at most 24 bytes for each live object of the
    /// kinds it visits, 32 for each entry of an ephemeron table whose key and value are such
    /// objects, and 16 for each dead entry of a weak table that held a reference, all of which it
    /// gives back when it ends.
    ///
    /// Each object that the collection visits counts a work unit, and one for each 64 bytes of the
    /// references it holds, and so does each weak table each time the collection looks through it
    /// (ADR-0107). The bytes allocated since the last collection have paid for one unit each 16 of
    /// them, so only the units past those count. The instruction limit never stops a collection
    /// partway: a script that one took past it stops at its next instruction.
    ///
    /// # Errors
    ///
    /// Returns [`Error::OutOfMemory`] when the system refuses the memory that the collection itself
    /// needs. The loops it didn't free by then stay for the next one, which misses none of them.
    /// Returns [`Error::StaleHandle`] when a reference names no live object, which only a bug in
    /// Lunite makes.
    ///
    /// # Example
    ///
    /// ```
    /// use lunite_vm::{Arenas, Error, Heap, Value};
    ///
    /// # fn main() -> Result<(), Error> {
    /// let mut heap = Heap::with_seed(9);
    /// let before = heap.bytes();
    /// // A table that refers to itself keeps a count after its last other reference goes.
    /// let table = heap.create_table(0, 1)?;
    /// let key = heap.create_string(b"self")?;
    /// if let Value::Table(handle) = table {
    ///     heap.table_set(handle, key, table)?;
    /// }
    /// heap.release(key)?;
    /// heap.release(table)?;
    /// assert!(heap.bytes() > before);
    ///
    /// assert!(heap.collect()?);
    /// assert_eq!(heap.bytes(), before);
    /// # Ok(())
    /// # }
    /// ```
    pub fn collect(&mut self) -> Result<bool, Error> {
        if self.finalizing {
            return Ok(false);
        }
        let paid = self.allocated_since() / PAID_BYTES;
        self.on_credit(paid, Self::collect_loops).map(|()| true)
    }

    /// Runs one loop collection, as [`Heap::collect`] describes it. The schedule starts again even
    /// when the system refused the collection its memory, so that the program goes on for a while
    /// before the next one tries.
    fn collect_loops(&mut self) -> Result<(), Error> {
        self.release_finalizers();
        let before = self.bytes();
        let freed = self
            .sweep_weak()
            .and_then(|()| self.find_garbage())
            .and_then(|Garbage { marked, entries }| {
                let mut queued = Ok(());
                for (_, object) in marked {
                    queued = queued.and(self.queue_for_finalizer(object));
                }
                queued
                    .and_then(|()| self.free_objects(&entries))
                    .and_then(|()| self.sweep_weak())
                    .map(|()| entries)
            });
        self.restart_schedule();
        freed.map(|freed| self.log(before, &freed))
    }

    /// Runs one loop collection for the schedule by allocation count, when it calls for one. A
    /// collection that the system refuses its memory is put off, since the program that it runs in
    /// didn't ask for it: [`Heap::collect`] starts the schedule again either way.
    ///
    /// # Errors
    ///
    /// Returns [`Error::StaleHandle`] as [`Heap::collect`] does.
    pub(crate) fn collect_if_due(&mut self) -> Result<(), Error> {
        if self.collection_due() {
            self.collect_on_schedule()
        } else {
            Ok(())
        }
    }

    /// Runs the loop collection that the schedule calls for, as [`Heap::collect_if_due`] says.
    #[inline(never)]
    fn collect_on_schedule(&mut self) -> Result<(), Error> {
        unless_refused(self.collect().map(drop), ())
    }

    /// Returns whether something waits for the next safe point: a loop collection that the schedule
    /// by allocation count calls for, or a finalizer.
    pub(crate) fn safe_point_due(&self) -> bool {
        self.collection_due() || self.has_finalizers()
    }

    /// Returns the bytes allocated since the last collection ended.
    const fn allocated_since(&self) -> u64 {
        self.meter
            .allocated()
            .saturating_sub(self.collector.allocated)
    }

    /// Returns whether the schedule by allocation count calls for a collection: automatic
    /// collections are on, no finalizer runs, and the bytes allocated since the last collection
    /// pass `pause` percent of the bytes in use after it.
    #[inline]
    const fn collection_due(&self) -> bool {
        self.meter.allocated() > self.collector.due_after && !self.finalizing
    }

    /// Starts the schedule by allocation count from the bytes in use now, as if a collection had
    /// just ended.
    pub(crate) const fn restart_schedule(&mut self) {
        self.collector.allocated = self.meter.allocated();
        self.collector.in_use = self.meter.bytes();
        self.collector.schedule();
    }

    /// Turns the collections that the schedule by allocation count runs on or off, as
    /// `collectgarbage("restart")` and `collectgarbage("stop")` do. Collections on request still
    /// run while they are off.
    pub const fn set_automatic(&mut self, on: bool) {
        self.collector.automatic = on;
        self.collector.schedule();
    }

    /// Returns whether the schedule by allocation count runs collections, as
    /// `collectgarbage("isrunning")` does.
    #[must_use]
    pub const fn is_automatic(&self) -> bool {
        self.collector.automatic
    }

    /// Returns whether a finalizer is running, when [`Heap::collect`] runs nothing, and
    /// `collectgarbage` returns `fail` for every option, as PUC-Rio Lua 5.5.1's `lua_gc` does
    /// while its collector is stopped to run one.
    #[must_use]
    pub const fn is_finalizing(&self) -> bool {
        self.finalizing
    }

    /// Stores `mode` as the collector's mode and returns the mode before, as
    /// `collectgarbage("incremental")` and `collectgarbage("generational")` do. The loop
    /// collector works the same in both.
    pub const fn set_collector_mode(&mut self, mode: CollectorMode) -> CollectorMode {
        mem::replace(&mut self.collector.mode, mode)
    }

    /// Returns the value of the collector's parameter `param`.
    #[must_use]
    pub const fn collector_param(&self, param: CollectorParam) -> u32 {
        self.collector.params[param as usize]
    }

    /// Sets the collector's parameter `param` to `value` and returns its value before, as
    /// `collectgarbage("param", name, value)` does. [`CollectorParam::Pause`] sets the percent
    /// that the schedule by allocation count uses from its next check on.
    pub const fn set_collector_param(&mut self, param: CollectorParam, value: u32) -> u32 {
        let before = mem::replace(&mut self.collector.params[param as usize], value);
        self.collector.schedule();
        before
    }

    /// Starts the collection log anew: from now on, each collection adds a [`Collection`] to the
    /// list [`Heap::collections`] returns. The log is for tests, and its memory isn't counted.
    pub fn record_collections(&mut self) {
        self.collector.log = Some(Vec::new());
    }

    /// Returns the collections logged since [`Heap::record_collections`], in the order they ran,
    /// or none when the log isn't on.
    #[must_use]
    pub fn collections(&self) -> &[Collection] {
        self.collector.log.as_deref().unwrap_or_default()
    }

    /// Returns the number of instructions the state's interpreter has run, which places each
    /// collection in the log.
    #[must_use]
    pub const fn instructions(&self) -> u64 {
        self.collector.instructions
    }

    /// Records `object`, whose count a decrement left above 0, as a candidate, unless it is one
    /// already, as [`Left::Candidate`] says it isn't. When the list can't grow, at the memory limit
    /// or when the system refuses the allocation, the decrement still goes through: a decrement
    /// runs while counts and references are apart, so it can't fail or run a collection, and the
    /// next collection looks at every object instead of the candidates. Until then no more are
    /// recorded, since each would go through the whole list for room that it doesn't have.
    fn record(&mut self, object: Collectable) -> Result<(), Error> {
        if !self.has_room_for_candidate() && !self.make_room_for_candidate() {
            return Ok(());
        }
        self.set_field(object, CANDIDATE)
            .map(|()| self.collector.candidates.push(object))
    }

    /// Returns whether the list of candidates has room for one more.
    #[inline]
    const fn has_room_for_candidate(&self) -> bool {
        let candidates = &self.collector.candidates;
        candidates.len() < candidates.capacity()
    }

    /// Makes room in the full list of candidates for one more, and returns whether it has some. Once
    /// the list can't grow, no more are recorded until the next collection, which takes the list.
    #[inline(never)]
    fn make_room_for_candidate(&mut self) -> bool {
        if self.collector.overflowed {
            return false;
        }
        let mut list = mem::take(&mut self.collector.candidates);
        let len = room_for_one(&mut list, |&candidate| {
            self.slot_field(candidate) == Some(CANDIDATE)
        });
        let room = meter::reserve(
            &mut list,
            len,
            MAX_ENTRIES,
            CANDIDATE_CHARGE,
            &mut self.meter,
        );
        self.collector.candidates = list;
        self.collector.overflowed = room.is_err();
        room.is_ok()
    }

    /// Drops a counted reference to the object `value` names, as [`Arenas::release`] does, when all
    /// that is left to do then is to record the object as a candidate, in a list that has room.
    /// Returns whether it did. [`Heap::shed`] does it for an object that needs no record.
    ///
    /// [`Arenas::release`]: crate::Arenas::release
    #[inline(never)]
    pub(crate) fn shed_to_candidate(&mut self, value: Value) -> bool {
        if !self.has_room_for_candidate() {
            return false;
        }
        let recorded = match value {
            Value::Nil
            | Value::Boolean(_)
            | Value::Integer(_)
            | Value::Float(_)
            | Value::String(_)
            | Value::Unassigned => false,
            Value::Table(handle) => self.tables.shed_marked(handle, CANDIDATE),
            Value::List(handle) | Value::Tuple(handle) => {
                self.sequences.shed_marked(handle, CANDIDATE)
            }
            Value::Set(handle) => self.sets.shed_marked(handle, CANDIDATE),
            Value::Function(handle) => self.closures.shed_marked(handle, CANDIDATE),
            Value::Native(handle) => self.natives.shed_marked(handle, CANDIDATE),
            Value::Userdata(handle) => self.userdata.shed_marked(handle, CANDIDATE),
            Value::Thread(handle) => self.threads.shed_marked(handle, CANDIDATE),
        };
        if recorded && let Some(object) = Collectable::of(value) {
            self.collector.candidates.push(object);
        }
        recorded
    }

    /// Takes one from the count of `value`'s object, and settles what that left: a short string
    /// whose last reference goes leaves the intern table, a marked table or userdata goes to the
    /// queue of pending finalizers, and an object whose count stays above 0 becomes a candidate
    /// when `record` is set.
    pub(crate) fn decrement_value(&mut self, value: Value, record: bool) -> Result<(), Error> {
        match value {
            Value::Nil
            | Value::Boolean(_)
            | Value::Integer(_)
            | Value::Float(_)
            | Value::Unassigned => Ok(()),
            Value::String(handle) => {
                self.strings
                    .decrement(handle, &mut self.meter, &mut self.work)
            }
            Value::Table(handle) => {
                self.decrement_object(Collectable::Table(handle), value, record)
            }
            Value::List(handle) => self.decrement_object(Collectable::List(handle), value, record),
            Value::Tuple(handle) => {
                self.decrement_object(Collectable::Tuple(handle), value, record)
            }
            Value::Set(handle) => self.decrement_object(Collectable::Set(handle), value, record),
            Value::Function(handle) => {
                self.decrement_object(Collectable::Function(handle), value, record)
            }
            Value::Native(handle) => {
                self.decrement_object(Collectable::Native(handle), value, record)
            }
            Value::Userdata(handle) => {
                self.decrement_object(Collectable::Userdata(handle), value, record)
            }
            Value::Thread(handle) => {
                self.decrement_object(Collectable::Thread(handle), value, record)
            }
        }
    }

    /// Takes one from the count of the cell `cell`, and records it as a candidate when its count
    /// stays above 0 and `record` is set.
    pub(crate) fn decrement_cell(&mut self, cell: Handle, record: bool) -> Result<(), Error> {
        self.decrement_object(Collectable::Cell(cell), Value::Nil, record)
    }

    /// Takes one from the count of `object`, which `value` names when it is a value, and settles
    /// what that left.
    fn decrement_object(
        &mut self,
        object: Collectable,
        value: Value,
        record: bool,
    ) -> Result<(), Error> {
        let left = match object {
            Collectable::Table(handle) => self.tables.decrement_counted(handle),
            Collectable::List(handle) | Collectable::Tuple(handle) => {
                self.sequences.decrement_counted(handle)
            }
            Collectable::Set(handle) => self.sets.decrement_counted(handle),
            Collectable::Function(handle) => self.closures.decrement_counted(handle),
            Collectable::Native(handle) => self.natives.decrement_counted(handle),
            Collectable::Cell(handle) => self.cells.decrement_counted(handle),
            Collectable::Userdata(handle) => self.userdata.decrement_counted(handle),
            Collectable::Thread(handle) => self.threads.decrement_counted(handle),
        };
        left.and_then(|left| match left {
            Left::Dying | Left::Held => Ok(()),
            Left::Queued => {
                // The queue takes over the last reference, and has room for every object marked,
                // so this doesn't allocate.
                self.marked -= 1;
                self.finalizers.push_back(value);
                Ok(())
            }
            Left::Candidate if record => self.record(object),
            Left::Candidate => Ok(()),
        })
    }

    /// Returns the collector field of `object`, or `None` when it names no live object.
    fn slot_field(&self, object: Collectable) -> Option<u32> {
        match object {
            Collectable::Table(handle) => self.tables.collector(handle),
            Collectable::List(handle) | Collectable::Tuple(handle) => {
                self.sequences.collector(handle)
            }
            Collectable::Set(handle) => self.sets.collector(handle),
            Collectable::Function(handle) => self.closures.collector(handle),
            Collectable::Native(handle) => self.natives.collector(handle),
            Collectable::Cell(handle) => self.cells.collector(handle),
            Collectable::Userdata(handle) => self.userdata.collector(handle),
            Collectable::Thread(handle) => self.threads.collector(handle),
        }
    }

    /// Sets the collector field of the live object `object`.
    fn set_field(&self, object: Collectable, value: u32) -> Result<(), Error> {
        match object {
            Collectable::Table(handle) => self.tables.set_collector(handle, value),
            Collectable::List(handle) | Collectable::Tuple(handle) => {
                self.sequences.set_collector(handle, value)
            }
            Collectable::Set(handle) => self.sets.set_collector(handle, value),
            Collectable::Function(handle) => self.closures.set_collector(handle, value),
            Collectable::Native(handle) => self.natives.set_collector(handle, value),
            Collectable::Cell(handle) => self.cells.set_collector(handle, value),
            Collectable::Userdata(handle) => self.userdata.set_collector(handle, value),
            Collectable::Thread(handle) => self.threads.set_collector(handle, value),
        }
    }

    /// Returns the count of the live object `object`.
    fn count(&self, object: Collectable) -> Result<u32, Error> {
        match object {
            Collectable::Table(handle) => self.tables.count(handle),
            Collectable::List(handle) | Collectable::Tuple(handle) => self.sequences.count(handle),
            Collectable::Set(handle) => self.sets.count(handle),
            Collectable::Function(handle) => self.closures.count(handle),
            Collectable::Native(handle) => self.natives.count(handle),
            Collectable::Cell(handle) => self.cells.count(handle),
            Collectable::Userdata(handle) => self.userdata.count(handle),
            Collectable::Thread(handle) => self.threads.count(handle),
        }
    }

    /// Returns whether `value` names a live object, or no object at all.
    fn names_live(&self, value: Value) -> bool {
        Collectable::of(value).is_none_or(|object| self.slot_field(object).is_some())
    }

    /// Takes the list of candidates, and refunds the capacity it counted.
    fn take_candidates(&mut self) -> Vec<Collectable> {
        let list = mem::take(&mut self.collector.candidates);
        self.meter
            .refund(meter::charge(list.capacity(), CANDIDATE_CHARGE));
        list
    }

    /// Returns every live object that can be in a loop, in the order of the memory spec's table of
    /// arenas and then by slot. The walk looks at the free slots too, of which a script may have
    /// left many, so it counts a work unit for each slot.
    fn collectables(&self) -> impl Iterator<Item = Collectable> + '_ {
        [
            self.tables.slots(),
            self.sequences.slots(),
            self.sets.slots(),
            self.closures.slots(),
            self.natives.slots(),
            self.cells.slots(),
            self.userdata.slots(),
            self.threads.slots(),
        ]
        .into_iter()
        .for_each(|slots| self.work.add(slots));
        self.tables
            .live_objects()
            .map(|(handle, _)| Collectable::Table(handle))
            .chain(self.sequences.live_objects().map(|(handle, sequence)| {
                if sequence.is_tuple() {
                    Collectable::Tuple(handle)
                } else {
                    Collectable::List(handle)
                }
            }))
            .chain(
                self.sets
                    .live_objects()
                    .map(|(handle, _)| Collectable::Set(handle)),
            )
            .chain(
                self.closures
                    .live_objects()
                    .map(|(handle, _)| Collectable::Function(handle)),
            )
            .chain(
                self.natives
                    .live_objects()
                    .map(|(handle, _)| Collectable::Native(handle)),
            )
            .chain(
                self.cells
                    .live_objects()
                    .map(|(handle, _)| Collectable::Cell(handle)),
            )
            .chain(
                self.userdata
                    .live_objects()
                    .map(|(handle, _)| Collectable::Userdata(handle)),
            )
            .chain(
                self.threads
                    .live_objects()
                    .map(|(handle, _)| Collectable::Thread(handle)),
            )
    }

    /// Returns the number of live objects that can be in a loop, the most entries that a
    /// collection's table ever needs.
    const fn collectables_len(&self) -> usize {
        // Each arena holds at least 16 bytes for each of its objects, so the sum fits a `usize`.
        self.tables.len()
            + self.sequences.len()
            + self.sets.len()
            + self.closures.len()
            + self.natives.len()
            + self.cells.len()
            + self.userdata.len()
            + self.threads.len()
    }

    /// Makes room in the list of weak tables for one more, for a table whose mode is to become
    /// weak.
    pub(crate) fn reserve_weak(&mut self) -> Result<(), Error> {
        let mut list = mem::take(&mut self.collector.weak);
        let len = room_for_one(&mut list, |&weak| self.tables.is_live(weak));
        let room = meter::reserve(&mut list, len, MAX_ENTRIES, WEAK_CHARGE, &mut self.meter);
        self.collector.weak = list;
        room
    }

    /// Puts `table`, whose mode has just become weak, in the list of weak tables, which
    /// [`Heap::reserve_weak`] made room in.
    pub(crate) fn list_weak(&mut self, table: Handle) {
        self.collector.weak.push(table);
    }

    /// Takes `table`, whose mode has just become strong, out of the list of weak tables.
    pub(crate) fn unlist_weak(&mut self, table: Handle) {
        self.count_weak_list();
        self.collector.weak.retain(|&weak| weak != table);
    }

    /// Counts the work of a search through the list of weak tables, by the bytes it takes.
    fn count_weak_list(&self) {
        let charge = meter::charge(self.collector.weak.len(), WEAK_CHARGE);
        self.work.add_charge(charge);
    }

    /// Counts the work of looking at `object` and at each reference it holds: a unit, and one for
    /// each 64 bytes that its parts count (ADR-0107).
    fn count_look(&self, object: Collectable) {
        let parts = match object {
            Collectable::Table(handle) => self.tables.get(handle).map(Table::parts_charge),
            Collectable::List(handle) | Collectable::Tuple(handle) => {
                self.sequences.get(handle).map(Sequence::parts_charge)
            }
            Collectable::Set(handle) => self.sets.get(handle).map(Table::parts_charge),
            Collectable::Function(handle) => self.closures.get(handle).map(Closure::parts_charge),
            Collectable::Native(handle) => self.natives.get(handle).map(Native::parts_charge),
            Collectable::Cell(_) => Ok(0),
            Collectable::Userdata(handle) => self.userdata.get(handle).map(Userdata::parts_charge),
            Collectable::Thread(handle) => self.threads.get(handle).map(Thread::parts_charge),
        };
        self.work.step();
        self.work.add_charge(parts.unwrap_or(0));
    }

    /// Removes the dead entries of every weak table, and releases the parts of them that the
    /// tables counted, recording what stays alive as candidates. A part that names an object the
    /// running collection freed is skipped: the collection already let go of it.
    fn sweep_weak(&mut self) -> Result<(), Error> {
        let mut list = mem::take(&mut self.collector.weak);
        list.retain(|&table| self.tables.is_live(table));
        let dropped = self.delete_entries(&list, |heap, table, key, value| {
            table.is_dead(key, value, Some(&heap.live()))
        });
        self.collector.weak = list;
        dropped.and_then(|dropped| {
            let mut released = Ok(());
            for part in dropped {
                if self.names_live(part) {
                    released = released.and(self.decrement_value(part, true));
                }
            }
            released.and(self.free_pending())
        })
    }

    /// Deletes each entry of `tables`, the list of weak tables, that `picked` picks from a table,
    /// a key, and a value, and returns the counted references that the tables held in them, for the
    /// caller to release. A freed table, which the list keeps until a collection runs or the list
    /// is full, has none. Looking through a table counts as [`Heap::count_look`] does, a unit on
    /// top of those of its parts, since a script may make many empty ones.
    fn delete_entries(
        &mut self,
        tables: &[Handle],
        picked: impl Fn(&Self, &Table, Value, Value) -> bool,
    ) -> Result<Vec<Value>, Error> {
        let mut held = 0;
        for &handle in tables {
            self.count_look(Collectable::Table(handle));
            held += self.tables.get(handle).map_or(0, |table| {
                table.held_in(|table, key, value| picked(self, table, key, value))
            });
        }
        let mut dropped = Vec::new();
        dropped
            .try_reserve_exact(held)
            .map_err(Error::from)
            .and_then(|()| {
                let mut restored = Ok(());
                for &handle in tables {
                    // The table leaves its slot meanwhile, as `Heap::with_table` takes it, so that
                    // `picked` can look at every other object.
                    let taken = self.tables.get_mut(handle).map(mem::take);
                    let back = taken.map_or(Ok(()), |mut table| {
                        table.delete(
                            |table, key, value| picked(self, table, key, value),
                            &mut dropped,
                        );
                        self.tables.get_mut(handle).map(|place| *place = table)
                    });
                    restored = restored.and(back);
                }
                restored.map(|()| dropped)
            })
    }

    /// Returns the entries of every ephemeron table whose key and value are objects, sorted by key,
    /// so that the collector finds those of an object that is their key. The entries of a table are
    /// in the table itself.
    fn ephemerons(&self) -> Result<Vec<Ephemeron>, Error> {
        for &table in &self.collector.weak {
            self.count_look(Collectable::Table(table));
        }
        let entries = || {
            self.collector.weak.iter().flat_map(|&table| {
                self.ephemeral(Collectable::Table(table))
                    .map(move |(key, value)| Ephemeron { key, table, value })
            })
        };
        gather(entries(), entries().count()).map(|mut entries| {
            entries.sort_unstable_by_key(|entry| (entry.key.order(), entry.table.index()));
            entries
        })
    }

    /// Returns the key and the value of each entry of `object` that is an ephemeron: those of an
    /// ephemeron table whose key and value are objects. Any other object has none.
    fn ephemeral(
        &self,
        object: Collectable,
    ) -> impl Iterator<Item = (Collectable, Collectable)> + '_ {
        let table = if let Collectable::Table(handle) = object {
            self.tables.get(handle).ok()
        } else {
            None
        };
        table
            .into_iter()
            .flat_map(Table::ephemerons)
            .filter_map(|(key, value)| Collectable::of(key).zip(Collectable::of(value)))
    }

    /// Visits `roots` and every object they reach, with each root's count less `discount`, and
    /// finds which of them something outside reaches: the trial deletion's first two phases.
    /// Every object visited holds its entry's position in its collector field until
    /// [`Heap::unvisit`] gives the fields back.
    ///
    /// It returns the analysis even when it fails partway, so that the caller gives the fields
    /// back either way.
    fn analyze(
        &self,
        mut roots: impl Iterator<Item = Collectable>,
        discount: u32,
    ) -> (Analysis, Result<(), Error>) {
        let mut analysis = Analysis::default();
        let traced = self
            .ephemerons()
            .and_then(|ephemerons| {
                analysis.ephemerons = ephemerons;
                roots.try_for_each(|root| self.visit(root, discount, &mut analysis.entries))
            })
            .and_then(|()| self.subtract(&mut analysis))
            .and_then(|()| self.restore(&mut analysis));
        (analysis, traced)
    }

    /// Returns the marker of `object`'s entry in the running collection's table, if it was visited.
    fn entry_of(&self, object: Collectable) -> Option<Marker> {
        self.slot_field(object).and_then(Marker::of_field)
    }

    /// Gives `object` an entry in `entries`, with its count as its trial count, unless it has one
    /// already, and takes `by` from the entry's trial count. An object that is no longer live, as a
    /// candidate freed since it was recorded isn't, gets none.
    fn visit(&self, object: Collectable, by: u32, entries: &mut Vec<Entry>) -> Result<(), Error> {
        let Some(field) = self.slot_field(object) else {
            return Ok(());
        };
        let Some(marker) = Marker::of_field(field) else {
            return self.enter(object, by, field == CANDIDATE, entries);
        };
        let entry = &mut entries[marker.position()];
        entry.trial = entry.trial.saturating_sub(by);
        Ok(())
    }

    /// Adds an entry for the live object `object`, which was a candidate if `candidate` says so, to
    /// `entries`, with its count less `by`, and names it in the object's collector field.
    fn enter(
        &self,
        object: Collectable,
        by: u32,
        candidate: bool,
        entries: &mut Vec<Entry>,
    ) -> Result<(), Error> {
        Marker::at(entries.len())
            .ok_or(Error::OutOfMemory)
            .and_then(|marker| {
                self.count(object)
                    .and_then(|count| {
                        let entry = Entry {
                            object,
                            trial: count.saturating_sub(by),
                            next: None,
                            state: State::Visited,
                            candidate,
                        };
                        push(entries, entry, || self.collectables_len())
                    })
                    .and_then(|()| self.set_field(object, marker.0.get()))
            })
    }

    /// Follows the references of each visited object, in the order of their entries, visiting what
    /// they reach, and takes one from the trial count of each object for each reference to it: the
    /// trial deletion's first phase. An ephemeron's reference to its value is taken once, when the
    /// first of its table and its key is followed: from then on either may be all that holds it.
    fn subtract(&self, analysis: &mut Analysis) -> Result<(), Error> {
        let Analysis {
            entries,
            ephemerons,
        } = analysis;
        let mut done = Ok(());
        let mut position = 0;
        while done.is_ok()
            && let Some(&Entry { object, .. }) = entries.get(position)
        {
            self.count_look(object);
            let followed = self.follow(object, |child| self.visit(child, 1, entries));
            keep_first(&mut done, followed);
            // Without an entry here, no object of the heap is an ephemeron table with one.
            if !ephemerons.is_empty() {
                done =
                    done.and_then(|()| self.subtract_values(object, position, entries, ephemerons));
            }
            position += 1;
        }
        done
    }

    /// Takes one from the trial count of each value that `object`, whose entry is at `position`,
    /// refers to as the table or as the key of one of the `ephemerons`, for [`Heap::subtract`],
    /// unless the other of the two was followed first.
    fn subtract_values(
        &self,
        object: Collectable,
        position: usize,
        entries: &mut Vec<Entry>,
        ephemerons: &[Ephemeron],
    ) -> Result<(), Error> {
        let followed = |object, before| {
            self.entry_of(object)
                .is_some_and(|marker| marker.position() < before)
        };
        self.ephemeral(object)
            .filter(|&(key, _)| !followed(key, position))
            .try_for_each(|(_, value)| self.visit(value, 1, entries))
            .and_then(|()| {
                // A table that is a key of its own was just followed as the table.
                with_key(ephemerons, object)
                    .filter(|entry| !followed(Collectable::Table(entry.table), position + 1))
                    .try_for_each(|entry| self.visit(entry.value, 1, entries))
            })
    }

    /// Marks as survivors the visited objects whose trial count is still above 0, which something
    /// outside the visited objects reaches, and every visited object they reach: the trial
    /// deletion's second phase.
    fn restore(&self, analysis: &mut Analysis) -> Result<(), Error> {
        let mut done = Ok(());
        for position in 0..analysis.entries.len() {
            if analysis.entries[position].trial > 0 {
                let start = Marker::at(position);
                done = done.and(self.spread(start, State::Visited, State::Survivor, analysis));
            }
        }
        done
    }

    /// Takes the entry that `start` names from the state `from` to the state `to`, with every
    /// visited object in the state `from` that its references reach: the survivors of a collection,
    /// or what its finalized objects keep. An entry in another state changes nothing. An ephemeron
    /// passes the state to its value once its table and its key are both alive: outside the visited
    /// objects, or no longer in the state `from`.
    fn spread(
        &self,
        start: Option<Marker>,
        from: State,
        to: State,
        analysis: &mut Analysis,
    ) -> Result<(), Error> {
        let mut walk = Walk {
            entries: &mut analysis.entries,
            waiting: None,
            from,
            to,
        };
        let is_alive = |object, walk: &Walk<'_>| {
            self.slot_field(object).is_some_and(|field| {
                Marker::of_field(field).is_none_or(|marker| !walk.is_behind(marker))
            })
        };
        let mut done = Ok(());
        walk.reach(start);
        while let Some(object) = walk.next() {
            let followed = self.follow(object, |child| {
                walk.reach(self.entry_of(child));
                Ok(())
            });
            keep_first(&mut done, followed);
            // Without an entry here, no object of the heap is an ephemeron table with one.
            if analysis.ephemerons.is_empty() {
                continue;
            }
            for (key, value) in self.ephemeral(object) {
                if is_alive(key, &walk) {
                    walk.reach(self.entry_of(value));
                }
            }
            for entry in with_key(&analysis.ephemerons, object) {
                if is_alive(Collectable::Table(entry.table), &walk) {
                    walk.reach(self.entry_of(entry.value));
                }
            }
        }
        done
    }

    /// Calls `visit` with each object that `object` refers to with a counted reference, and that
    /// can be in a loop: a table's metatable, keys, and values, as [`Table::visit_edges`] gives
    /// them, which leaves out an ephemeron table's values of object keys; a list's or a tuple's
    /// values; a set's members; a Lua function's cells; a native function's upvalues; a closed
    /// cell's value, or an open cell's coroutine; a userdata's metatable and user values; and a
    /// thread's stack values, the values of its comparisons in progress, and its error. A running
    /// thread's parts are the state's own, so its object refers to nothing. An error of `visit`
    /// ends the calls.
    fn follow(
        &self,
        object: Collectable,
        visit: impl FnMut(Collectable) -> Result<(), Error>,
    ) -> Result<(), Error> {
        match object {
            Collectable::Table(handle) => self
                .tables
                .get(handle)
                .and_then(|table| follow_entries(table, visit)),
            Collectable::List(handle) | Collectable::Tuple(handle) => {
                self.sequences.get(handle).and_then(|sequence| {
                    sequence
                        .values
                        .iter()
                        .copied()
                        .filter_map(Collectable::of)
                        .try_for_each(visit)
                })
            }
            Collectable::Set(handle) => self
                .sets
                .get(handle)
                .and_then(|set| follow_entries(set, visit)),
            Collectable::Function(handle) => self.closures.get(handle).and_then(|closure| {
                closure
                    .cells
                    .iter()
                    .copied()
                    .map(Collectable::Cell)
                    .try_for_each(visit)
            }),
            Collectable::Native(handle) => self.natives.get(handle).and_then(|native| {
                native
                    .references()
                    .filter_map(Collectable::of)
                    .try_for_each(visit)
            }),
            Collectable::Cell(handle) => self.cells.get(handle).and_then(|&cell| {
                let child = match cell {
                    Cell::Closed(value) => Collectable::of(value),
                    Cell::Open { thread, .. } => thread.map(Collectable::Thread),
                };
                child.into_iter().try_for_each(visit)
            }),
            Collectable::Userdata(handle) => self.userdata.get(handle).and_then(|userdata| {
                userdata
                    .references()
                    .filter_map(Collectable::of)
                    .try_for_each(visit)
            }),
            Collectable::Thread(handle) => self.threads.get(handle).and_then(|thread| {
                thread
                    .references()
                    .filter_map(Collectable::of)
                    .try_for_each(visit)
            }),
        }
    }

    /// Gives the collector field of every object in `entries` the value that `field` gives for its
    /// entry, so that it no longer names the entry.
    fn unvisit(&self, entries: &[Entry], field: impl Fn(&Entry) -> u32) -> Result<(), Error> {
        let mut done = Ok(());
        for entry in entries {
            done = done.and(self.set_field(entry.object, field(entry)));
        }
        done
    }

    /// Takes the candidates, and finds which of the objects they reach only loops keep alive.
    ///
    /// When the list of candidates lacks one, the collector starts from every live object that can
    /// be in a loop instead. So it does after a collection that the system refused its memory,
    /// which took the candidates and freed nothing.
    fn find_garbage(&mut self) -> Result<Garbage, Error> {
        let candidates = self.take_candidates();
        let (mut analysis, traced) = if self.collector.overflowed {
            self.analyze(self.collectables(), 0)
        } else {
            self.analyze(candidates.iter().copied(), 0)
        };
        let marked = traced.and_then(|()| self.keep_marked(&mut analysis));
        let found = marked.is_ok();
        self.collector.overflowed = !found;
        let mut entries = analysis.entries;
        let unvisited = self.unvisit(&entries, |entry| {
            if found && entry.state == State::Visited {
                GARBAGE
            } else {
                UNLISTED
            }
        });
        unvisited.and(marked).map(|marked| {
            entries.retain(|entry| entry.state == State::Visited);
            entries.sort_unstable_by_key(|entry| entry.object.order());
            Garbage { marked, entries }
        })
    }

    /// Takes the garbage objects of `analysis` that are marked for finalization, and every garbage
    /// object they reach, to the state [`State::Kept`]. Returns the marked ones, each with its
    /// mark, in the reverse of the order they were marked.
    fn keep_marked(&self, analysis: &mut Analysis) -> Result<Vec<(u32, Marked)>, Error> {
        let mut marked = Vec::new();
        let mut found = Ok(());
        for entry in &analysis.entries {
            let object = match entry.object {
                Collectable::Table(table) => Some(Marked::Table(table)),
                Collectable::Userdata(userdata) => Some(Marked::Userdata(userdata)),
                Collectable::List(_)
                | Collectable::Tuple(_)
                | Collectable::Set(_)
                | Collectable::Function(_)
                | Collectable::Native(_)
                | Collectable::Cell(_)
                | Collectable::Thread(_) => None,
            };
            let mark = object
                .filter(|_| entry.state == State::Visited)
                .and_then(|object| self.mark_of(object).map(|mark| (mark, object)));
            if let Some(mark) = mark {
                found = found.and_then(|()| push(&mut marked, mark, || self.marked));
            }
        }
        found.and_then(|()| {
            marked.sort_unstable_by_key(|&(mark, _)| Reverse(mark));
            let mut kept = Ok(());
            for &(_, object) in &marked {
                let start =
                    Collectable::of(object.value()).and_then(|object| self.entry_of(object));
                kept = kept.and(self.spread(start, State::Visited, State::Kept, analysis));
            }
            kept.map(|()| marked)
        })
    }

    /// Moves the marked `object`, which a collection keeps for its finalizer, to the queue of
    /// pending finalizers, with a counted reference of its own.
    fn queue_for_finalizer(&mut self, object: Marked) -> Result<(), Error> {
        self.unmark_for_queue(object).map(|()| {
            self.marked -= 1;
            // The queue has room for every marked object, so this doesn't allocate.
            self.finalizers.push_back(object.value());
        })
    }

    /// Frees the object of each of `garbage` at once, in order, and releases the references it held
    /// to objects that live on, without recording those as candidates: something outside reaches
    /// each of them.
    fn free_objects(&mut self, garbage: &[Entry]) -> Result<(), Error> {
        let mut done = Ok(());
        for entry in garbage {
            done = done.and(self.free_object(entry.object));
        }
        done.and(self.free_pending())
    }

    /// Frees `object` at once, refunding its charges, and releases the references it held, as
    /// [`Heap::free_objects`] describes.
    fn free_object(&mut self, object: Collectable) -> Result<(), Error> {
        match object {
            Collectable::Table(handle) => {
                self.tables
                    .take_live(handle, &mut self.meter)
                    .and_then(|(table, identified)| {
                        self.forget(identified.then_some(object));
                        self.meter.refund(table.parts_charge());
                        self.let_go_of_entries(&table)
                    })
            }
            Collectable::List(handle) | Collectable::Tuple(handle) => self
                .sequences
                .take_live(handle, &mut self.meter)
                .and_then(|(sequence, identified)| {
                    self.forget(identified.then_some(object));
                    self.meter.refund(sequence.parts_charge());
                    self.let_go_of_values(sequence.values.into_iter())
                }),
            Collectable::Set(handle) => {
                self.sets
                    .take_live(handle, &mut self.meter)
                    .and_then(|(set, identified)| {
                        self.forget(identified.then_some(object));
                        self.meter.refund(set.parts_charge());
                        self.let_go_of_entries(&set)
                    })
            }
            Collectable::Function(handle) => self
                .closures
                .take_live(handle, &mut self.meter)
                .and_then(|(closure, identified)| {
                    self.forget(identified.then_some(object));
                    self.meter.refund(closure.parts_charge());
                    let mut released = self.prototypes.decrement(closure.proto);
                    for cell in closure.cells {
                        if !self.is_garbage(Collectable::Cell(cell)) {
                            released = released.and(self.decrement_cell(cell, false));
                        }
                    }
                    released
                }),
            Collectable::Native(handle) => self
                .natives
                .take_live(handle, &mut self.meter)
                .and_then(|(native, identified)| {
                    self.forget(identified.then_some(object));
                    self.forget_upvalues(identified.then_some(handle), native.upvalues().len());
                    self.meter.refund(native.parts_charge());
                    self.let_go_of_values(native.take_references())
                }),
            Collectable::Cell(handle) => {
                self.cells
                    .take_live(handle, &mut self.meter)
                    .and_then(|(cell, identified)| {
                        self.forget(identified.then_some(object));
                        let reference = match cell {
                            Cell::Closed(value) => Some(value),
                            Cell::Open { thread, .. } => thread.map(Value::Thread),
                        };
                        self.let_go_of_values(reference.into_iter())
                    })
            }
            Collectable::Userdata(handle) => self
                .userdata
                .take_live(handle, &mut self.meter)
                .and_then(|(userdata, identified)| {
                    self.forget(identified.then_some(object));
                    self.meter.refund(userdata.parts_charge());
                    self.let_go_of_values(userdata.references())
                }),
            Collectable::Thread(handle) => self
                .threads
                .take_live(handle, &mut self.meter)
                .and_then(|(thread, identified)| {
                    self.forget(identified.then_some(object));
                    self.meter.refund(thread.parts_charge());
                    self.let_go_of_values(thread.references())
                }),
        }
    }

    /// Returns whether `object` is one that the running collection frees: one that it marked as
    /// garbage, or one that it has freed already.
    fn is_garbage(&self, object: Collectable) -> bool {
        self.slot_field(object).is_none_or(|field| field == GARBAGE)
    }

    /// Releases the counted references `values`, which an object that the running collection freed
    /// held, but for those to objects that it frees too.
    fn let_go_of_values(&mut self, values: impl Iterator<Item = Value>) -> Result<(), Error> {
        let mut released = Ok(());
        for value in values {
            keep_first(&mut released, self.let_go_of_value(value));
        }
        released
    }

    /// Releases the counted references that `table`, a table or a set that the running collection
    /// freed, held, as [`Heap::let_go_of_values`] does.
    fn let_go_of_entries(&mut self, table: &Table) -> Result<(), Error> {
        let mut released = Ok(());
        table.visit_references(|value| keep_first(&mut released, self.let_go_of_value(value)));
        released
    }

    /// Releases the counted reference `value`, unless the running collection frees the object it
    /// names.
    fn let_go_of_value(&mut self, value: Value) -> Result<(), Error> {
        if Collectable::of(value).is_some_and(|object| self.is_garbage(object)) {
            Ok(())
        } else {
            self.decrement_value(value, false)
        }
    }

    /// Adds a collection that started with `before` bytes and freed `garbage` to the log, if it is
    /// on.
    fn log(&mut self, before: u64, garbage: &[Entry]) {
        let (instruction, after) = (self.collector.instructions, self.bytes());
        if let Some(log) = &mut self.collector.log {
            log.push(Collection {
                instruction,
                before,
                after,
                freed: garbage.iter().map(|entry| entry.object).collect(),
            });
        }
    }

    /// Takes the objects whose finalizers wait to run out of every table of weak values, along with
    /// every object that only they reach, as §2.5.4 of the Lua 5.5 manual says (ADR-0049), unless
    /// the first of them has left already. They leave together, once, so a batch of finalizers
    /// takes one look. The finalizers that run when the state is dropped take nothing out, as
    /// `lua_close` does.
    ///
    /// # Errors
    ///
    /// Returns [`Error::OutOfMemory`] when the system refuses the memory of the look. Nothing
    /// leaves then.
    pub(crate) fn leave_weak_values(&mut self) -> Result<(), Error> {
        if self.collector.cleared > 0 {
            return Ok(());
        }
        // The objects held for the next collection stay in the tables of weak values until then.
        let waiting = self.finalizers.len() - self.held;
        self.take_out_waiting()
            .map(|()| self.collector.cleared = waiting)
    }

    /// Takes a look for [`Heap::leave_weak_values`], if a table of weak values exists, and takes
    /// out what it finds.
    fn take_out_waiting(&mut self) -> Result<(), Error> {
        self.count_weak_list();
        let weak_values = self
            .collector
            .weak
            .iter()
            .any(|&table| self.tables.get(table).is_ok_and(Table::has_weak_values));
        if self.closing || !weak_values {
            return Ok(());
        }
        let batch = self.finalizers.iter().skip(self.held).copied();
        let (analysis, traced) = self.analyze(batch.filter_map(Collectable::of), 1);
        let dropped = traced.and_then(|()| self.delete_resurrected(&analysis.entries));
        let unvisited = self.unvisit(&analysis.entries, |entry| {
            if entry.candidate { CANDIDATE } else { UNLISTED }
        });
        unvisited.and(dropped).and_then(|dropped| {
            let mut released = Ok(());
            for key in dropped {
                released = released.and(self.release(key));
            }
            released
        })
    }

    /// Deletes every entry of a table of weak values whose value is an object that has one of
    /// `entries`, and that nothing outside them reaches. Returns the keys that the tables counted,
    /// for the caller to release once the collector fields no longer name the entries.
    fn delete_resurrected(&mut self, entries: &[Entry]) -> Result<Vec<Value>, Error> {
        let list = mem::take(&mut self.collector.weak);
        let dropped = self.delete_entries(&list, |heap, table, _, value| {
            table.has_weak_values()
                && Collectable::of(value)
                    .and_then(|object| heap.entry_of(object))
                    .is_some_and(|marker| entries[marker.position()].state != State::Survivor)
        });
        self.collector.weak = list;
        dropped
    }
}

#[cfg(test)]
mod tests {
    use lunite_testkit::{Config, Source};

    use super::*;

    /// Returns a new table of `heap` that holds itself, so that only a collection frees it once its
    /// other references are gone.
    fn looped(heap: &mut Heap) -> Handle {
        let table = heap.new_table(0, 0).unwrap();
        heap.table_set(table, Value::Integer(0), Value::Table(table))
            .unwrap();
        table
    }

    #[test]
    fn a_collection_takes_the_bytes_for_each_object_and_ephemeron_that_its_docs_say() {
        assert_eq!(size_of::<Entry>(), 24);
        assert_eq!(size_of::<Ephemeron>(), 32);
    }

    #[test]
    fn a_marker_names_each_position_that_a_collector_field_can_hold() {
        let last = usize::try_from(GARBAGE - 1 - FIRST_ENTRY).unwrap();
        for (position, field) in [(0, FIRST_ENTRY), (1, FIRST_ENTRY + 1), (last, GARBAGE - 1)] {
            let marker = Marker::at(position).unwrap();
            assert_eq!((marker.0.get(), marker.position()), (field, position));
            assert_eq!(Marker::of_field(field), Some(marker));
        }
        // None names the entry past the last, nor one past what 32 bits hold.
        for position in [last + 1, u32::MAX as usize, usize::MAX] {
            assert_eq!(Marker::at(position), None);
        }
        for field in [UNLISTED, CANDIDATE, GARBAGE, IDENTIFIED] {
            assert_eq!(Marker::of_field(field), None);
        }
    }

    #[test]
    fn a_collection_s_list_at_most_doubles_and_ends_at_the_most_it_needs() {
        // From 1,000 down by halves: the least of those past the 32 that a first list has at least.
        let mut sizes = Vec::new();
        let mut len = 0;
        while len < 1_000 {
            let size = list_size(len, 1_000);
            assert!(size > len && size <= 1_000);
            assert!(len < FIRST_ENTRIES || size <= 2 * len + 1);
            sizes.push(size);
            len = size;
        }
        assert_eq!(sizes, [62, 125, 250, 500, 1_000]);
        // A few entries get their list at once.
        assert_eq!(
            [list_size(0, 1), list_size(0, 64), list_size(0, 66)],
            [1, 64, 33]
        );
        // A list that needs more than its most, which only a bug makes, still grows.
        assert_eq!(list_size(5, 5), 6);

        let mut list = Vec::new();
        for item in 0..200_usize {
            push(&mut list, item, || 200).unwrap();
        }
        assert_eq!((list.len(), list.capacity()), (200, 200));
        assert!(list.iter().copied().eq(0..200));
    }

    #[test]
    fn a_list_of_candidates_without_room_takes_no_more_until_a_collection_has_looked() {
        let mut heap = Heap::with_seed(0);
        let tables = [(); 9].map(|()| looped(&mut heap));
        // The limit leaves room for the list's first four entries, and none for the next four.
        let limit = heap.bytes() + 4 * CANDIDATE_CHARGE;
        heap.set_limits(crate::Limits::none().memory(limit));
        for table in tables {
            heap.release(Value::Table(table)).unwrap();
        }
        let listed = |heap: &Heap| tables.map(|table| heap.tables.collector(table).unwrap());
        assert!(heap.collector.overflowed);
        assert_eq!(heap.collector.candidates.len(), 4);
        assert_eq!(listed(&heap), [1, 1, 1, 1, 0, 0, 0, 0, 0]);
        // Room for it changes nothing now: the next collection looks at every object anyway.
        heap.set_limits(crate::Limits::none());
        let other = looped(&mut heap);
        heap.release(Value::Table(other)).unwrap();
        assert_eq!(heap.collector.candidates.len(), 4);
        heap.record_collections();
        assert_eq!(heap.collect(), Ok(true));
        assert_eq!(
            heap.collections()[0].freed,
            tables
                .into_iter()
                .chain([other])
                .map(Collectable::Table)
                .collect::<Vec<_>>()
        );
        // From then on, decrements record candidates again.
        assert!(!heap.collector.overflowed);
        let last = looped(&mut heap);
        heap.release(Value::Table(last)).unwrap();
        assert_eq!(heap.collector.candidates, [Collectable::Table(last)]);
    }

    /// What decides when the schedule by allocation count calls for a collection.
    #[derive(Clone, Copy, Debug)]
    struct Schedule {
        /// The bytes charged before the last collection ended, and those of them still in use then.
        before: u64,
        in_use: u64,
        pause: u32,
        automatic: bool,
        finalizing: bool,
        /// The changes that set the values above, in the order a test makes them, each a number.
        changes: [u8; 3],
    }

    impl Schedule {
        /// Returns a schedule that `source` chooses.
        fn choose(source: &mut Source) -> Self {
            let any = |source: &mut Source| {
                let most = 1 << source.below(63);
                source.below(most)
            };
            let before = any(source);
            let pause = any(source) % (1 << 32);
            Self {
                before,
                in_use: any(source).min(before),
                pause: u32::try_from(pause).unwrap(),
                automatic: source.below(8) > 0,
                finalizing: source.below(8) == 0,
                changes: [[0, 1, 2], [1, 2, 0], [2, 0, 1]]
                    [usize::try_from(source.below(3)).unwrap()],
            }
        }

        /// Returns a heap whose last collection has just ended, with this schedule.
        fn heap(&self) -> Heap {
            let mut heap = Heap::with_seed(0);
            heap.meter.charge(self.before);
            heap.meter.refund(self.before - self.in_use);
            heap.finalizing = self.finalizing;
            for change in self.changes {
                match change {
                    0 => heap.restart_schedule(),
                    1 => heap.set_automatic(self.automatic),
                    _ => drop(heap.set_collector_param(CollectorParam::Pause, self.pause)),
                }
            }
            heap
        }
    }

    #[test]
    fn a_collection_is_due_once_the_bytes_since_the_last_pass_the_pause() {
        Config::default()
            .with_cases(2_000)
            .assert(Schedule::choose, |schedule| {
                let allowed = schedule.in_use.saturating_mul(u64::from(schedule.pause)) / 100;
                let runs = schedule.automatic && !schedule.finalizing;
                for since in [0, allowed.saturating_sub(1), allowed, allowed + 1, 1 << 62] {
                    let mut heap = schedule.heap();
                    assert!(!heap.collection_due());
                    heap.meter.charge(since);
                    let due = runs && since > allowed;
                    assert_eq!(heap.collection_due(), due, "after {since} bytes");
                }
                true
            });
    }

    #[test]
    fn a_candidate_entry_takes_no_more_than_its_charge() {
        assert!(size_of::<Collectable>() as u64 <= CANDIDATE_CHARGE);
        assert!(size_of::<Handle>() as u64 <= WEAK_CHARGE);
    }

    #[test]
    fn an_object_prints_its_kind_slot_and_generation() {
        let handle = Handle::new(3, 1);
        let texts = [
            Collectable::Table(handle),
            Collectable::List(handle),
            Collectable::Tuple(handle),
            Collectable::Set(handle),
            Collectable::Function(handle),
            Collectable::Native(handle),
            Collectable::Cell(handle),
            Collectable::Thread(handle),
        ]
        .map(|object| object.to_string());
        assert_eq!(
            texts,
            [
                "table 3.1",
                "list 3.1",
                "tuple 3.1",
                "set 3.1",
                "function 3.1",
                "native 3.1",
                "cell 3.1",
                "thread 3.1"
            ]
        );
    }

    #[test]
    fn a_collection_prints_as_one_line() {
        let handle = Handle::new(12, 0);
        let mut collection = Collection {
            instruction: 152,
            before: 9400,
            after: 8200,
            freed: vec![Collectable::Table(handle), Collectable::Cell(handle)],
        };
        assert_eq!(
            collection.to_string(),
            "instruction 152: 9400 -> 8200 bytes, freed table 12.0 cell 12.0"
        );
        collection.freed.clear();
        assert_eq!(
            collection.to_string(),
            "instruction 152: 9400 -> 8200 bytes, freed nothing"
        );
    }

    #[test]
    fn a_full_list_drops_what_it_no_longer_needs_before_it_grows() {
        let mut list: Vec<u32> = Vec::with_capacity(4);
        // Room left: one more entry needs no change.
        assert_eq!(room_for_one(&mut list, |_| false), 1);
        list.extend([1, 2, 3, 4]);
        // Full of entries it keeps: it grows.
        assert_eq!(room_for_one(&mut list, |_| true), 5);
        list.reserve_exact(4);
        list.extend([5, 6, 7, 8]);
        // Full, and compacting leaves half: it keeps its capacity.
        assert_eq!(room_for_one(&mut list, |&entry| entry % 2 == 0), 5);
        assert_eq!(list, [2, 4, 6, 8]);
    }
}
