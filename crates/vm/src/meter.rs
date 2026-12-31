//! The count of a heap's bytes, and the rule by which its buffers grow. Both live here because they
//! decide together how much memory a state counts, the same way on every target (ADR-0021).

use std::cell::Cell;
use std::collections::{TryReserveError, VecDeque};
use std::hint;

use crate::Error;

/// The bytes that a meter asks the system for ahead of what it counts, so that small blocks, which
/// can't report a refusal, find memory: see [`Meter::admit`]. It is less than 128 KB, from which on
/// the C libraries of Linux give a freed block back to the system at once.
const SPARE: u64 = 96 << 10;

/// How far the count moves before the meter asks the system again: less than [`SPARE`], so that
/// some of what it got the last time is always left.
const STEP: u64 = 64 << 10;

/// Counts the bytes a heap holds, by the fixed charges of the memory spec's "Memory accounting".
///
/// The count never comes from `size_of`, `Vec::capacity`, or the allocator, so the same
/// allocations count the same bytes on every target and with every allocator. An [`Arena`]
/// charges an object's [`Object::CHARGE`] when it inserts the object, and takes it off the count
/// when it frees the object, and a buffer charges its capacity times the charge of each element.
///
/// It also keeps the total of every charge since it was made, refunds left out, which the loop
/// collector's schedule reads to tell how much a state has allocated since its last collection.
///
/// A meter may have a limit, the host's memory limit: [`Meter::admit`] refuses a charge that would
/// pass it, and each allocation asks before it allocates, so the count never passes the limit
/// (ADR-0014: the VM is the sandbox). A new meter has none.
///
/// Two more numbers take room under the limit, though the count leaves them out (ADR-0109: the
/// memory limit counts the slots a state keeps):
///
/// - [`Meter::kept`]: what the slots of freed objects counted, which an arena keeps for the next
///   objects, and the same for the entries of the tables that index objects;
/// - [`Meter::aside`]: the bytes of the buffers that the operations in progress hold.
///
/// A meter also makes sure that the system has a little more memory than the state takes, before
/// the state takes it, as [`Meter::admit`] describes.
///
/// [`Arena`]: crate::Arena
/// [`Object::CHARGE`]: crate::Object::CHARGE
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Meter {
    bytes: u64,
    allocated: u64,
    limit: u64,
    kept: u64,
    aside: u64,
    /// The count from which on the meter asks the system for [`SPARE`] bytes again.
    asked: Cell<u64>,
}

impl Default for Meter {
    /// Returns a meter that counts no bytes and has no limit, as [`Meter::new`] does.
    fn default() -> Self {
        Self::new()
    }
}

