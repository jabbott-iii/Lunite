//! Arenas: the growable arrays of slots that hold a heap's objects, one arena for each kind of
//! object, with the handles that name the objects and the counts of references to them.

use std::cell::Cell;
use std::fmt;
use std::mem::size_of;
use std::num::NonZeroU32;

use crate::Error;
use crate::meter::{self, Meter};

/// Names an object in an [`Arena`]: the index of its slot, and the generation the slot had when the
/// object was inserted.
///
/// A slot's generation goes up by one each time the slot is freed, so a handle made for an object
/// that has since been freed no longer matches its slot. The arena returns
/// [`Error::StaleHandle`] for such a handle, never another object.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
#[repr(Rust, packed(4))]
pub struct Handle(
    /// The index, in the low half, and the generation, in the high half. It is one word, not two
    /// halves, so that a handle is always written and read whole: a processor that reads 8 bytes
    /// right after it wrote them as two halves waits until both reach its cache (M6.7). It is
    /// aligned to 4 bytes, as two halves would be, so that a handle beside a smaller field, as in
    /// the lists of the loop collector, leaves no gap of 4 bytes between them.
    u64,
);

impl Handle {
    /// Returns the handle of the object that was inserted in the slot with `index` when the slot
    /// had `generation`.
    pub(crate) const fn new(index: u32, generation: u32) -> Self {
        let ([a, b, c, d], [e, f, g, h]) = (index.to_le_bytes(), generation.to_le_bytes());
        Self(u64::from_le_bytes([a, b, c, d, e, f, g, h]))
    }

    /// Returns the index of the slot.
    pub(crate) const fn index(self) -> u32 {
        let [a, b, c, d, ..] = self.0.to_le_bytes();
        u32::from_le_bytes([a, b, c, d])
    }

    /// Returns the generation the slot had.
    pub(crate) const fn generation(self) -> u32 {
        let [.., e, f, g, h] = self.0.to_le_bytes();
        u32::from_le_bytes([e, f, g, h])
    }
}

impl fmt::Debug for Handle {
    /// Writes the index and the generation, as if they were the handle's fields.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Handle")
            .field("index", &self.index())
            .field("generation", &self.generation())
            .finish()
    }
}

/// A kind of object that an [`Arena`] holds.
pub trait Object {
    /// The bytes an object of this kind counts in a [`Meter`] from its insertion until it is freed,
    /// its slot included.
    ///
    /// The memory spec sets each kind's charge, no smaller than the slot that holds the object.
    /// [`Arena::new`] checks that at compile time, so a kind whose charge is too small doesn't
    /// build.
    const CHARGE: u64;
}

/// The most slots an arena holds. Each index fits a handle's 32 bits, and each index plus one fits
/// a link of the free and dying lists.
const MAX_SLOTS: usize = u32::MAX as usize;

/// The bit of a slot's `collector` field that says its object has an entry in its heap's table of
/// object IDs. The loop collector's own values stay below it (ADR-0054: object IDs).
pub(crate) const IDENTIFIED: u32 = 1 << 31;

/// One slot of an arena.
///
/// A slot is in one of three states:
///
/// - live: `object` holds an object, and `count` is its number of references, 1 or more. `link`
///   is `None`, unless the object is marked for finalization: then it is the position plus one of
///   the object's entry in its heap's list of marks. `collector` is the loop collector's: 0, or
///   1 when the object is in its heap's list of candidates, or during a collection the position
///   plus 2 of the object's entry in the collector's table; its top bit, [`IDENTIFIED`], is set
///   apart from those when the object has an ID. It changes through a shared reference, so that
///   the collector marks the objects that another one refers to while it reads that one;
/// - dying: `object` holds an object whose count reached 0, `count` is 0, and `link` is the next
///   slot of the arena's dying list;
/// - free: `object` is `None`, `count` is 0, and `link` is the next slot of the free list, unless
///   the slot is retired.
#[derive(Debug)]
struct Slot<T> {
    generation: u32,
    count: u32,
    link: Option<NonZeroU32>,
    collector: Cell<u32>,
    object: Option<T>,
}

/// What a decrement left of an object, for its heap to settle: [`Arena::decrement_counted`]
/// returns it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Left {
    /// The count reached 0, and the object joined its arena's dying list.
    Dying,
    /// The object was marked for finalization and this was its last reference: it lost its mark
    /// and kept its count, which the heap's queue of pending finalizers takes over.
    Queued,
    /// The count is still above 0, and the object isn't in its heap's list of candidates yet.
    Candidate,
    /// The count is still above 0, and the object is in the list of candidates already, or its
    /// count stays at `u32::MAX`.
    Held,
}

/// A growable array of slots that holds objects of one kind, each with a count of the references to
/// it.
///
/// [`Arena::insert`] puts an object in a slot with a count of 1 and returns its [`Handle`].
/// [`Arena::increment`] and [`Arena::decrement`] change the count, and an object whose count
/// reaches 0 joins the arena's dying list, from which [`Arena::take_dying`] frees it. The
/// [`Arenas`] trait walks the dying lists of a heap's arenas, so freeing an object frees what only
/// it referred to, without recursion.
///
/// The free list hands out the slot freed last first, so the same sequence of insertions and frees
/// always gives the same slots and the same handles. A slot whose generation reaches `u32::MAX` is
/// retired instead of freed: no handle ever names it again, so a stale handle never matches a
/// reused slot.
///
/// # Example
///
/// ```
/// use lunite_vm::{Arena, Error, Meter, Object};
///
/// # fn main() -> Result<(), Error> {
/// struct Point(i32, i32);
///
/// impl Object for Point {
///     const CHARGE: u64 = 32;
/// }
///
/// let mut meter = Meter::new();
/// let mut points = Arena::new();
/// let point = points.insert(Point(3, 4), &mut meter)?;
/// assert_eq!(points.get(point)?.0, 3);
/// assert_eq!(meter.bytes(), 32);
///
/// // A second reference, then both dropped: the point is freed, and its handle goes stale.
/// points.increment(point)?;
/// points.decrement(point)?;
/// points.decrement(point)?;
/// assert!(points.take_dying(&mut meter).is_some());
/// assert_eq!(points.get(point).err(), Some(Error::StaleHandle(point)));
/// assert_eq!(meter.bytes(), 0);
/// # Ok(())
/// # }
/// ```
///
/// [`Arenas`]: crate::Arenas
#[derive(Debug)]
pub struct Arena<T> {
    slots: Vec<Slot<T>>,
    free: Option<NonZeroU32>,
    dying: Option<NonZeroU32>,
    len: usize,
}

