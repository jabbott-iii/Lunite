//! The register stack: the slots that hold every running Lua function's registers, and the
//! arguments and results of each call. It is a module of its own because every slot holds a
//! counted reference, so each write releases the value it replaces, and because the stack's
//! growth is counted and bounded like any other buffer's.

use std::mem;

use crate::error::keep_first;
use crate::meter::{self, Meter};
use crate::{Arenas, Error, Heap, Value};

/// The most slots the stack holds: PUC-Rio Lua 5.5.1's `LUAI_MAXSTACK`. A call that needs more
/// raises `stack overflow`, as PUC-Rio's does.
pub(crate) const MAX_SLOTS: usize = 1_000_000;

/// The slots the stack may hold past [`MAX_SLOTS`] while the error of an overflow is handled, for a
/// message handler or a `__close`: PUC-Rio Lua 5.5.1's `ERRORSTACKSIZE` less `LUAI_MAXSTACK`.
const ERROR_SLOTS: usize = 200;

/// The bytes each slot of the stack's capacity counts: a [`Value`].
const SLOT_CHARGE: u64 = 16;

/// The register stack of a state.
///
/// Its length is the end of the slots in use. Each slot below it holds a counted reference, `nil`
/// in a slot that holds nothing, and a slot past it holds nothing. Reading past the end gives
/// `nil`, and writing past it drops the value, so code that breaks the bytecode's rules can't make
/// the stack panic.
///
/// Every slot of its capacity holds a value, `nil` past the end, so a call that the capacity has
/// room for starts and ends by moving the end, without filling or emptying a buffer.
///
/// Once a call overflows it, the stack may hold 200 slots more, as PUC-Rio's grows to
/// `ERRORSTACKSIZE`, so that the error's message handler and `__close` calls can run, until
/// [`Stack::recover`] finds it back within its limit.
#[derive(Debug, Default)]
pub(crate) struct Stack {
    /// Every slot of the capacity. Each from `len` on holds `nil`.
    slots: Box<[Value]>,
    /// The end of the slots in use.
    len: usize,
    /// Whether a call overflowed the stack, so that it may hold [`ERROR_SLOTS`] more.
    overflowed: bool,
}

impl Stack {
    /// Returns an empty stack, which allocates nothing until it first grows.
    pub(crate) fn new() -> Self {
        Self::default()
    }

    /// Takes the room for handling an overflow back once the stack is within its limit again, as
    /// PUC-Rio's `luaD_shrinkstack` does after a protected call ends.
    pub(crate) fn recover(&mut self) {
        if self.len <= MAX_SLOTS {
            self.overflowed = false;
        }
    }

    /// Returns the slots in use, for the quick loop, which settles the references itself.
    #[inline(always)]
    pub(crate) fn in_use(&mut self) -> &mut [Value] {
        let len = self.len.min(self.slots.len());
        &mut self.slots[..len]
    }

    /// Returns the number of slots in use.
    pub(crate) const fn len(&self) -> usize {
        self.len
    }

    /// Returns the value in `slot`, without a reference of its own: `nil` past the end.
    pub(crate) fn get(&self, slot: usize) -> Value {
        self.slots.get(slot).copied().unwrap_or(Value::Nil)
    }

    /// Returns the `len` values from `start`, or as many of them as are in use.
    pub(crate) fn slice(&self, start: usize, len: usize) -> &[Value] {
        let start = start.min(self.len);
        let end = start.saturating_add(len).min(self.len);
        self.slots.get(start..end).unwrap_or(&[])
    }