impl Meter {
    /// Returns a meter that counts no bytes and has no limit.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            bytes: 0,
            allocated: 0,
            limit: u64::MAX,
            kept: 0,
            aside: 0,
            asked: Cell::new(0),
        }
    }

    /// Returns the most bytes the meter lets its count reach: the host's memory limit, or
    /// `u64::MAX` for none.
    #[must_use]
    pub const fn limit(&self) -> u64 {
        self.limit
    }

    /// Sets the most bytes the meter lets its count reach, `u64::MAX` for no limit. A limit below
    /// the bytes counted already refuses every charge until enough are refunded.
    pub const fn set_limit(&mut self, limit: u64) {
        self.limit = limit;
    }

    /// Returns the bytes the meter can still charge before its count passes its limit, with
    /// [`Meter::kept`] and [`Meter::aside`] counted in, or `u64::MAX` less all three when it has
    /// none.
    #[must_use]
    pub const fn left(&self) -> u64 {
        self.limit
            .saturating_sub(self.bytes)
            .saturating_sub(self.kept)
            .saturating_sub(self.aside)
    }

    /// Checks that `bytes` more fit under the limit.
    ///
    /// # Errors
    ///
    /// Returns [`Error::MemoryLimit`] when they don't.
    const fn fit(&self, bytes: u64) -> Result<(), Error> {
        self.within(bytes, self.left())
    }

    /// Checks that `bytes` are at most `left`, what the limit leaves for them. Without a limit,
    /// any number fits, even one that stands for a size past `u64::MAX`, and the system decides.
    ///
    /// # Errors
    ///
    /// Returns [`Error::MemoryLimit`] when they are more.
    const fn within(&self, bytes: u64, left: u64) -> Result<(), Error> {
        if bytes > left && self.limit < u64::MAX {
            Err(Error::MemoryLimit { limit: self.limit })
        } else {
            Ok(())
        }
    }

    /// Checks that `bytes` more can be charged without the count passing the limit, which an
    /// allocation asks before it allocates.
    ///
    /// Each time the count has moved by 64 KB since the last time, it also asks the system for
    /// 96 KB, and gives them back. An allocation whose size a script decides reports it when the
    /// system refuses its memory, but a small one of a fixed size, such as the text of a number,
    /// can't, and ends the process. A script that fills the memory with small objects would sooner
    /// or later make one of those the first to be refused. Asked ahead, the system refuses here,
    /// where it is an error, while there is still memory for the small ones (ADR-0109).
    ///
    /// # Errors
    ///
    /// Returns [`Error::MemoryLimit`] when the charge would pass the limit, and
    /// [`Error::OutOfMemory`] when the system has no 96 KB left.
    pub fn admit(&self, bytes: u64) -> Result<(), Error> {
        // The count is at most `STEP` above or below where it was the last time.
        if self.asked.get().wrapping_sub(self.bytes) <= 2 * STEP {
            return self.fit(bytes);
        }
        self.fit(bytes)
            .and_then(|()| ask_system(SPARE))
            .map(|()| self.ask_later())
    }

    /// Notes that the system has [`SPARE`] bytes at the present count.
    fn ask_later(&self) {
        self.asked.set(self.bytes.saturating_add(STEP));
    }

    /// Lets the next charges have the memory that [`Meter::admit`] keeps for small blocks, until
    /// [`Meter::close_spare`] gets the note that this returns. It is for the message that memory
    /// has run out, which has to find some.
    pub(crate) fn open_spare(&self) -> u64 {
        let asked = self.asked.get();
        self.ask_later();
        asked
    }

    /// Ends what [`Meter::open_spare`] began, which returned `asked`.
    pub(crate) fn close_spare(&self, asked: u64) {
        self.asked.set(asked);
    }

    /// Checks, as [`Meter::admit`] does, that `bytes` more can be charged when `kept` of them are
    /// for room that is kept already, which the limit counts, so only the rest needs new room. The
    /// count itself stays within the limit too, even when a host has set one below what is kept.
    ///
    /// # Errors
    ///
    /// Returns the errors of [`Meter::admit`].
    pub(crate) fn admit_in(&self, bytes: u64, kept: u64) -> Result<(), Error> {
        self.within(bytes, self.limit.saturating_sub(self.bytes))?;
        self.admit(bytes.saturating_sub(kept))
    }

    /// Returns the bytes the meter counts.
    #[must_use]
    pub const fn bytes(&self) -> u64 {
        self.bytes
    }

    /// Returns the bytes that objects counted before they were freed, whose slots and entries the
    /// state keeps for the next ones: they take room under the limit, and count nothing else.
    #[must_use]
    pub const fn kept(&self) -> u64 {
        self.kept
    }

    /// Returns the bytes of the buffers that the operations in progress hold: they take room under
    /// the limit, and count nothing else.
    #[must_use]
    pub const fn aside(&self) -> u64 {
        self.aside
    }

    /// Returns the total of every charge since the meter was made, without its refunds: the bytes
    /// a state has allocated over its life. The total stops at `u64::MAX`.
    #[must_use]
    pub const fn allocated(&self) -> u64 {
        self.allocated
    }

    /// Adds `bytes` to the count, and to the total of charges.
    ///
    /// The count stops at `u64::MAX` bytes, 16 EiB, far more memory than any machine holds.
    pub const fn charge(&mut self, bytes: u64) {
        self.bytes = self.bytes.saturating_add(bytes);
        self.allocated = self.allocated.saturating_add(bytes);
    }

    /// Takes `bytes` off the count, which stops at 0.
    pub const fn refund(&mut self, bytes: u64) {
        self.bytes = self.bytes.saturating_sub(bytes);
    }

    /// Adds `bytes` to the count, as [`Meter::charge`] does, for an object that takes `kept` bytes
    /// of the room that was kept.
    pub(crate) const fn charge_in(&mut self, bytes: u64, kept: u64) {
        self.charge(bytes);
        self.kept = self.kept.saturating_sub(kept);
    }

    /// Takes `bytes` off the count, as [`Meter::refund`] does, for a slot or an entry whose room
    /// the state keeps for the next one, so the limit still counts them.
    pub(crate) const fn keep(&mut self, bytes: u64) {
        self.refund(bytes);
        self.kept = self.kept.saturating_add(bytes);
    }

    /// Sets `bytes` aside for a buffer that an operation holds, until [`Meter::give_back`] gives
    /// them back.
    ///
    /// # Errors
    ///
    /// Returns [`Error::MemoryLimit`], and sets nothing aside, when they would pass the limit.
    pub(crate) fn set_aside(&mut self, bytes: u64) -> Result<(), Error> {
        self.fit(bytes)
            .map(|()| self.aside = self.aside.saturating_add(bytes))
    }

    /// Gives back what was set aside since [`Meter::aside`] returned `before`.
    pub(crate) const fn give_back(&mut self, before: u64) {
        self.aside = before;
    }
}