impl<T: Object> Arena<T> {
    /// Returns an empty arena, which allocates nothing until its first insertion.
    ///
    /// It fails to compile for a kind whose [`Object::CHARGE`] is smaller than the slot that holds
    /// an object of that kind:
    ///
    /// ```compile_fail,E0080
    /// use lunite_vm::{Arena, Object};
    ///
    /// struct Big([u64; 8]);
    ///
    /// impl Object for Big {
    ///     // Smaller than the slot that holds a `Big`, which holds its 64 bytes and more.
    ///     const CHARGE: u64 = 64;
    /// }
    ///
    /// let arena: Arena<Big> = Arena::new();
    /// ```
    #[must_use]
    pub const fn new() -> Self {
        const {
            assert!(
                size_of::<Slot<T>>() as u64 <= T::CHARGE,
                "an object's charge is smaller than its slot"
            );
        }
        Self {
            slots: Vec::new(),
            free: None,
            dying: None,
            len: 0,
        }
    }

    /// Returns the number of objects the arena holds, live or dying.
    #[must_use]
    pub const fn len(&self) -> usize {
        self.len
    }

    /// Returns whether the arena holds no object.
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.len == 0
    }

    /// Returns the bytes of the room kept for freed objects that the next object takes: its charge
    /// when a slot is free, or 0 when the arena has to grow.
    pub(crate) const fn kept(&self) -> u64 {
        if self.free.is_some() { T::CHARGE } else { 0 }
    }

    /// Checks that `meter` has room for one more object whose parts count `parts` bytes, on top of
    /// its own charge. An object that takes a free slot needs new room for its parts alone,
    /// because the limit counts the slot already (ADR-0109).
    ///
    /// # Errors
    ///
    /// Returns the errors of [`Meter::admit`].
    pub(crate) fn admit(&self, parts: u64, meter: &Meter) -> Result<(), Error> {
        meter.admit_in(T::CHARGE.saturating_add(parts), self.kept())
    }

    /// Puts `object` in a slot with a count of 1, charges [`Object::CHARGE`] to `meter`, and
    /// returns the object's handle.
    ///
    /// The slot freed last is reused first. When no slot is free, the arena grows by the rule of
    /// the memory spec, reserving exactly the slots it needs, and the reservation's failure is
    /// returned instead of aborting the process.
    ///
    /// # Errors
    ///
    /// Returns [`Error::MemoryLimit`] when the charge would pass the meter's limit, and
    /// [`Error::OutOfMemory`] when the arena can't grow: the system refused the allocation, or the
    /// arena already holds `u32::MAX` slots. `object` is dropped then, and the references it holds
    /// aren't released.
    pub fn insert(&mut self, object: T, meter: &mut Meter) -> Result<Handle, Error> {
        self.admit(0, meter)?;
        let kept = self.kept();
        let placed = match self.free {
            Some(link) => Ok(self.reuse(link, object)),
            None => self.push(object),
        };
        placed.inspect(|_| {
            meter.charge_in(T::CHARGE, kept);
            self.len += 1;
        })
    }

    /// Returns the live object `handle` names.
    ///
    /// # Errors
    ///
    /// Returns [`Error::StaleHandle`] when `handle` names no live object.
    pub fn get(&self, handle: Handle) -> Result<&T, Error> {
        match live(&self.slots, handle) {
            Ok(Slot {
                object: Some(object),
                ..
            }) => Ok(object),
            _ => Err(Error::StaleHandle(handle)),
        }
    }

    /// Returns the live object `handle` names, to change it.
    ///
    /// # Errors
    ///
    /// Returns [`Error::StaleHandle`] when `handle` names no live object.
    pub fn get_mut(&mut self, handle: Handle) -> Result<&mut T, Error> {
        match live_mut(&mut self.slots, handle) {
            Ok(Slot {
                object: Some(object),
                ..
            }) => Ok(object),
            _ => Err(Error::StaleHandle(handle)),
        }
    }

    /// Returns the live object `handle` names, as [`Arena::get`] does, or `None` when it names
    /// none, for the paths of the interpreter that leave an error to the general code.
    #[inline(always)]
    pub(crate) fn find(&self, handle: Handle) -> Option<&T> {
        find(&self.slots, handle).and_then(|slot| slot.object.as_ref())
    }

    /// Returns the live object `handle` names, to change it, or `None` when it names none, as
    /// [`Arena::find`] does.
    #[inline(always)]
    pub(crate) fn find_mut(&mut self, handle: Handle) -> Option<&mut T> {
        find_mut(&mut self.slots, handle).and_then(|slot| slot.object.as_mut())
    }

    /// Returns the live object `handle` names, if it names one that has one reference left.
    #[inline]
    pub(crate) fn find_last(&self, handle: Handle) -> Option<&T> {
        find(&self.slots, handle)
            .filter(|slot| slot.count == 1)
            .and_then(|slot| slot.object.as_ref())
    }

    /// Adds one to the count of the live object `handle` names, as [`Arena::increment`] does, and
    /// returns whether it names one.
    #[inline(always)]
    pub(crate) fn retain(&mut self, handle: Handle) -> bool {
        find_mut(&mut self.slots, handle)
            .map(|slot| slot.count = slot.count.saturating_add(1))
            .is_some()
    }

    /// Takes one from the count of the live object `handle` names when that leaves nothing else to
    /// do, and returns whether it did: the count stays above 0, and the object is in its heap's
    /// list of candidates for the loop collector already. What is left otherwise, such as freeing
    /// the object, is [`Arena::decrement_counted`]'s.
    #[inline(always)]
    pub(crate) fn shed(&mut self, handle: Handle) -> bool {
        self.shed_when(handle, |field| field != 0)
    }

    /// Takes one from the count of the live object `handle` names, as [`Arena::shed`] does, in an
    /// arena whose objects refer to nothing, so that none is ever a candidate.
    #[inline(always)]
    pub(crate) fn shed_leaf(&mut self, handle: Handle) -> bool {
        self.shed_when(handle, |_| true)
    }

    /// Takes one from the count of the live object `handle` names, as [`Arena::shed`] does, and sets
    /// the loop collector's field of its slot, which has to be 0, to `mark`: the caller has room to
    /// record the object as a candidate, and does that next.
    #[inline(always)]
    pub(crate) fn shed_marked(&mut self, handle: Handle, mark: u32) -> bool {
        let shed = self.shed_when(handle, |field| field == 0);
        if shed && let Some(slot) = find_mut(&mut self.slots, handle) {
            slot.collector.set(slot.collector.get() | mark);
        }
        shed
    }

    /// Takes one from the count of the live object `handle` names, as [`Arena::shed`] does, when
    /// `settled` says of the loop collector's field of its slot that the object needs no record.
    #[inline(always)]
    fn shed_when(&mut self, handle: Handle, settled: impl FnOnce(u32) -> bool) -> bool {
        match find_mut(&mut self.slots, handle) {
            Some(slot)
                if (2..u32::MAX).contains(&slot.count)
                    && settled(slot.collector.get() & !IDENTIFIED) =>
            {
                slot.count -= 1;
                true
            }
            _ => false,
        }
    }

    /// Returns the number of references to the live object `handle` names.
    ///
    /// # Errors
    ///
    /// Returns [`Error::StaleHandle`] when `handle` names no live object.
    pub fn count(&self, handle: Handle) -> Result<u32, Error> {
        live(&self.slots, handle).map(|slot| slot.count)
    }

    /// Adds one to the count of the live object `handle` names.
    ///
    /// A count that reaches `u32::MAX` stays there, and its object is freed only with the arena.
    /// The memory limit keeps a state from getting there, because four billion references take
    /// at least 64 GB.
    ///
    /// # Errors
    ///
    /// Returns [`Error::StaleHandle`] when `handle` names no live object.
    pub fn increment(&mut self, handle: Handle) -> Result<(), Error> {
        live_mut(&mut self.slots, handle).map(|slot| slot.count = slot.count.saturating_add(1))
    }

    /// Takes one from the count of the live object `handle` names. An object whose count reaches 0
    /// joins the arena's dying list, and stays in its slot until [`Arena::take_dying`] frees it;
    /// [`Arenas::release`] does both.
    ///
    /// A count at `u32::MAX` stays there, as [`Arena::increment`] says.
    ///
    /// # Errors
    ///
    /// Returns [`Error::StaleHandle`] when `handle` names no live object.
    ///
    /// [`Arenas::release`]: crate::Arenas::release
    pub fn decrement(&mut self, handle: Handle) -> Result<(), Error> {
        let slot = live_mut(&mut self.slots, handle)?;
        match slot.count {
            u32::MAX => {}
            1 => {
                slot.count = 0;
                slot.link = self.dying;
                self.dying = link_to(handle.index());
            }
            count => slot.count = count - 1,
        }
        Ok(())
    }

    /// Takes one from the count of the live object `handle` names, as [`Arena::decrement`] does,
    /// and returns what that left. An object marked for finalization whose last reference this is
    /// loses its mark and keeps its count instead, which the heap's queue of pending finalizers
    /// takes over. An object whose count stays above 0 may now be part of a loop that nothing else
    /// reaches, so the heap records it as a candidate for the loop collector, unless it is one
    /// already.
    ///
    /// # Errors
    ///
    /// Returns [`Error::StaleHandle`] when `handle` names no live object.
    pub(crate) fn decrement_counted(&mut self, handle: Handle) -> Result<Left, Error> {
        let slot = live_mut(&mut self.slots, handle)?;
        Ok(match (slot.count, slot.link) {
            (u32::MAX, _) => Left::Held,
            (1, Some(_)) => {
                slot.link = None;
                Left::Queued
            }
            (1, None) => {
                slot.count = 0;
                slot.link = self.dying;
                self.dying = link_to(handle.index());
                Left::Dying
            }
            (count, _) => {
                slot.count = count - 1;
                if slot.collector.get() & !IDENTIFIED == 0 {
                    Left::Candidate
                } else {
                    Left::Held
                }
            }
        })
    }

    /// Returns the loop collector's field of the live object `handle` names, as [`Slot`] describes
    /// it, without the bit of [`IDENTIFIED`], or `None` when `handle` names no live object.
    pub(crate) fn collector(&self, handle: Handle) -> Option<u32> {
        live(&self.slots, handle)
            .ok()
            .map(|slot| slot.collector.get() & !IDENTIFIED)
    }

    /// Sets the loop collector's field of the live object `handle` names to `value`, which is below
    /// [`IDENTIFIED`], keeping that bit as it was.
    ///
    /// # Errors
    ///
    /// Returns [`Error::StaleHandle`] when `handle` names no live object.
    pub(crate) fn set_collector(&self, handle: Handle, value: u32) -> Result<(), Error> {
        live(&self.slots, handle).map(|slot| {
            slot.collector
                .set(slot.collector.get() & IDENTIFIED | value);
        })
    }

    /// Marks the live object `handle` names as having an entry in its heap's table of object IDs,
    /// and returns whether it had none before. `room` says whether the table has room for a new
    /// entry: an object without one is marked only when it has.
    ///
    /// # Errors
    ///
    /// Returns [`Error::StaleHandle`] when `handle` names no live object, and the error of `room`
    /// when the object has no entry yet.
    pub(crate) fn identify(
        &mut self,
        handle: Handle,
        room: Result<(), Error>,
    ) -> Result<bool, Error> {
        live_mut(&mut self.slots, handle).and_then(|slot| {
            if slot.collector.get() & IDENTIFIED == 0 {
                room.map(|()| {
                    slot.collector.set(slot.collector.get() | IDENTIFIED);
                    true
                })
            } else {
                Ok(false)
            }
        })
    }

    /// Frees the live object `handle` names at once, whatever its count, as the loop collector
    /// frees an object that only loops keep alive: takes its [`Object::CHARGE`] off `meter`'s
    /// count, and returns it, so the caller can release the references it held, with whether it had
    /// an object ID, so the caller can remove its entry. Its slot goes to the free list as
    /// [`Arena::take_dying`] sends one, and every handle to it goes stale.
    ///
    /// # Errors
    ///
    /// Returns [`Error::StaleHandle`] when `handle` names no live object.
    pub(crate) fn take_live(
        &mut self,
        handle: Handle,
        meter: &mut Meter,
    ) -> Result<(T, bool), Error> {
        live_mut(&mut self.slots, handle)?;
        let slot = &mut self.slots[slot_index(handle.index())];
        let identified = slot.collector.get() & IDENTIFIED != 0;
        slot.count = 0;
        slot.link = None;
        slot.collector.set(0);
        if let Some(generation) = slot.generation.checked_add(1) {
            slot.generation = generation;
            slot.link = self.free;
            self.free = link_to(handle.index());
        }
        meter.keep(T::CHARGE);
        self.len -= 1;
        slot.object
            .take()
            .map(|object| (object, identified))
            .ok_or(Error::StaleHandle(handle))
    }

    /// Marks the live object `handle` names for finalization, with its entry at `position` in its
    /// heap's list of marks. A position below `u32::MAX` names the entry; [`Arena::mark_of`]
    /// gives it back.
    ///
    /// # Errors
    ///
    /// Returns [`Error::StaleHandle`] when `handle` names no live object.
    pub(crate) fn mark(&mut self, handle: Handle, position: u32) -> Result<(), Error> {
        live_mut(&mut self.slots, handle).map(|slot| slot.link = link_to(position))
    }

    /// Takes away the mark for finalization of the live object `handle` names, if it has one.
    ///
    /// # Errors
    ///
    /// Returns [`Error::StaleHandle`] when `handle` names no live object.
    pub(crate) fn unmark(&mut self, handle: Handle) -> Result<(), Error> {
        live_mut(&mut self.slots, handle).map(|slot| slot.link = None)
    }

    /// Returns the position of the entry in its heap's list of marks of the object `handle` names,
    /// or `None` when it names no live object or one that isn't marked for finalization.
    pub(crate) fn mark_of(&self, handle: Handle) -> Option<u32> {
        live(&self.slots, handle)
            .ok()
            .and_then(|slot| slot.link)
            .map(|link| link.get() - 1)
    }

    /// Returns whether `handle` names a live object, one whose count is above 0.
    pub(crate) fn is_live(&self, handle: Handle) -> bool {
        live(&self.slots, handle).is_ok()
    }

    /// Returns the number of slots, live or free, which a walk over every live object looks at.
    pub(crate) const fn slots(&self) -> usize {
        self.slots.len()
    }

    /// Returns every live object with its handle, in the order of their slots.
    pub(crate) fn live_objects(&self) -> impl Iterator<Item = (Handle, &T)> {
        // An arena holds fewer than `u32::MAX` slots, so each index fits.
        self.slots.iter().zip(0..).filter_map(|(slot, index)| {
            slot.object
                .as_ref()
                .filter(|_| slot.count > 0)
                .map(|object| (Handle::new(index, slot.generation), object))
        })
    }

    /// Frees the object that joined the dying list last, takes its [`Object::CHARGE`] off `meter`'s
    /// count, and returns it, so the caller can release the references it held. Returns `None` when
    /// no object is dying.
    ///
    /// The slot's generation goes up by one, so every handle to the object goes stale, and the slot
    /// joins the free list, unless its generation has reached `u32::MAX`, which retires it. Either
    /// way the arena keeps the slot, so the meter's limit still counts it, as [`Meter::kept`] says.
    #[inline]
    pub fn take_dying(&mut self, meter: &mut Meter) -> Option<T> {
        let link = self.dying?;
        let slot = &mut self.slots[index_of(link)];
        self.dying = slot.link;
        slot.link = None;
        slot.collector.set(0);
        if let Some(generation) = slot.generation.checked_add(1) {
            slot.generation = generation;
            slot.link = self.free;
            self.free = Some(link);
        }
        meter.keep(T::CHARGE);
        self.len -= 1;
        slot.object.take()
    }

    /// Returns the handle of the object that [`Arena::take_dying`] frees next, when it has an
    /// object ID, so the caller can remove its entry.
    #[inline]
    pub(crate) fn dying_id(&self) -> Option<Handle> {
        self.dying.and_then(|link| {
            let slot = &self.slots[index_of(link)];
            (slot.collector.get() & IDENTIFIED != 0)
                .then(|| Handle::new(link.get() - 1, slot.generation))
        })
    }

    /// Frees the object that joined the dying list last, as [`Arena::take_dying`] does, and returns
    /// it with its handle when it had an object ID, as [`Arena::dying_id`] gives it.
    #[inline]
    pub(crate) fn take_dying_identified(
        &mut self,
        meter: &mut Meter,
    ) -> Option<(T, Option<Handle>)> {
        let id = self.dying_id();
        self.take_dying(meter).map(|object| (object, id))
    }

    /// Puts `object` in the free slot `link` names, which the free list's head always does.
    fn reuse(&mut self, link: NonZeroU32, object: T) -> Handle {
        let slot = &mut self.slots[index_of(link)];
        self.free = slot.link;
        slot.link = None;
        slot.count = 1;
        slot.object = Some(object);
        Handle::new(link.get() - 1, slot.generation)
    }

    /// Puts `object` in a new slot at the end of the arena, growing it first when it is full.
    fn push(&mut self, object: T) -> Result<Handle, Error> {
        self.reserve().map(|()| {
            let index = u32::try_from(self.slots.len()).unwrap_or(u32::MAX);
            self.slots.push(Slot {
                generation: 0,
                count: 1,
                link: None,
                collector: Cell::new(0),
                object: Some(object),
            });
            Handle::new(index, 0)
        })
    }

    /// Makes room for one more slot, growing the arena when it is full.
    fn reserve(&mut self) -> Result<(), Error> {
        if self.slots.len() < self.slots.capacity() {
            Ok(())
        } else {
            self.grow()
        }
    }

    /// Makes sure that a slot is still free once the next object has its own, growing the arena
    /// when fewer than two are: for the arena of the strings, which must take the message `not
    /// enough memory` when the system has none left.
    ///
    /// # Errors
    ///
    /// Returns [`Error::OutOfMemory`] when the arena can't grow, as [`Arena::insert`] does.
    pub(crate) fn reserve_two(&mut self) -> Result<(), Error> {
        let freed = self.free.map_or(0, |link| {
            1 + usize::from(self.slots[index_of(link)].link.is_some())
        });
        if freed + self.slots.capacity() - self.slots.len() < 2 {
            self.grow()
        } else {
            Ok(())
        }
    }

    /// Makes room for more slots, reserving exactly the capacity of the growth rule.
    fn grow(&mut self) -> Result<(), Error> {
        let len = self.slots.len();
        // An arena that holds `MAX_SLOTS` can't grow. Asking for `usize::MAX` more slots fails
        // without allocating, so that case returns the same error as a refused allocation.
        let additional = meter::grown(self.slots.capacity(), MAX_SLOTS)
            .map_or(usize::MAX, |capacity| capacity - len);
        self.slots
            .try_reserve_exact(additional)
            .map_err(Error::from)
    }
}