    /// Makes the stack at least `len` slots long, filling the new slots with `nil`, and charges
    /// `meter` 16 bytes for each slot of capacity it adds. The capacity grows by the rule of the
    /// memory spec, or to `len` when that is more.
    ///
    /// # Errors
    ///
    /// Returns [`Error::StackOverflow`] when `len` is more than 1,000,000, and from then on lets
    /// the stack hold 200 slots more, until [`Stack::recover`]; past those it returns
    /// [`Error::ErrorInErrorHandling`]. Returns [`Error::MemoryLimit`] when the slots would pass
    /// the memory limit, and [`Error::OutOfMemory`] when the system refuses them.
    #[inline]
    pub(crate) fn ensure(&mut self, len: usize, meter: &mut Meter) -> Result<(), Error> {
        if len <= self.slots.len() && len <= MAX_SLOTS {
            self.len = self.len.max(len);
            return Ok(());
        }
        self.grow(len, meter)
    }

    /// Makes the stack at least `len` slots long, as [`Stack::ensure`] says, when that takes more
    /// capacity, or more slots than a stack has that no call overflowed.
    #[inline(never)]
    fn grow(&mut self, len: usize, meter: &mut Meter) -> Result<(), Error> {
        if len <= self.len {
            return Ok(());
        }
        let limit = if self.overflowed {
            MAX_SLOTS + ERROR_SLOTS
        } else {
            MAX_SLOTS
        };
        if len > limit {
            // An overflow while an overflow is handled is PUC-Rio's `luaD_errerr`.
            if self.overflowed {
                return Err(Error::ErrorInErrorHandling);
            }
            self.overflowed = true;
            return Err(Error::StackOverflow);
        }
        let mut slots = mem::take(&mut self.slots).into_vec();
        let reserved = meter::reserve(&mut slots, len, limit, SLOT_CHARGE, meter).map(|()| {
            slots.resize(slots.capacity(), Value::Nil);
            self.len = len;
        });
        self.slots = slots.into_boxed_slice();
        reserved
    }

    /// Puts `value`, a counted reference that the stack takes over, in `slot`, and releases the
    /// value the slot held. A slot past the end can't hold it, so `value` is released instead.
    #[inline]
    pub(crate) fn put(&mut self, slot: usize, value: Value, heap: &mut Heap) -> Result<(), Error> {
        let old = self.replace(slot, value);
        if old.is_object() {
            heap.release_object(old)
        } else {
            Ok(())
        }
    }

    /// Puts `value`, a counted reference that the stack takes over, in `slot`, and returns the
    /// value the slot held, with its counted reference. A slot past the end can't hold `value`, so
    /// it is returned instead.
    pub(crate) fn replace(&mut self, slot: usize, value: Value) -> Value {
        match self.in_use().get_mut(slot) {
            Some(place) => mem::replace(place, value),
            None => value,
        }
    }

    /// Ends the slots in use at `start`, then makes the stack at least `len` slots long, as
    /// [`Stack::truncate`] and [`Stack::ensure`] do, and returns whether it did. It stops at a value
    /// whose reference takes more than [`Heap::shed`] or [`Heap::shed_to_candidate`] does to drop,
    /// with each slot from `start` to that one emptied, and changes nothing when the stack has to
    /// grow.
    #[inline(always)]
    pub(crate) fn clear(&mut self, start: usize, len: usize, heap: &mut Heap) -> bool {
        let fits = len <= self.slots.len() && len <= MAX_SLOTS;
        if !fits || !self.empty(start, self.len, heap) {
            return false;
        }
        self.len = self.len.min(start).max(len);
        true
    }

    /// Releases the value of each slot from `start` to `end`, in order, until one takes more than
    /// [`Heap::shed`] or [`Heap::shed_to_candidate`] does, and returns whether none did.
    #[inline(always)]
    fn empty(&mut self, start: usize, end: usize, heap: &mut Heap) -> bool {
        for place in self.slots.get_mut(start..end).unwrap_or_default() {
            if place.is_object() && !heap.shed(*place) && !heap.shed_to_candidate(*place) {
                return false;
            }
            *place = Value::Nil;
        }
        true
    }