/// The entries of a table that indexes objects, which keeps the room of an entry that goes for a
/// later one, as an arena keeps an object's slot. It counts those it has room for and doesn't hold.
#[derive(Debug, Default)]
pub(crate) struct Entries {
    spare: u64,
}

impl Entries {
    /// Returns the entries of an empty table.
    pub(crate) const fn new() -> Self {
        Self { spare: 0 }
    }

    /// Returns the bytes of kept room that the next entry takes: `each`, an entry's charge, or 0
    /// when it needs new room.
    pub(crate) const fn kept(&self, each: u64) -> u64 {
        if self.spare > 0 { each } else { 0 }
    }

    /// Counts one more entry, of `each` bytes.
    pub(crate) const fn add(&mut self, each: u64, meter: &mut Meter) {
        meter.charge_in(each, self.kept(each));
        self.spare = self.spare.saturating_sub(1);
    }

    /// Counts one entry less, of `each` bytes, whose room the table keeps.
    pub(crate) const fn remove(&mut self, each: u64, meter: &mut Meter) {
        meter.keep(each);
        self.spare = self.spare.saturating_add(1);
    }
}

/// Asks the system for `bytes` at once, and gives them back.
///
/// # Errors
///
/// Returns [`Error::OutOfMemory`] when it refuses them.
pub(crate) fn ask_system(bytes: u64) -> Result<(), Error> {
    let mut whole: Vec<u8> = Vec::new();
    let asked = whole.try_reserve_exact(usize::try_from(bytes).unwrap_or(usize::MAX));
    // The compiler may leave out an allocation that nothing looks at.
    hint::black_box(&whole);
    asked.map_err(Error::from)
}

/// The capacity a buffer takes when it first grows.
pub(crate) const MIN_CAPACITY: usize = 4;

/// Returns the bytes `len` elements count at `each` bytes apiece.
pub(crate) fn charge(len: usize, each: u64) -> u64 {
    u64::try_from(len).map_or(u64::MAX, |len| len.saturating_mul(each))
}

/// A growable buffer whose capacity the meter counts: a `Vec` or a `VecDeque`.
pub(crate) trait Buffer {
    /// Returns the number of elements in the buffer.
    fn len(&self) -> usize;
    /// Returns the number of elements the buffer has room for.
    fn capacity(&self) -> usize;
    /// Reserves room for exactly `additional` more elements than the buffer holds.
    fn try_reserve_exact(&mut self, additional: usize) -> Result<(), TryReserveError>;
}

impl<T> Buffer for Vec<T> {
    fn len(&self) -> usize {
        self.len()
    }

    fn capacity(&self) -> usize {
        self.capacity()
    }