impl<T: Object> Default for Arena<T> {
    /// Returns an empty arena, as [`Arena::new`] does.
    fn default() -> Self {
        Self::new()
    }
}

/// Returns the slot `handle` names, if it holds a live object of the handle's generation.
#[inline]
fn find<T>(slots: &[Slot<T>], handle: Handle) -> Option<&Slot<T>> {
    slots
        .get(slot_index(handle.index()))
        .filter(|slot| slot.generation == handle.generation() && slot.count > 0)
}

/// Returns the slot `handle` names, to change it, if it holds a live object of the handle's
/// generation.
#[inline]
fn find_mut<T>(slots: &mut [Slot<T>], handle: Handle) -> Option<&mut Slot<T>> {
    slots
        .get_mut(slot_index(handle.index()))
        .filter(|slot| slot.generation == handle.generation() && slot.count > 0)
}

/// Returns the slot [`find`] does, or an error that names `handle`.
///
/// It makes the error only when it returns one, as [`live_mut`] and the callers of both do: an
/// [`Error`] may own memory, so dropping an unused one runs code, on every access to an object.
fn live<T>(slots: &[Slot<T>], handle: Handle) -> Result<&Slot<T>, Error> {
    match find(slots, handle) {
        Some(slot) => Ok(slot),
        None => Err(Error::StaleHandle(handle)),
    }
}