    /// Moves the `count` values from slot `from` down to slot `to`, in place of the values from
    /// there on, which it releases, and makes the stack `len` slots long, with `nil` in each slot
    /// after them, as a tail call does. Returns whether it did. It stops as [`Stack::clear`] does,
    /// with no value moved yet.
    #[inline(always)]
    pub(crate) fn shift_down(
        &mut self,
        from: usize,
        count: usize,
        to: usize,
        len: usize,
        heap: &mut Heap,
    ) -> bool {
        let end = from + count;
        let fits = len <= self.slots.len() && len <= MAX_SLOTS && end <= self.len;
        if !fits || !self.empty(to, from, heap) || !self.empty(end, self.len, heap) {
            return false;
        }
        for index in 0..count {
            self.slots[to + index] = mem::take(&mut self.slots[from + index]);
        }
        self.len = len.max(to + count);
        true
    }

    /// Returns the bytes an empty stack's capacity counts once it first grows.
    pub(crate) fn first_charge() -> u64 {
        meter::charge(meter::grown(0, MAX_SLOTS).unwrap_or(0), SLOT_CHARGE)
    }

    /// Returns the bytes the stack's capacity counts: 16 for each slot.
    pub(crate) fn charge(&self) -> u64 {
        meter::charge(self.slots.len(), SLOT_CHARGE)
    }

    /// Takes the value out of `slot`, leaving `nil`, with the counted reference it held: `nil`
    /// past the end.
    pub(crate) fn take(&mut self, slot: usize) -> Value {
        self.slots.get_mut(slot).map_or(Value::Nil, mem::take)
    }

    /// Takes the value out of `slot`, with the counted reference it held, and moves the values
    /// after it down one slot, so the stack ends one slot sooner. Past the end it changes nothing
    /// and gives `None`.
    pub(crate) fn remove(&mut self, slot: usize) -> Option<Value> {
        (slot < self.len).then(|| {
            self.in_use()[slot..].rotate_left(1);
            self.len -= 1;
            self.take(self.len)
        })
    }

    /// Ends the slots in use at `len`, releasing the value of each slot past it. A stack no
    /// longer than `len` is left as it is. Every value is released, even after one fails.
    #[inline]
    pub(crate) fn truncate(&mut self, len: usize, heap: &mut Heap) -> Result<(), Error> {
        let mut released = Ok(());
        for place in self.slots.get_mut(len..self.len).unwrap_or_default() {
            if place.is_object() {
                keep_first(&mut released, heap.release_object(*place));
            }
            *place = Value::Nil;
        }
        self.len = self.len.min(len);
        released
    }