    fn try_reserve_exact(&mut self, additional: usize) -> Result<(), TryReserveError> {
        self.try_reserve_exact(additional)
    }
}

impl<T> Buffer for VecDeque<T> {
    fn len(&self) -> usize {
        self.len()
    }

    fn capacity(&self) -> usize {
        self.capacity()
    }

    fn try_reserve_exact(&mut self, additional: usize) -> Result<(), TryReserveError> {
        self.try_reserve_exact(additional)
    }
}

/// Makes room in `buffer` for `len` elements, which is at most `max`, and charges `meter` `each`
/// bytes for each element of capacity it adds. A buffer with room already is left as it is; any
/// other grows by [`grown`]'s rule, or to `len` when that is more, and reserves exactly that
/// capacity, so a refused allocation is an error instead of an abort. The meter admits the charge
/// before the buffer grows, so a buffer that would pass the memory limit stays as it was.
pub(crate) fn reserve(
    buffer: &mut impl Buffer,
    len: usize,
    max: usize,
    each: u64,
    meter: &mut Meter,
) -> Result<(), Error> {
    let capacity = buffer.capacity();
    if len <= capacity {
        return Ok(());
    }
    let target = grown(capacity, max).map_or(len, |grown| grown.max(len));
    let added = charge(target - capacity, each);
    meter
        .admit(added)
        .and_then(|()| {
            buffer
                .try_reserve_exact(target - buffer.len())
                .map_err(Error::from)
        })
        .map(|()| meter.charge(added))
}