/// Returns the slot [`find_mut`] does, or an error that names `handle`.
fn live_mut<T>(slots: &mut [Slot<T>], handle: Handle) -> Result<&mut Slot<T>, Error> {
    match find_mut(slots, handle) {
        Some(slot) => Ok(slot),
        None => Err(Error::StaleHandle(handle)),
    }
}

/// Returns the position in an arena's slots of the slot with `index`. Every target Lunite runs
/// on has a `usize` of 32 bits or more, so the index always fits; on one without, the position is
/// past the end, and the handle is stale.
fn slot_index(index: u32) -> usize {
    usize::try_from(index).unwrap_or(usize::MAX)
}

/// Returns the link to the slot with `index`, for the free and dying lists. An index is below
/// `MAX_SLOTS`, so the index plus one is never 0.
fn link_to(index: u32) -> Option<NonZeroU32> {
    NonZeroU32::new(index.wrapping_add(1))
}

/// Returns the position in an arena's slots of the slot `link` names.
fn index_of(link: NonZeroU32) -> usize {
    slot_index(link.get() - 1)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An object that holds a number, to tell objects apart.
    #[derive(Debug, PartialEq, Eq)]
    struct Thing(u8);

    impl Object for Thing {
        const CHARGE: u64 = 20;
    }

    /// Inserts `Thing(value)` and returns its handle.
    fn insert(arena: &mut Arena<Thing>, meter: &mut Meter, value: u8) -> Handle {
        arena.insert(Thing(value), meter).unwrap()
    }

    /// Drops the only reference to `handle` and frees its object, which it returns.
    fn free(arena: &mut Arena<Thing>, meter: &mut Meter, handle: Handle) -> Option<Thing> {
        arena.decrement(handle).unwrap();
        arena.take_dying(meter)
    }

    #[test]
    fn the_charge_covers_the_slot() {
        assert_eq!(size_of::<Slot<Thing>>(), 20);
        assert!(size_of::<Slot<Thing>>() as u64 <= Thing::CHARGE);
    }

    #[test]
    fn a_handle_is_one_word_that_gives_its_index_and_generation_back() {
        assert_eq!((size_of::<Handle>(), align_of::<Handle>()), (8, 4));
        for index in [0, 1, 255, 256, 0x0403_0201, u32::MAX] {
            for generation in [0, 1, 0x0807_0605, u32::MAX] {
                let handle = Handle::new(index, generation);
                assert_eq!((handle.index(), handle.generation()), (index, generation));
            }
        }
        assert_eq!(
            format!("{:?}", Handle::new(3, 7)),
            "Handle { index: 3, generation: 7 }"
        );
    }

    #[test]
    fn a_default_arena_is_empty() {
        let arena = Arena::<Thing>::default();
        assert!(arena.is_empty());
        assert_eq!(arena.len(), 0);
        assert_eq!(arena.slots.capacity(), 0);
    }

    #[test]
    fn slots_are_handed_out_in_order_with_generation_zero() {
        let (mut arena, mut meter) = (Arena::new(), Meter::new());
        let handles: Vec<Handle> = (0..5).map(|n| insert(&mut arena, &mut meter, n)).collect();
        let expected: Vec<Handle> = (0..5).map(|index| Handle::new(index, 0)).collect();
        assert_eq!(handles, expected);
    }

    #[test]
    fn the_slot_of_a_freed_object_is_kept_for_the_next_one() {
        let (mut arena, mut meter) = (Arena::new(), Meter::new());
        meter.set_limit(60);
        let first = insert(&mut arena, &mut meter, 0);
        insert(&mut arena, &mut meter, 1);
        assert_eq!((meter.bytes(), meter.kept(), arena.kept()), (40, 0, 0));
        free(&mut arena, &mut meter, first);
        // The limit still counts the slot, so freeing the object left no more room than before.
        assert_eq!((meter.bytes(), meter.kept(), arena.kept()), (20, 20, 20));
        assert_eq!(meter.left(), 20);
        // The next object takes the slot, and needs new room for its parts alone.
        assert_eq!(arena.admit(20, &meter), Ok(()));
        assert_eq!(
            arena.admit(21, &meter),
            Err(Error::MemoryLimit { limit: 60 })
        );
        insert(&mut arena, &mut meter, 2);
        assert_eq!((meter.bytes(), meter.kept(), arena.kept()), (40, 0, 0));
        assert_eq!(arena.admit(0, &meter), Ok(()));
        assert_eq!(
            arena.admit(1, &meter),
            Err(Error::MemoryLimit { limit: 60 })
        );
    }

    #[test]
    fn a_full_limit_lets_an_object_take_a_freed_slot_and_no_other() {
        let (mut arena, mut meter) = (Arena::new(), Meter::new());
        meter.set_limit(40);
        let refused = Err(Error::MemoryLimit { limit: 40 });
        let first = insert(&mut arena, &mut meter, 0);
        insert(&mut arena, &mut meter, 1);
        assert_eq!(arena.insert(Thing(2), &mut meter), refused);
        free(&mut arena, &mut meter, first);
        assert_eq!(insert(&mut arena, &mut meter, 3).index(), first.index());
        assert_eq!(arena.insert(Thing(4), &mut meter), refused);
        assert_eq!((arena.len(), meter.bytes()), (2, 40));
    }

    #[test]
    fn a_retired_slot_stays_kept_though_no_object_takes_it() {
        let (mut arena, mut meter) = (Arena::new(), Meter::new());
        insert(&mut arena, &mut meter, 0);
        arena.slots[0].generation = u32::MAX;
        let last = Handle::new(0, u32::MAX);
        free(&mut arena, &mut meter, last);
        assert_eq!((meter.bytes(), meter.kept(), arena.kept()), (0, 20, 0));
        // The next object needs a new slot, and the limit counts both.
        meter.set_limit(39);
        assert_eq!(
            arena.insert(Thing(1), &mut meter),
            Err(Error::MemoryLimit { limit: 39 })
        );
        meter.set_limit(40);
        insert(&mut arena, &mut meter, 1);
        assert_eq!((meter.bytes(), meter.kept(), meter.left()), (20, 20, 0));
    }

    #[test]
    fn a_slot_can_be_left_for_the_object_after_the_next() {
        let (mut arena, mut meter) = (Arena::new(), Meter::new());
        arena.reserve_two().unwrap();
        assert_eq!(arena.slots.capacity(), 4);
        let handles = [0, 1].map(|n| insert(&mut arena, &mut meter, n));
        arena.reserve_two().unwrap();
        insert(&mut arena, &mut meter, 2);
        assert_eq!(arena.slots.capacity(), 4);
        // One slot is left, and the next object would take it.
        arena.reserve_two().unwrap();
        assert_eq!(arena.slots.capacity(), 8);
        for n in 3..8 {
            insert(&mut arena, &mut meter, n);
        }
        // A free slot is as good as one that no object has had yet.
        free(&mut arena, &mut meter, handles[0]).unwrap();
        free(&mut arena, &mut meter, handles[1]).unwrap();
        arena.reserve_two().unwrap();
        assert_eq!(arena.slots.capacity(), 8);
        insert(&mut arena, &mut meter, 8);
        arena.reserve_two().unwrap();
        assert_eq!(arena.slots.capacity(), 16);
    }

    #[test]
    fn the_arena_grows_by_the_growth_rule() {
        let (mut arena, mut meter) = (Arena::new(), Meter::new());
        insert(&mut arena, &mut meter, 0);
        assert_eq!(arena.slots.capacity(), 4);
        for n in 1..5 {
            insert(&mut arena, &mut meter, n);
        }
        assert_eq!(arena.slots.capacity(), 8);
    }

    #[test]
    fn freed_slots_are_reused_last_in_first_out() {
        let (mut arena, mut meter) = (Arena::new(), Meter::new());
        let [a, b, _, d] = [0, 1, 2, 3].map(|n| insert(&mut arena, &mut meter, n));
        for handle in [b, d, a] {
            free(&mut arena, &mut meter, handle);
        }
        let reused = [10, 11, 12].map(|n| insert(&mut arena, &mut meter, n));
        let expected = [0, 3, 1].map(|index| Handle::new(index, 1));
        assert_eq!(reused, expected);
        assert_eq!(arena.slots.len(), 4);
    }

    #[test]
    fn the_object_that_died_last_is_freed_first() {
        let (mut arena, mut meter) = (Arena::new(), Meter::new());
        let handles = [0, 1, 2].map(|n| insert(&mut arena, &mut meter, n));
        for handle in handles {
            arena.decrement(handle).unwrap();
        }
        let freed = [(); 4].map(|()| arena.take_dying(&mut meter));
        assert_eq!(
            freed,
            [Some(Thing(2)), Some(Thing(1)), Some(Thing(0)), None]
        );
    }

    #[test]
    fn a_slot_is_retired_once_its_generation_reaches_the_maximum() {
        let (mut arena, mut meter) = (Arena::new(), Meter::new());
        let first = insert(&mut arena, &mut meter, 0);
        free(&mut arena, &mut meter, first);
        arena.slots[0].generation = u32::MAX - 1;

        let second = insert(&mut arena, &mut meter, 1);
        assert_eq!(second, Handle::new(0, u32::MAX - 1));
        free(&mut arena, &mut meter, second);
        let last = insert(&mut arena, &mut meter, 2);
        assert_eq!(last, Handle::new(0, u32::MAX));

        assert_eq!(free(&mut arena, &mut meter, last), Some(Thing(2)));
        assert_eq!(arena.free, None);
        assert_eq!(arena.get(last), Err(Error::StaleHandle(last)));
        let next = insert(&mut arena, &mut meter, 3);
        assert_eq!(next, Handle::new(1, 0));
        assert_eq!(arena.get(last), Err(Error::StaleHandle(last)));
        assert_eq!(meter.bytes(), Thing::CHARGE);
    }

    #[test]
    fn a_count_at_the_maximum_stays_there() {
        let (mut arena, mut meter) = (Arena::new(), Meter::new());
        let handle = insert(&mut arena, &mut meter, 0);
        arena.slots[0].count = u32::MAX - 1;
        arena.increment(handle).unwrap();
        arena.increment(handle).unwrap();
        assert_eq!(arena.count(handle), Ok(u32::MAX));
        arena.decrement(handle).unwrap();
        assert_eq!(arena.count(handle), Ok(u32::MAX));
        assert_eq!(arena.take_dying(&mut meter), None);
        assert_eq!(arena.get(handle), Ok(&Thing(0)));
    }

    #[test]
    fn a_marked_object_keeps_its_last_reference_and_loses_its_mark() {
        let (mut arena, mut meter) = (Arena::new(), Meter::new());
        let handle = insert(&mut arena, &mut meter, 0);
        arena.increment(handle).unwrap();
        arena.mark(handle, 7).unwrap();
        assert_eq!(arena.mark_of(handle), Some(7));
        assert_eq!(arena.decrement_counted(handle), Ok(Left::Candidate));
        assert_eq!(arena.mark_of(handle), Some(7));
        assert_eq!(arena.decrement_counted(handle), Ok(Left::Queued));
        assert_eq!((arena.count(handle), arena.mark_of(handle)), (Ok(1), None));
        // Unmarked now, its last reference frees it.
        assert_eq!(arena.decrement_counted(handle), Ok(Left::Dying));
        assert_eq!(arena.take_dying(&mut meter), Some(Thing(0)));
        assert!(!arena.is_live(handle));
        assert_eq!(arena.mark_of(handle), None);
        assert_eq!(
            arena.decrement_counted(handle),
            Err(Error::StaleHandle(handle))
        );
        assert_eq!(arena.mark(handle, 0), Err(Error::StaleHandle(handle)));
        assert_eq!(arena.unmark(handle), Err(Error::StaleHandle(handle)));
    }

    #[test]
    fn an_unmarked_object_dies_with_its_last_reference() {
        let (mut arena, mut meter) = (Arena::new(), Meter::new());
        let handle = insert(&mut arena, &mut meter, 1);
        arena.mark(handle, 0).unwrap();
        arena.unmark(handle).unwrap();
        assert!(arena.is_live(handle));
        assert_eq!(arena.decrement_counted(handle), Ok(Left::Dying));
        assert_eq!(arena.take_dying(&mut meter), Some(Thing(1)));
    }

    #[test]
    fn a_decrement_that_leaves_a_count_says_whether_the_object_is_a_candidate() {
        let (mut arena, mut meter) = (Arena::new(), Meter::new());
        let handle = insert(&mut arena, &mut meter, 2);
        for _ in 0..3 {
            arena.increment(handle).unwrap();
        }
        assert_eq!(arena.decrement_counted(handle), Ok(Left::Candidate));
        arena.set_collector(handle, 1).unwrap();
        assert_eq!(arena.collector(handle), Some(1));
        assert_eq!(arena.decrement_counted(handle), Ok(Left::Held));
        // A count at the maximum never changes, so the object is never a candidate.
        arena.slots[0].count = u32::MAX;
        arena.set_collector(handle, 0).unwrap();
        assert_eq!(arena.decrement_counted(handle), Ok(Left::Held));
        assert_eq!(arena.count(handle), Ok(u32::MAX));
    }

    #[test]
    fn a_quick_path_finds_and_counts_only_a_live_object() {
        let (mut arena, mut meter) = (Arena::new(), Meter::new());
        let handle = insert(&mut arena, &mut meter, 8);
        assert_eq!(arena.find(handle), Some(&Thing(8)));
        assert_eq!(arena.find_mut(handle), Some(&mut Thing(8)));
        assert!(arena.retain(handle));
        assert_eq!(arena.count(handle), Ok(2));
        // A count at the maximum stays there.
        arena.slots[0].count = u32::MAX;
        assert!(arena.retain(handle));
        assert_eq!(arena.count(handle), Ok(u32::MAX));
        arena.slots[0].count = 1;
        // An object that is dying isn't live, nor is one that has been freed.
        arena.decrement(handle).unwrap();
        for freed in [false, true] {
            assert_eq!(arena.find(handle), None);
            assert_eq!(arena.find_mut(handle), None);
            assert!(!arena.retain(handle));
            assert!(!arena.shed(handle));
            assert_eq!(arena.take_dying(&mut meter).is_none(), freed);
        }
        assert_eq!(arena.find(Handle::new(1, 0)), None);
    }

    #[test]
    fn a_quick_path_lets_go_of_a_reference_only_when_nothing_else_is_left_to_do() {
        let (mut arena, mut meter) = (Arena::new(), Meter::new());
        let handle = insert(&mut arena, &mut meter, 9);
        let count = |arena: &Arena<Thing>| arena.count(handle).unwrap();
        // The last reference frees the object, which the quick path leaves to the general code.
        assert!(!arena.shed(handle));
        assert!(!arena.shed_leaf(handle));
        assert!(!arena.shed_marked(handle, 1));
        assert_eq!(count(&arena), 1);
        for _ in 0..4 {
            arena.increment(handle).unwrap();
        }
        // An object that isn't a candidate yet has to be recorded as one, whatever its ID says.
        arena.identify(handle, Ok(())).unwrap();
        assert!(!arena.shed(handle));
        assert_eq!(count(&arena), 5);
        assert!(arena.shed_leaf(handle));
        assert!(arena.shed_marked(handle, 1));
        assert_eq!(arena.slots[0].collector.get(), IDENTIFIED | 1);
        // One that is a candidate isn't recorded again.
        assert!(!arena.shed_marked(handle, 1));
        assert_eq!(count(&arena), 3);
        assert!(arena.shed(handle));
        assert_eq!(count(&arena), 2);
        // A count at the maximum never changes, and the one before it does.
        for (at, sheds) in [(u32::MAX, false), (u32::MAX - 1, true)] {
            arena.slots[0].count = at;
            assert_eq!(arena.shed(handle), sheds);
            arena.slots[0].count = at;
            assert_eq!(arena.shed_leaf(handle), sheds);
            arena.slots[0].count = at;
            arena.set_collector(handle, 0).unwrap();
            assert_eq!(arena.shed_marked(handle, 1), sheds);
            assert_eq!(count(&arena), at - u32::from(sheds));
            arena.set_collector(handle, 1).unwrap();
        }
    }

    #[test]
    fn taking_a_live_object_frees_its_slot_whatever_its_count() {
        let (mut arena, mut meter) = (Arena::new(), Meter::new());
        let handle = insert(&mut arena, &mut meter, 3);
        arena.increment(handle).unwrap();
        arena.set_collector(handle, 5).unwrap();
        assert_eq!(arena.take_live(handle, &mut meter), Ok((Thing(3), false)));
        assert_eq!((arena.len(), meter.bytes()), (0, 0));
        assert_eq!(arena.collector(handle), None);
        assert_eq!(
            arena.take_live(handle, &mut meter),
            Err(Error::StaleHandle(handle))
        );
        assert_eq!(
            arena.set_collector(handle, 1),
            Err(Error::StaleHandle(handle))
        );
        // The slot is free, its field cleared, and the next object reuses it.
        let next = insert(&mut arena, &mut meter, 4);
        assert_eq!((next, arena.collector(next)), (Handle::new(0, 1), Some(0)));
        // A slot at the last generation is retired instead.
        arena.slots[0].generation = u32::MAX;
        let last = Handle::new(0, u32::MAX);
        assert_eq!(arena.take_live(last, &mut meter), Ok((Thing(4), false)));
        assert_eq!(arena.free, None);
    }

    #[test]
    fn an_object_with_an_id_keeps_its_flag_apart_from_the_collector_s_field() {
        let (mut arena, mut meter) = (Arena::new(), Meter::new());
        let handle = insert(&mut arena, &mut meter, 5);
        // Without room for an entry, the object stays without a flag.
        assert_eq!(
            arena.identify(handle, Err(Error::OutOfMemory)),
            Err(Error::OutOfMemory)
        );
        assert_eq!(arena.slots[0].collector.get(), 0);
        assert_eq!(arena.identify(handle, Ok(())), Ok(true));
        // An object with an entry needs no room for one.
        assert_eq!(arena.identify(handle, Err(Error::OutOfMemory)), Ok(false));
        // The collector reads and writes its own field as if the flag weren't there.
        assert_eq!(arena.collector(handle), Some(0));
        arena.increment(handle).unwrap();
        assert_eq!(arena.decrement_counted(handle), Ok(Left::Candidate));
        arena.set_collector(handle, 7).unwrap();
        assert_eq!(arena.collector(handle), Some(7));
        assert_eq!(arena.slots[0].collector.get(), IDENTIFIED | 7);
        arena.set_collector(handle, 0).unwrap();
        assert_eq!(arena.slots[0].collector.get(), IDENTIFIED);
        // Freeing the object says it had an ID, and names it by the handle it had.
        assert_eq!(arena.decrement_counted(handle), Ok(Left::Dying));
        assert_eq!(
            arena.take_dying_identified(&mut meter),
            Some((Thing(5), Some(handle)))
        );
        assert_eq!(arena.take_dying_identified(&mut meter), None);
        // The slot's next object has no ID until it is given one.
        let next = insert(&mut arena, &mut meter, 6);
        arena.decrement(next).unwrap();
        assert_eq!(
            arena.take_dying_identified(&mut meter),
            Some((Thing(6), None))
        );
        let live = insert(&mut arena, &mut meter, 7);
        arena.identify(live, Ok(())).unwrap();
        assert_eq!(arena.take_live(live, &mut meter), Ok((Thing(7), true)));
        assert_eq!(arena.identify(live, Ok(())), Err(Error::StaleHandle(live)));
    }

    #[test]
    fn links_name_the_slot_after_their_index() {
        assert_eq!(link_to(0).map(index_of), Some(0));
        assert_eq!(
            link_to(u32::MAX - 1).map(index_of),
            Some(slot_index(u32::MAX - 1))
        );
    }
}