    /// Puts `value`, a counted reference that the stack takes over, in a new slot at the end.
    ///
    /// # Errors
    ///
    /// Returns [`Error::StackOverflow`] or [`Error::OutOfMemory`] as [`Stack::ensure`] does, and
    /// [`Error::MemoryLimit`] when growing would pass the memory limit after a loop collection, and
    /// releases `value` then.
    #[inline]
    pub(crate) fn push(&mut self, value: Value, heap: &mut Heap) -> Result<(), Error> {
        let len = self.len;
        if len < MAX_SLOTS
            && let Some(place) = self.slots.get_mut(len)
        {
            *place = value;
            self.len = len + 1;
            return Ok(());
        }
        match heap.with_room(|heap| self.ensure(len + 1, &mut heap.meter)) {
            Ok(()) => self.put(len, value, heap),
            Err(error) => heap.release(value).and(Err(error)),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::rc::Rc;

    use lunite_testkit::{Config, Source};

    use super::*;
    use crate::Handle;

    #[test]
    fn a_slot_takes_the_size_of_a_value() {
        assert!(size_of::<Value>() as u64 <= SLOT_CHARGE);
    }

    #[test]
    fn the_stack_grows_by_the_rule_and_counts_its_capacity() {
        let (mut stack, mut heap) = (Stack::new(), Heap::with_seed(0));
        stack.ensure(3, &mut heap.meter).unwrap();
        assert_eq!((stack.len(), heap.bytes()), (3, 4 * SLOT_CHARGE));
        stack.ensure(2, &mut heap.meter).unwrap();
        assert_eq!(stack.len(), 3);
        stack.ensure(30, &mut heap.meter).unwrap();
        assert_eq!((stack.len(), heap.bytes()), (30, 30 * SLOT_CHARGE));
        assert_eq!(stack.slice(28, 5), [Value::Nil; 2]);
    }

    #[test]
    fn the_stack_stops_at_a_million_slots() {
        let (mut stack, mut heap) = (Stack::new(), Heap::with_seed(0));
        stack.ensure(MAX_SLOTS, &mut heap.meter).unwrap();
        assert_eq!(
            stack.ensure(MAX_SLOTS + 1, &mut heap.meter),
            Err(Error::StackOverflow)
        );
        // Handling the overflow may use 200 slots more, as PUC-Rio's `ERRORSTACKSIZE` does, and
        // no more.
        stack
            .ensure(MAX_SLOTS + ERROR_SLOTS, &mut heap.meter)
            .unwrap();
        assert_eq!(
            stack.ensure(MAX_SLOTS + ERROR_SLOTS + 1, &mut heap.meter),
            Err(Error::ErrorInErrorHandling)
        );
        // The room stays while the stack is past its limit, and goes once it is back.
        stack.recover();
        assert_eq!(stack.len(), MAX_SLOTS + ERROR_SLOTS);
        stack.truncate(MAX_SLOTS, &mut heap).unwrap();
        stack.recover();
        let string = heap.create_string(b"dropped").unwrap();
        let before = heap.bytes();
        assert_eq!(stack.push(string, &mut heap), Err(Error::StackOverflow));
        // The value pushed was released.
        assert!(heap.bytes() < before);
    }

    #[test]
    fn a_write_past_the_end_releases_the_value() {
        let (mut stack, mut heap) = (Stack::new(), Heap::with_seed(0));
        let string = heap.create_string(b"lost").unwrap();
        stack.put(5, string, &mut heap).unwrap();
        assert_eq!(heap.bytes(), 0);
        assert_eq!(stack.get(5), Value::Nil);
        assert_eq!(stack.take(5), Value::Nil);
        assert_eq!(stack.slice(7, 2), []);
    }

    #[test]
    fn a_write_past_the_end_leaves_a_slot_empty_that_the_capacity_has() {
        let (mut stack, mut heap) = (Stack::new(), Heap::with_seed(0));
        stack.ensure(1, &mut heap.meter).unwrap();
        let string = heap.create_string(b"lost").unwrap();
        stack.put(2, string, &mut heap).unwrap();
        assert_eq!(heap.bytes(), 4 * SLOT_CHARGE);
        stack.ensure(4, &mut heap.meter).unwrap();
        assert_eq!(stack.slice(0, 9), [Value::Nil; 4]);
    }

    #[test]
    fn a_slot_taken_out_of_the_stack_gives_its_value_and_moves_those_after_it_down() {
        let (mut stack, mut heap) = (Stack::new(), Heap::with_seed(0));
        let [one, two, three] = [1, 2, 3].map(Value::Integer);
        for value in [one, two, three] {
            stack.push(value, &mut heap).unwrap();
        }
        assert_eq!(stack.remove(1), Some(two));
        assert_eq!(stack.slice(0, 9), [one, three]);
        assert_eq!(stack.get(2), Value::Nil);
        // The slot past the end has nothing to give.
        assert_eq!(stack.remove(2), None);
        assert_eq!(stack.slice(0, 9), [one, three]);
    }

    /// What a test does to a [`Bench`], whose objects it names by their numbers.
    #[derive(Clone, Copy, Debug)]
    enum Step {
        /// Makes the stack at least this long.
        Ensure(usize),
        /// Puts an object in a slot.
        Put(usize, usize),
        /// Puts an object at the end.
        Push(usize),
        /// Takes a slot out of the stack.
        Remove(usize),
        /// Ends the stack at a slot, then makes it at least as long as the second number.
        Clear(usize, usize),
        /// Moves values down, as [`Stack::shift_down`] does with these numbers.
        ShiftDown(usize, usize, usize, usize),
        /// Drops the test's own reference to an object.
        Forget(usize),
    }

    impl Step {
        /// Chooses a step on a stack of about 10 slots.
        fn choose(source: &mut Source) -> Self {
            let mut below = |bound| usize::try_from(source.below(bound)).unwrap();
            let (object, slot, len) = (below(7), below(10), below(14));
            match below(16) {
                0 | 1 => Self::Ensure(len),
                2..=5 => Self::Put(slot, object),
                6 | 7 => Self::Push(object),
                8 => Self::Remove(slot),
                9..=11 => Self::Clear(slot, len),
                12..=14 => Self::ShiftDown(slot + below(4), below(4), slot, len),
                _ => Self::Forget(object),
            }
        }
    }

    /// Which functions a test's steps use.
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    enum Path {
        /// Those of the quick loop, and then the general ones for what these leave.
        Quick,
        /// The general ones alone.
        General,
    }

    /// A stack with a heap, and the values that a test puts in it.
    struct Bench {
        stack: Stack,
        heap: Heap,
        /// One of them is in another, and one names no live object. The test holds a reference to
        /// each that it hasn't forgotten, which is `nil` then.
        objects: [Value; 7],
    }

    impl Bench {
        fn new() -> Self {
            let mut heap = Heap::with_seed(0);
            let [inner, outer] = [(); 2].map(|()| heap.new_table(0, 1).unwrap());
            let text = heap.create_string(b"text").unwrap();
            heap.table_set(outer, text, Value::Table(inner)).unwrap();
            let objects = [
                Value::Integer(1),
                text,
                Value::Table(inner),
                Value::Table(outer),
                heap.create_list(1).unwrap(),
                heap.create_userdata(Rc::new(()), 0).unwrap(),
                Value::Table(Handle::new(1_000, 0)),
            ];
            Self {
                stack: Stack::new(),
                heap,
                objects,
            }
        }

        /// Returns `object` with a reference more, which one that is gone can't have.
        fn copy(&mut self, object: usize) -> Value {
            let value = self.objects[object];
            self.heap.increment(value).map_or(value, |()| value)
        }

        /// Takes `step`, and returns the first error of a reference that it dropped.
        fn take(&mut self, step: Step, path: Path) -> Result<(), Error> {
            let quick = path == Path::Quick;
            match step {
                Step::Ensure(len) => self.stack.ensure(len, &mut self.heap.meter),
                Step::Put(slot, object) => {
                    let value = self.copy(object);
                    self.stack.put(slot, value, &mut self.heap)
                }
                Step::Push(object) => {
                    let value = self.copy(object);
                    self.stack.push(value, &mut self.heap)
                }
                Step::Remove(slot) => {
                    let value = self.stack.remove(slot).unwrap_or(Value::Nil);
                    self.heap.release(value)
                }
                Step::Clear(start, len) => {
                    if quick && self.stack.clear(start, len, &mut self.heap) {
                        return Ok(());
                    }
                    let released = self.stack.truncate(start, &mut self.heap);
                    self.stack.ensure(len, &mut self.heap.meter).and(released)
                }
                Step::ShiftDown(from, count, to, len) => {
                    if quick && self.stack.shift_down(from, count, to, len, &mut self.heap) {
                        return Ok(());
                    }
                    let mut released = Ok(());
                    for index in 0..count {
                        let value = self.stack.take(from + index);
                        let put = self.stack.put(to + index, value, &mut self.heap);
                        keep_first(&mut released, put);
                    }
                    keep_first(
                        &mut released,
                        self.stack.truncate(to + count, &mut self.heap),
                    );
                    let len = len.max(to + count);
                    self.stack.ensure(len, &mut self.heap.meter).and(released)
                }
                Step::Forget(object) => self.heap.release(mem::take(&mut self.objects[object])),
            }
        }
    }

    #[test]
    fn the_quick_steps_leave_the_stack_and_its_heap_as_the_general_ones_do() {
        Config::default().with_cases(2_000).assert(
            |source| -> Vec<Step> {
                let steps = source.below(40);
                (0..steps).map(|_| Step::choose(source)).collect()
            },
            |steps| {
                let (mut quick, mut general) = (Bench::new(), Bench::new());
                for &step in steps {
                    let taken = quick.take(step, Path::Quick);
                    assert_eq!(taken, general.take(step, Path::General), "{step:?}");
                    let texts = [&quick, &general]
                        .map(|bench| format!("{:?} {:?}", bench.stack, bench.heap));
                    assert_eq!(texts[0], texts[1], "{step:?}");
                }
                true
            },
        );
    }

    #[test]
    fn a_quick_step_stops_at_the_first_value_that_takes_more_than_a_count_to_drop() {
        let (mut stack, mut heap) = (Stack::new(), Heap::with_seed(0));
        let (one, two, three) = (Value::Integer(1), Value::Integer(2), Value::Integer(3));
        for value in [one, two, three] {
            stack.push(value, &mut heap).unwrap();
        }
        // Neither changes anything when the stack has to grow, or for values past its end.
        assert!(!stack.clear(0, 5, &mut heap));
        assert!(!stack.shift_down(1, 2, 0, 5, &mut heap));
        assert!(!stack.shift_down(2, 2, 0, 1, &mut heap));
        assert_eq!(stack.slice(0, 9), [one, two, three]);
        assert!(stack.shift_down(1, 2, 0, 3, &mut heap));
        assert_eq!(stack.slice(0, 9), [two, three, Value::Nil]);
        assert!(stack.shift_down(1, 1, 0, 0, &mut heap));
        assert_eq!(stack.slice(0, 9), [three]);
        assert!(stack.clear(1, 3, &mut heap));
        assert!(stack.clear(1, 2, &mut heap));
        assert_eq!(stack.slice(0, 9), [three, Value::Nil]);
        // The stack holds the only reference to the string, which frees it.
        let text = heap.create_string(b"text").unwrap();
        for stops in [false, true] {
            stack.truncate(0, &mut heap).unwrap();
            heap.increment(text).unwrap();
            if stops {
                heap.release(text).unwrap();
            }
            for value in [one, text, three] {
                stack.push(value, &mut heap).unwrap();
            }
            assert_eq!(stack.clear(0, 1, &mut heap), !stops);
        }
        assert_eq!(stack.slice(0, 9), [Value::Nil, text, three]);
        assert!(!stack.shift_down(2, 1, 0, 1, &mut heap));
        assert_eq!(stack.slice(0, 9), [Value::Nil, text, three]);
        assert_eq!(stack.truncate(0, &mut heap), Ok(()));
        assert_eq!(heap.bytes(), stack.charge());
    }

    #[test]
    fn a_stack_lets_go_of_every_value_past_its_end_although_one_is_gone() {
        let (mut stack, mut heap) = (Stack::new(), Heap::with_seed(0));
        let gone = [1_000, 2_000].map(|index| Handle::new(index, 0));
        let text = heap.create_string(b"text").unwrap();
        for value in [Value::Table(gone[0]), text, Value::Table(gone[1])] {
            stack.push(value, &mut heap).unwrap();
        }
        let first = Err(Error::StaleHandle(gone[0]));
        assert_eq!(stack.truncate(0, &mut heap), first);
        assert_eq!((stack.len(), stack.get(1)), (0, Value::Nil));
        assert_eq!(heap.bytes(), stack.charge());
    }
}