/// Returns the capacity that a full buffer of `capacity` elements grows to: twice its capacity, at
/// least [`MIN_CAPACITY`], and at most `max`. Returns `None` when `capacity` is already `max` or
/// more, so the buffer can't grow.
///
/// A buffer reserves exactly the capacity this returns, with `try_reserve_exact`, so it grows at
/// the same points on every target, and a refused allocation is an error instead of an abort.
pub(crate) fn grown(capacity: usize, max: usize) -> Option<usize> {
    (capacity < max).then(|| capacity.saturating_mul(2).max(MIN_CAPACITY).min(max))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_new_meter_counts_no_bytes() {
        assert_eq!(Meter::new().bytes(), 0);
        assert_eq!(Meter::default(), Meter::new());
        assert_eq!(Meter::new().limit(), u64::MAX);
    }

    #[test]
    fn a_limit_admits_charges_up_to_it_and_no_further() {
        let mut meter = Meter::new();
        meter.set_limit(100);
        meter.charge(60);
        assert_eq!(meter.left(), 40);
        assert_eq!(meter.admit(40), Ok(()));
        assert_eq!(meter.admit(41), Err(Error::MemoryLimit { limit: 100 }));
        // A limit below the count refuses every charge but nothing.
        meter.set_limit(50);
        assert_eq!(meter.left(), 0);
        assert_eq!(meter.admit(0), Ok(()));
        assert_eq!(meter.admit(1), Err(Error::MemoryLimit { limit: 50 }));
    }

    #[test]
    fn a_meter_without_a_limit_admits_every_size() {
        // Only the system refuses one, so a script never gets the error of a limit nobody set.
        let mut meter = Meter::new();
        meter.charge(100);
        assert_eq!(meter.left(), u64::MAX - 100);
        assert_eq!(meter.admit(u64::MAX), Ok(()));
        assert_eq!(meter.admit_in(u64::MAX, 10), Ok(()));
    }

    #[test]
    fn room_that_is_kept_counts_against_the_limit_alone() {
        let mut meter = Meter::new();
        meter.set_limit(100);
        meter.charge(60);
        meter.keep(40);
        assert_eq!((meter.bytes(), meter.kept(), meter.left()), (20, 40, 40));
        // A charge in kept room needs new room for the rest alone, and counts like any other.
        assert_eq!(meter.admit_in(80, 40), Ok(()));
        assert_eq!(
            meter.admit_in(81, 40),
            Err(Error::MemoryLimit { limit: 100 })
        );
        assert_eq!(
            meter.admit_in(41, 0),
            Err(Error::MemoryLimit { limit: 100 })
        );
        meter.charge_in(70, 40);
        assert_eq!((meter.bytes(), meter.kept(), meter.left()), (90, 0, 10));
        assert_eq!(meter.allocated(), 130);
    }

    #[test]
    fn a_limit_below_what_is_kept_still_bounds_the_count() {
        let mut meter = Meter::new();
        meter.charge(100);
        meter.keep(80);
        meter.set_limit(50);
        assert_eq!((meter.bytes(), meter.left()), (20, 0));
        assert_eq!(meter.admit_in(30, 80), Ok(()));
        assert_eq!(
            meter.admit_in(31, 80),
            Err(Error::MemoryLimit { limit: 50 })
        );
    }

    #[test]
    fn bytes_set_aside_count_against_the_limit_until_they_are_given_back() {
        let mut meter = Meter::new();
        meter.set_limit(100);
        meter.charge(20);
        assert_eq!(meter.set_aside(50), Ok(()));
        let before = meter.aside();
        assert_eq!(meter.set_aside(30), Ok(()));
        assert_eq!((meter.bytes(), meter.aside(), meter.left()), (20, 80, 0));
        assert_eq!(meter.set_aside(1), Err(Error::MemoryLimit { limit: 100 }));
        assert_eq!(meter.aside(), 80);
        meter.give_back(before);
        assert_eq!((meter.aside(), meter.left()), (50, 30));
        assert_eq!(meter.allocated(), 20);
    }

    #[test]
    fn the_system_is_asked_ahead_each_time_the_count_has_moved_by_64_kb() {
        let mut meter = Meter::new();
        // Nothing is asked before anything counts.
        assert_eq!(meter.admit(1), Ok(()));
        assert_eq!(meter.asked.get(), 0);
        meter.charge(1);
        assert_eq!(meter.admit(1), Ok(()));
        assert_eq!(meter.asked.get(), 1 + STEP);
        // Not again until the count passes that, or is as far below where it was.
        meter.charge(STEP);
        assert_eq!(meter.admit(1), Ok(()));
        assert_eq!(meter.asked.get(), 1 + STEP);
        meter.charge(1);
        assert_eq!(meter.admit(1), Ok(()));
        assert_eq!(meter.asked.get(), 2 + 2 * STEP);
        meter.refund(STEP);
        assert_eq!(meter.admit(1), Ok(()));
        assert_eq!(meter.asked.get(), 2 + 2 * STEP);
        meter.refund(1);
        assert_eq!(meter.admit(1), Ok(()));
        assert_eq!(meter.asked.get(), 1 + STEP);
        // A charge that the limit refuses asks for nothing.
        meter.charge(4 * STEP);
        meter.set_limit(1);
        assert_eq!(meter.admit(1), Err(Error::MemoryLimit { limit: 1 }));
        assert_eq!(meter.asked.get(), 1 + STEP);
    }

    #[test]
    fn what_may_have_the_spare_memory_asks_for_none() {
        let mut meter = Meter::new();
        meter.charge(4 * STEP);
        let asked = meter.open_spare();
        assert_eq!((asked, meter.asked.get()), (0, 5 * STEP));
        // The first charge after it asks the system again.
        meter.close_spare(asked);
        assert_eq!(meter.asked.get(), 0);
    }

    #[test]
    fn the_system_has_some_bytes_and_not_all_that_a_number_can_name() {
        assert_eq!(ask_system(SPARE), Ok(()));
        assert_eq!(ask_system(u64::MAX), Err(Error::OutOfMemory));
    }

    #[test]
    fn a_table_s_entries_keep_the_room_of_those_that_went() {
        let (mut entries, mut meter) = (Entries::new(), Meter::new());
        entries.add(32, &mut meter);
        entries.add(32, &mut meter);
        assert_eq!((meter.bytes(), meter.kept(), entries.kept(32)), (64, 0, 0));
        entries.remove(32, &mut meter);
        assert_eq!(
            (meter.bytes(), meter.kept(), entries.kept(32)),
            (32, 32, 32)
        );
        entries.add(32, &mut meter);
        assert_eq!((meter.bytes(), meter.kept(), entries.kept(32)), (64, 0, 0));
        assert_eq!(meter.allocated(), 96);
    }

    #[test]
    fn a_reservation_past_the_limit_leaves_the_buffer_as_it_was() {
        let (mut buffer, mut meter) = (Vec::<u64>::new(), Meter::new());
        meter.set_limit(32);
        reserve(&mut buffer, 1, 100, 8, &mut meter).unwrap();
        assert_eq!((buffer.capacity(), meter.bytes()), (4, 32));
        // Doubling to 8 would charge 32 more.
        assert_eq!(
            reserve(&mut buffer, 5, 100, 8, &mut meter),
            Err(Error::MemoryLimit { limit: 32 })
        );
        assert_eq!((buffer.capacity(), meter.bytes()), (4, 32));
        meter.set_limit(64);
        reserve(&mut buffer, 5, 100, 8, &mut meter).unwrap();
        assert_eq!((buffer.capacity(), meter.bytes()), (8, 64));
    }

    #[test]
    fn charges_and_refunds_add_up() {
        let mut meter = Meter::new();
        meter.charge(40);
        meter.charge(24);
        meter.refund(40);
        assert_eq!(meter.bytes(), 24);
        // The total of charges leaves the refund out.
        assert_eq!(meter.allocated(), 64);
    }

    #[test]
    fn the_count_stops_at_its_ends() {
        let mut meter = Meter::new();
        meter.refund(1);
        assert_eq!(meter.bytes(), 0);
        meter.charge(u64::MAX);
        meter.charge(1);
        assert_eq!((meter.bytes(), meter.allocated()), (u64::MAX, u64::MAX));
    }

    #[test]
    fn an_empty_buffer_grows_to_the_minimum_capacity() {
        assert_eq!(grown(0, usize::MAX), Some(MIN_CAPACITY));
        assert_eq!(grown(1, usize::MAX), Some(MIN_CAPACITY));
    }

    #[test]
    fn a_full_buffer_doubles() {
        assert_eq!(grown(4, usize::MAX), Some(8));
        assert_eq!(grown(1 << 20, usize::MAX), Some(1 << 21));
    }

    #[test]
    fn growth_stops_at_the_maximum() {
        assert_eq!(grown(6, 10), Some(10));
        assert_eq!(grown(0, 2), Some(2));
        assert_eq!(grown(usize::MAX - 1, usize::MAX), Some(usize::MAX));
    }

    #[test]
    fn a_reservation_grows_by_the_rule_and_charges_what_it_adds() {
        let (mut buffer, mut meter) = (Vec::<u64>::new(), Meter::new());
        reserve(&mut buffer, 1, 100, 8, &mut meter).unwrap();
        assert_eq!((buffer.capacity(), meter.bytes()), (4, 32));
        // Room enough already: nothing changes.
        reserve(&mut buffer, 4, 100, 8, &mut meter).unwrap();
        assert_eq!((buffer.capacity(), meter.bytes()), (4, 32));
        // Doubling gives 8, but 20 are asked for.
        reserve(&mut buffer, 20, 100, 8, &mut meter).unwrap();
        assert_eq!((buffer.capacity(), meter.bytes()), (20, 160));
        reserve(&mut buffer, 21, 30, 8, &mut meter).unwrap();
        assert_eq!((buffer.capacity(), meter.bytes()), (30, 240));
    }

    #[test]
    fn a_refused_reservation_charges_nothing() {
        let (mut buffer, mut meter) = (Vec::<u64>::new(), Meter::new());
        assert_eq!(
            reserve(&mut buffer, usize::MAX, usize::MAX, 8, &mut meter),
            Err(Error::OutOfMemory)
        );
        assert_eq!(meter.bytes(), 0);
    }

    #[test]
    fn charges_multiply_and_stop_at_the_maximum() {
        assert_eq!(charge(3, 16), 48);
        assert_eq!(charge(usize::MAX, 16), u64::MAX);
    }

    #[test]
    fn a_buffer_at_its_maximum_cannot_grow() {
        assert_eq!(grown(10, 10), None);
        assert_eq!(grown(11, 10), None);
        assert_eq!(grown(0, 0), None);
    }
}
