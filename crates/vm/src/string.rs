//! Strings: the heap's immutable byte strings, and the intern table that keeps one copy of each
//! short string, so that two short strings with the same bytes share one handle and compare by
//! handle. It is a module of its own because a string's life touches both the arena that holds it
//! and the intern table that finds it.

use std::mem;

use crate::hash::Key;
use crate::meter::{self, Entries, Meter};
use crate::work::{Work, byte_units};
use crate::{Arena, Error, Handle, Object};

/// The longest string the heap interns, in bytes, as the VM spec sets.
pub(crate) const SHORT_MAX: usize = 40;

/// The bytes the intern table counts for each string it holds: four thirds of a bucket of 24
/// bytes, the buckets each entry takes when the table is fullest, at 3/4.
pub(crate) const ENTRY_CHARGE: u64 = 32;

/// The most buckets the intern table holds: the largest power of two a `usize` holds, so the
/// growth rule keeps every capacity a power of two.
const MAX_BUCKETS: usize = 1 << (usize::BITS - 1);

/// An immutable byte string in the heap.
#[derive(Debug)]
struct Str {
    bytes: Box<[u8]>,
    /// The hash of `bytes` under the heap's key: computed when a short string is made, and when a
    /// long one is first hashed.
    hash: Option<u64>,
}

impl Object for Str {
    /// The slot that holds a string takes 48 bytes on a 64-bit target, and fewer on a 32-bit one.
    /// Its bytes count 1 each on top of this.
    const CHARGE: u64 = 48;
}

impl Str {
    /// Returns the hash the intern table files the string under: its hash, if it is short.
    fn interned_hash(&self) -> Option<u64> {
        self.hash.filter(|_| self.bytes.len() <= SHORT_MAX)
    }
}

/// The heap's strings: the arena that holds them, and the intern table of the short ones.
///
/// Every live short string has one entry in the intern table, and every entry names a live short
/// string. A short string leaves the table when its last reference is dropped, before its arena
/// frees it, so making a string with its bytes then makes a new one.
///
/// A slot of the arena is always left for one more string, the message that the system has no
/// memory left, which [`Strings::create_refusal`] makes: a script may fill the memory with
/// strings, and the arena then can't grow for the message either.
#[derive(Debug)]
pub(crate) struct Strings {
    arena: Arena<Str>,
    interned: Interned,
    /// The entries of the intern table, as the meter counts them.
    entries: Entries,
}

impl Strings {
    /// Returns an empty store of strings, which allocates nothing until its first string.
    pub(crate) const fn new() -> Self {
        Self {
            arena: Arena::new(),
            interned: Interned {
                buckets: Vec::new(),
                len: 0,
            },
            entries: Entries::new(),
        }
    }

    /// Returns a counted reference to a string with `bytes`. A short string that a live one already
    /// has gets that one, with one more reference; any other gets a new string.
    ///
    /// A new string charges its object's charge and 1 for each byte, and a new short string 32
    /// more for its entry in the intern table, each admitted by `meter` before anything is
    /// allocated. Each probe step past the first in the intern table counts one unit of `work`.
    pub(crate) fn create(
        &mut self,
        bytes: &[u8],
        key: Key,
        meter: &mut Meter,
        work: &mut Work,
    ) -> Result<Handle, Error> {
        if bytes.len() > SHORT_MAX {
            return self
                .make_long_room(bytes.len(), meter)
                .and_then(|()| insert(&mut self.arena, bytes, None, meter));
        }
        self.intern(bytes, key, Reserve::Keep, meter, work)
    }

    /// Returns a counted reference to the short string with `bytes`, as [`Strings::create`] does,
    /// for the message that the system has no memory left. The string takes the slot that the arena
    /// keeps for it, and a bucket of the quarter that the intern table leaves empty when the table
    /// can't grow either, so it needs memory for its own bytes alone.
    pub(crate) fn create_refusal(
        &mut self,
        bytes: &[u8],
        key: Key,
        meter: &mut Meter,
        work: &mut Work,
    ) -> Result<Handle, Error> {
        self.intern(bytes, key, Reserve::Use, meter, work)
    }

    /// Returns a counted reference to the short string with `bytes`, a new one when no live one has
    /// them, which does with the room for the message of a refusal what `reserve` says.
    fn intern(
        &mut self,
        bytes: &[u8],
        key: Key,
        reserve: Reserve,
        meter: &mut Meter,
        work: &mut Work,
    ) -> Result<Handle, Error> {
        let hash = key.hash(bytes);
        match self.interned.find(&self.arena, hash, bytes, work) {
            Some(handle) => self.arena.increment(handle).map(|()| handle),
            // The table makes room before the string exists, so that a refused allocation leaves
            // no string without its entry.
            None => meter
                .admit_in(
                    string_charge(bytes.len()).saturating_add(ENTRY_CHARGE),
                    self.arena.kept() + self.entries.kept(ENTRY_CHARGE),
                )
                .and_then(|()| self.make_room(reserve, work))
                .and_then(|()| insert(&mut self.arena, bytes, Some(hash), meter))
                .inspect(|&handle| {
                    self.interned.insert(Entry { hash, handle }, work);
                    self.entries.add(ENTRY_CHARGE, meter);
                }),
        }
    }

    /// Makes room for one more short string, in the intern table and in the arena.
    fn make_room(&mut self, reserve: Reserve, work: &mut Work) -> Result<(), Error> {
        let table = self.interned.reserve(work);
        match reserve {
            Reserve::Keep => table.and_then(|()| self.arena.reserve_two()),
            Reserve::Use => self.interned.squeeze(table),
        }
    }

    /// Makes room for one more long string, of `length` bytes, under the limit and in the arena.
    fn make_long_room(&mut self, length: usize, meter: &Meter) -> Result<(), Error> {
        self.arena
            .admit(byte_charge(length), meter)
            .and_then(|()| self.arena.reserve_two())
    }

    /// Returns a counted reference to a string whose bytes are `buffer`'s, longer than
    /// [`SHORT_MAX`], which it takes over, so that a result that was built in a buffer isn't
    /// copied. The string charges what [`Strings::create`] charges. `buffer` stays as it was when
    /// `meter` or the system refuses the string, so that the caller can try again.
    pub(crate) fn adopt(
        &mut self,
        buffer: &mut Vec<u8>,
        meter: &mut Meter,
    ) -> Result<Handle, Error> {
        let charge = byte_charge(buffer.len());
        self.make_long_room(buffer.len(), meter).and_then(|()| {
            let bytes = mem::take(buffer).into_boxed_slice();
            self.arena
                .insert(Str { bytes, hash: None }, meter)
                .inspect(|_| meter.charge(charge))
        })
    }

    /// Returns the hash of the short string `handle` names, or `None` when it names a long string,
    /// or none.
    #[inline(always)]
    pub(crate) fn short_hash(&self, handle: Handle) -> Option<u64> {
        self.arena.find(handle).and_then(Str::interned_hash)
    }

    /// Adds a reference to the string `handle` names, as [`Arena::retain`] does.
    #[inline(always)]
    pub(crate) fn retain(&mut self, handle: Handle) -> bool {
        self.arena.retain(handle)
    }

    /// Drops a reference to the string `handle` names when it isn't the last, and returns whether
    /// it did, as [`Arena::shed_leaf`] does.
    #[inline(always)]
    pub(crate) fn shed(&mut self, handle: Handle) -> bool {
        self.arena.shed_leaf(handle)
    }

    /// Returns the bytes of the string `handle` names.
    pub(crate) fn bytes(&self, handle: Handle) -> Result<&[u8], Error> {
        self.arena.get(handle).map(|string| &*string.bytes)
    }

    /// Returns the hash of the string `handle` names under `key`, computing it the first time a
    /// long string is hashed and keeping it. Computing it counts one unit of `work` for each 64
    /// bytes.
    pub(crate) fn hash(&mut self, handle: Handle, key: Key, work: &mut Work) -> Result<u64, Error> {
        self.arena.get_mut(handle).map(|string| {
            *string.hash.get_or_insert_with(|| {
                work.add(byte_units(string.bytes.len()));
                key.hash(&string.bytes)
            })
        })
    }

    /// Returns whether the strings `a` and `b` name have the same bytes. Two short strings have the
    /// same bytes only when they are the same string, so only long strings compare their bytes.
    pub(crate) fn equal(&self, a: Handle, b: Handle) -> Result<bool, Error> {
        let first = self.arena.get(a)?;
        let second = self.arena.get(b)?;
        Ok(a == b || (first.bytes.len() > SHORT_MAX && first.bytes == second.bytes))
    }

    /// Returns whether the strings `a` and `b` name have the same bytes, as [`Strings::equal`] does,
    /// for two strings that are keys, or parts of keys, so both have their hashes. Only strings
    /// whose hashes are the same compare their bytes, so a lookup compares a key's bytes with those
    /// of an equal key alone, and counts one unit of `work` for each 64 of them.
    pub(crate) fn equal_keys(&self, a: Handle, b: Handle, work: &mut Work) -> bool {
        // A string that names no live string, which only a bug in Lunite makes, equals nothing.
        a == b
            || self
                .arena
                .get(a)
                .ok()
                .zip(self.arena.get(b).ok())
                .filter(|(first, second)| {
                    first.bytes.len() == second.bytes.len() && first.hash == second.hash
                })
                .is_some_and(|(first, second)| {
                    work.add(byte_units(first.bytes.len()));
                    first.bytes == second.bytes
                })
    }

    /// Adds a reference to the string `handle` names.
    pub(crate) fn increment(&mut self, handle: Handle) -> Result<(), Error> {
        self.arena.increment(handle)
    }

    /// Drops a reference to the string `handle` names. A short string whose last reference goes
    /// leaves the intern table, which takes its entry's charge off `meter`'s count and keeps its
    /// room; each probe step past the first in the intern table counts one unit of `work`.
    pub(crate) fn decrement(
        &mut self,
        handle: Handle,
        meter: &mut Meter,
        work: &mut Work,
    ) -> Result<(), Error> {
        if let Some(hash) = self.arena.find_last(handle).and_then(Str::interned_hash) {
            self.interned.remove(hash, handle, work);
            self.entries.remove(ENTRY_CHARGE, meter);
        }
        self.arena.decrement(handle)
    }

    /// Frees the string that died last, if any, refunding its charges to `meter`, and returns
    /// `None` when none was dying, or else its handle when it had an object ID, so the heap can
    /// remove its entry. A string holds no references, so freeing it frees nothing else.
    pub(crate) fn take_dying(&mut self, meter: &mut Meter) -> Option<Option<Handle>> {
        self.arena.take_dying_identified(meter).map(|(string, id)| {
            meter.refund(byte_charge(string.bytes.len()));
            id
        })
    }

    /// Flags the live string `handle` names as having an object ID, as [`Arena::identify`] flags
    /// an object, and returns whether it had none before.
    ///
    /// # Errors
    ///
    /// Returns [`Error::StaleHandle`] when `handle` names no live string, and the error of `room`
    /// when the string has no ID yet.
    pub(crate) fn identify(
        &mut self,
        handle: Handle,
        room: Result<(), Error>,
    ) -> Result<bool, Error> {
        self.arena.identify(handle, room)
    }
}

/// What a new short string does with the room that the heap's strings keep for the message of a
/// refusal by the system.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Reserve {
    /// It leaves that room as it is.
    Keep,
    /// It is the message, and takes the room.
    Use,
}

/// Copies `bytes` into a new string in `arena`, with `hash` if it is known, and charges the
/// string's bytes to `meter`; the arena charges its object. `meter` admits both before the copy.
fn insert(
    arena: &mut Arena<Str>,
    bytes: &[u8],
    hash: Option<u64>,
    meter: &mut Meter,
) -> Result<Handle, Error> {
    let charge = byte_charge(bytes.len());
    arena
        .admit(charge, meter)
        .and_then(|()| copy(bytes))
        .and_then(|bytes| arena.insert(Str { bytes, hash }, meter))
        .inspect(|_| meter.charge(charge))
}

/// Returns the bytes a string of `length` bytes counts, apart from an entry in the intern table:
/// its object's and 1 for each byte.
pub(crate) fn string_charge(length: usize) -> u64 {
    Str::CHARGE.saturating_add(byte_charge(length))
}

/// Copies `bytes` into a buffer of exactly their length, returning the refused allocation's error
/// instead of aborting.
fn copy(bytes: &[u8]) -> Result<Box<[u8]>, Error> {
    let mut copy = Vec::new();
    copy.try_reserve_exact(bytes.len())
        .map_err(Error::from)
        .map(|()| {
            copy.extend_from_slice(bytes);
            copy.into_boxed_slice()
        })
}

/// Returns the charge of a string's bytes, 1 for each. A `usize` fits a `u64` on every target
/// Lunite runs on.
fn byte_charge(length: usize) -> u64 {
    u64::try_from(length).unwrap_or(u64::MAX)
}

/// An entry of the intern table: a short string's hash and its handle.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Entry {
    hash: u64,
    handle: Handle,
}

/// The intern table: a hash set of the live short strings, keyed by their hashes under the heap's
/// key.
///
/// It uses open addressing with linear probing: an entry goes in the first empty bucket at or
/// after its home bucket, the one its hash's low bits pick, so a lookup walks from the home bucket
/// to the first empty one. The number of buckets is a power of two that grows by the memory
/// spec's growth rule before an insertion would fill more than 3/4 of them, so a walk always ends
/// at an empty bucket. A removal shifts back the entries after it instead of leaving a marker.
///
/// Each bucket that a lookup, an insertion, or a removal examines after its first counts one work
/// unit (ADR-0043: the intern table's probes count as work units), so that strings crafted to
/// collide under a seed a script knows are stopped by the instruction limit.
#[derive(Debug, Default)]
struct Interned {
    buckets: Vec<Option<Entry>>,
    len: usize,
}

impl Interned {
    /// Returns the handle of the string whose hash is `hash` and whose bytes are `bytes`, if the
    /// table holds one.
    fn find(&self, arena: &Arena<Str>, hash: u64, bytes: &[u8], work: &mut Work) -> Option<Handle> {
        let (found, passed) = self.walk(hash, |entry| {
            entry.hash == hash
                && arena
                    .find(entry.handle)
                    .is_some_and(|string| *string.bytes == *bytes)
        });
        work.add(passed);
        found.map(|(_, entry)| entry.handle)
    }

    /// Makes room for one more entry, growing the table if the entry would fill more than 3/4 of
    /// its buckets.
    fn reserve(&mut self, work: &mut Work) -> Result<(), Error> {
        let capacity = self.buckets.len();
        if self.len < capacity - capacity / 4 {
            return Ok(());
        }
        // A table of `MAX_BUCKETS` can't grow. Asking for `usize::MAX` buckets fails without
        // allocating, so that case returns the same error as a refused allocation.
        let grown = meter::grown(capacity, MAX_BUCKETS).unwrap_or(usize::MAX);
        let mut buckets = Vec::new();
        buckets
            .try_reserve_exact(grown)
            .map_err(Error::from)
            .map(|()| {
                buckets.resize(grown, None);
                let old = mem::replace(&mut self.buckets, buckets);
                for entry in old.into_iter().flatten() {
                    self.place(entry, work);
                }
            })
    }

    /// Returns `room`, what [`Interned::reserve`] gave, except that one more entry may fill more
    /// than 3/4 of the buckets when the table couldn't grow, as long as a bucket stays empty, where
    /// every walk ends.
    fn squeeze(&self, room: Result<(), Error>) -> Result<(), Error> {
        if self.len + 1 < self.buckets.len() {
            Ok(())
        } else {
            room
        }
    }

    /// Adds `entry`, for which [`Interned::reserve`] has made room.
    fn insert(&mut self, entry: Entry, work: &mut Work) {
        self.place(entry, work);
        self.len += 1;
    }

    /// Removes the entry for `handle`, whose hash is `hash`, if the table holds one.
    fn remove(&mut self, hash: u64, handle: Handle, work: &mut Work) {
        let (found, passed) = self.walk(hash, |entry| entry.handle == handle);
        work.add(passed);
        if let Some((index, _)) = found {
            self.shift_back(index, work);
            self.len -= 1;
        }
    }

    /// Walks from `hash`'s home bucket to the first entry for which `is` returns true, or to the
    /// first empty bucket, and returns that entry, with its bucket's index, and the number of
    /// entries before it: the buckets that the walk examined after its first.
    #[inline(always)]
    fn walk(&self, hash: u64, is: impl Fn(&Entry) -> bool) -> (Option<(usize, Entry)>, usize) {
        let mask = self.mask();
        let mut index = home(hash, mask);
        let mut passed = 0;
        while let Some(Some(entry)) = self.buckets.get(index) {
            if is(entry) {
                return (Some((index, *entry)), passed);
            }
            index = (index + 1) & mask;
            passed += 1;
        }
        (None, passed)
    }

    /// Puts `entry` in the first empty bucket at or after its home bucket. The table has one,
    /// because [`Interned::reserve`] keeps a quarter of the buckets empty.
    fn place(&mut self, entry: Entry, work: &mut Work) {
        let mask = self.mask();
        let mut index = home(entry.hash, mask);
        while self.buckets[index].is_some() {
            index = (index + 1) & mask;
            work.step();
        }
        self.buckets[index] = Some(entry);
    }

    /// Empties the bucket at `hole`, and moves back each entry after it whose walk from its home
    /// bucket passes the hole, so that every walk still reaches its entry. Each bucket it examines
    /// after the hole counts one unit of `work`, up to the empty bucket that ends the walk.
    fn shift_back(&mut self, mut hole: usize, work: &mut Work) {
        let mask = self.mask();
        let mut index = (hole + 1) & mask;
        work.step();
        while let Some(entry) = self.buckets[index] {
            // The walk from the entry's home bucket passes the hole when the entry is at least as
            // far from its home as from the hole.
            let from_home = index.wrapping_sub(home(entry.hash, mask)) & mask;
            let from_hole = index.wrapping_sub(hole) & mask;
            if from_home >= from_hole {
                self.buckets[hole] = Some(entry);
                hole = index;
            }
            index = (index + 1) & mask;
            work.step();
        }
        self.buckets[hole] = None;
    }

    /// Returns the mask that keeps an index within the buckets, whose number is a power of two.
    const fn mask(&self) -> usize {
        self.buckets.len().wrapping_sub(1)
    }
}

/// Returns the home bucket of `hash`: its low bits, under `mask`.
#[expect(
    clippy::cast_possible_truncation,
    reason = "only the hash's low bits pick the bucket"
)]
const fn home(hash: u64, mask: usize) -> usize {
    hash as usize & mask
}

#[cfg(test)]
mod tests {
    use std::mem::size_of;

    use super::*;

    /// Returns an entry with `hash`, for a made-up handle numbered `index`.
    fn entry(hash: u64, index: u32) -> Entry {
        Entry {
            hash,
            handle: Handle::new(index, 0),
        }
    }

    /// Returns a table holding `entries`, added in order, which grows as they need, with the work
    /// units adding them counted.
    fn counted_table(entries: &[Entry]) -> (Interned, u64) {
        let (mut table, mut work) = (Interned::default(), Work::new());
        for &entry in entries {
            table.reserve(&mut work).unwrap();
            table.insert(entry, &mut work);
        }
        (table, work.units())
    }

    /// Returns a table holding `entries`, added in order, which grows as they need.
    fn table(entries: &[Entry]) -> Interned {
        counted_table(entries).0
    }

    /// Removes the entry for `handle`, whose hash is `hash`, from `table`, and returns the work
    /// units the removal counted.
    fn remove(table: &mut Interned, hash: u64, handle: Handle) -> u64 {
        let mut work = Work::new();
        table.remove(hash, handle, &mut work);
        work.units()
    }

    /// Returns the handle numbers in the table's buckets, in order, with `None` for an empty one.
    fn layout(table: &Interned) -> Vec<Option<u32>> {
        table
            .buckets
            .iter()
            .map(|bucket| bucket.map(|entry| entry.handle.index()))
            .collect()
    }

    /// Returns the handles in the intern table of `strings`, in the order of their buckets.
    fn interned(strings: &Strings) -> Vec<Handle> {
        strings
            .interned
            .buckets
            .iter()
            .flatten()
            .map(|entry| entry.handle)
            .collect()
    }

    #[test]
    fn the_table_holds_exactly_the_live_short_strings() {
        let (mut strings, mut meter, mut work) = (Strings::new(), Meter::new(), Work::new());
        let key = Key::from_seed(1);
        let short = strings
            .create(b"short", key, &mut meter, &mut work)
            .unwrap();
        let long = strings
            .create(&[b'l'; 41], key, &mut meter, &mut work)
            .unwrap();
        strings.increment(short).unwrap();
        assert_eq!(interned(&strings), [short]);

        strings.decrement(short, &mut meter, &mut work).unwrap();
        strings.decrement(long, &mut meter, &mut work).unwrap();
        assert_eq!(interned(&strings), [short]);
        // The last reference goes: the entry leaves before the arena frees the string.
        strings.decrement(short, &mut meter, &mut work).unwrap();
        assert_eq!(interned(&strings), []);
        assert_eq!(strings.interned.len, 0);
        assert_eq!(strings.take_dying(&mut meter), Some(None));
        assert_eq!(strings.take_dying(&mut meter), Some(None));
        assert_eq!(strings.take_dying(&mut meter), None);
        assert_eq!(meter.bytes(), 0);
    }

    #[test]
    fn a_quick_path_reads_the_hash_of_a_short_string_and_counts_any() {
        let (mut strings, mut meter, mut work) = (Strings::new(), Meter::new(), Work::new());
        let key = Key::from_seed(1);
        let mut create = |strings: &mut Strings, bytes: &[u8]| {
            strings.create(bytes, key, &mut meter, &mut work).unwrap()
        };
        let (short, long) = (
            create(&mut strings, &[b's'; SHORT_MAX]),
            create(&mut strings, &[b'l'; SHORT_MAX + 1]),
        );
        assert_eq!(
            strings.short_hash(short),
            Some(key.hash(&[b's'; SHORT_MAX]))
        );
        // A long string has no place in a table by its hash alone, hashed already or not.
        assert_eq!(strings.short_hash(long), None);
        strings.hash(long, key, &mut Work::new()).unwrap();
        assert_eq!(strings.short_hash(long), None);
        for string in [short, long] {
            assert!(!strings.shed(string));
            assert!(strings.retain(string));
            assert!(strings.shed(string));
            assert!(!strings.shed(string));
        }
        let stale = Handle::new(9, 0);
        assert_eq!(strings.short_hash(stale), None);
        assert!(!strings.retain(stale));
        assert!(!strings.shed(stale));
    }

    #[test]
    fn the_message_of_a_refusal_takes_a_bucket_of_a_table_that_cannot_grow() {
        let refused = || Err(Error::OutOfMemory);
        let mut work = Work::new();
        // Six entries fill 3/4 of eight buckets, so a seventh wants a larger table.
        let mut table = table(&[1, 2, 3, 4, 5, 6].map(|hash| entry(hash, 0)));
        assert_eq!((table.buckets.len(), table.len), (8, 6));
        assert_eq!(table.squeeze(refused()), Ok(()));
        table.insert(entry(7, 1), &mut work);
        // One bucket is empty, where every walk ends, and an eighth entry would take it.
        assert_eq!(layout(&table).iter().flatten().count(), 7);
        let found = table.walk(7, |found| found.hash == 7);
        assert_eq!(found, (Some((7, entry(7, 1))), 0));
        assert_eq!(table.walk(7, |_| false), (None, 1));
        assert_eq!(table.squeeze(refused()), refused());
        assert_eq!(table.squeeze(Ok(())), Ok(()));
        assert_eq!(Interned::default().squeeze(refused()), refused());
    }

    #[test]
    fn the_message_of_a_refusal_is_a_string_like_any_other() {
        let (mut strings, mut meter, mut work) = (Strings::new(), Meter::new(), Work::new());
        let key = Key::from_seed(1);
        let mut create = |strings: &mut Strings, meter: &mut Meter, reserve| {
            strings.intern(b"no memory", key, reserve, meter, &mut work)
        };
        // Whoever makes it first, there is one string with these bytes, which counts once.
        for (first, second) in [
            (Reserve::Use, Reserve::Keep),
            (Reserve::Keep, Reserve::Use),
            (Reserve::Use, Reserve::Use),
        ] {
            let one = create(&mut strings, &mut meter, first).unwrap();
            assert_eq!(create(&mut strings, &mut meter, second), Ok(one));
            assert_eq!(meter.bytes(), string_charge(9) + ENTRY_CHARGE);
            assert_eq!(interned(&strings), [one]);
            for _ in 0..2 {
                strings
                    .decrement(one, &mut meter, &mut Work::new())
                    .unwrap();
            }
            assert_eq!(strings.take_dying(&mut meter), Some(None));
            assert_eq!(meter.bytes(), 0);
        }
        // It counts against the limit too.
        meter.set_limit(0);
        assert_eq!(
            create(&mut strings, &mut meter, Reserve::Use),
            Err(Error::MemoryLimit { limit: 0 })
        );
    }

    #[test]
    fn a_long_string_takes_over_the_buffer_it_was_built_in() {
        let (mut strings, mut meter) = (Strings::new(), Meter::new());
        meter.set_limit(string_charge(41));
        let mut buffer = vec![b'x'; 41];
        let start = buffer.as_ptr();
        let string = strings.adopt(&mut buffer, &mut meter).unwrap();
        assert_eq!(strings.bytes(string), Ok(&[b'x'; 41][..]));
        assert_eq!(strings.bytes(string).map(<[u8]>::as_ptr), Ok(start));
        assert_eq!((meter.bytes(), meter.left()), (string_charge(41), 0));
        // A buffer that the limit refuses stays with its owner, who can try again.
        let mut refused = vec![b'y'; 41];
        assert_eq!(
            strings.adopt(&mut refused, &mut meter),
            Err(Error::MemoryLimit {
                limit: string_charge(41)
            })
        );
        assert_eq!(refused, [b'y'; 41]);
        meter.set_limit(2 * string_charge(41));
        assert!(strings.adopt(&mut refused, &mut meter).is_ok());
        assert_eq!(refused, []);
    }

    #[test]
    fn a_new_string_takes_the_slot_and_the_entry_of_one_that_went() {
        let (mut strings, mut meter, mut work) = (Strings::new(), Meter::new(), Work::new());
        let key = Key::from_seed(1);
        let limit = string_charge(5) + ENTRY_CHARGE;
        meter.set_limit(limit);
        let first = strings
            .create(b"first", key, &mut meter, &mut work)
            .unwrap();
        strings.decrement(first, &mut meter, &mut work).unwrap();
        assert_eq!(strings.take_dying(&mut meter), Some(None));
        // The slot and the entry stay, and the string's bytes go.
        assert_eq!((meter.bytes(), meter.kept(), meter.left()), (0, 80, 5));
        // So a short string of as many bytes fits, and one byte more doesn't.
        assert_eq!(
            strings.create(b"longer", key, &mut meter, &mut work),
            Err(Error::MemoryLimit { limit })
        );
        let other = strings
            .create(b"other", key, &mut meter, &mut work)
            .unwrap();
        assert_eq!((meter.bytes(), meter.kept(), meter.left()), (limit, 0, 0));
        // A long string has no entry, so it leaves the room of one behind.
        strings.decrement(other, &mut meter, &mut work).unwrap();
        assert_eq!(strings.take_dying(&mut meter), Some(None));
        meter.set_limit(string_charge(41) + ENTRY_CHARGE);
        strings
            .create(&[b'l'; 41], key, &mut meter, &mut work)
            .unwrap();
        assert_eq!(
            (meter.bytes(), meter.kept(), meter.left()),
            (string_charge(41), ENTRY_CHARGE, 0)
        );
    }

    #[test]
    fn an_entrys_charge_covers_four_thirds_of_a_bucket() {
        // `Arena::new` checks a string's charge against its slot when the crate builds.
        let bucket = u64::try_from(size_of::<Option<Entry>>()).unwrap();
        assert_eq!(bucket, 24);
        assert!(ENTRY_CHARGE * 3 >= bucket * 4);
    }

    #[test]
    fn the_table_grows_before_it_passes_three_quarters_full() {
        let (mut table, mut work) = (Interned::default(), Work::new());
        let mut capacities = Vec::new();
        for index in 0..7 {
            table.reserve(&mut work).unwrap();
            table.insert(entry(u64::from(index), index), &mut work);
            capacities.push(table.buckets.len());
        }
        assert_eq!(capacities, [4, 4, 4, 8, 8, 8, 16]);
        assert_eq!(table.len, 7);
        // Each entry has a home bucket of its own, before and after each growth, so no walk goes
        // past its first bucket.
        assert_eq!(work.units(), 0);
    }

    #[test]
    fn growing_keeps_every_entry_where_a_walk_finds_it() {
        // Hashes 3 and 11 share a home bucket among 4 and 8 buckets, and part among 16.
        let mut table = table(&[entry(3, 0), entry(11, 1), entry(4, 2)]);
        assert_eq!(table.buckets.len(), 4);
        let mut work = Work::new();
        for index in 3..7 {
            table.reserve(&mut work).unwrap();
            table.insert(entry(u64::from(index) + 16, index), &mut work);
        }
        assert_eq!(table.buckets.len(), 16);
        for (hash, index) in [(3, 0), (11, 1), (4, 2), (19, 3), (20, 4), (21, 5), (22, 6)] {
            let (found, _) = table.walk(hash, |found| found.handle.index() == index);
            assert_eq!(found.map(|(_, found)| found), Some(entry(hash, index)));
        }
    }

    #[test]
    fn colliding_entries_take_the_next_empty_buckets_and_wrap_around() {
        let (table, units) = counted_table(&[entry(6, 0), entry(14, 1), entry(7, 2)]);
        // 4 buckets, mask 3: homes 2, 2, and 3.
        assert_eq!(layout(&table), [Some(2), None, Some(0), Some(1)]);
        // The second entry walks one bucket past its home, and so does the third.
        assert_eq!(units, 2);
    }

    #[test]
    fn removing_an_entry_shifts_back_the_entries_whose_walk_passes_it() {
        // 8 buckets after the fourth entry. Homes: 1, 1, 2, and 1.
        let mut table = table(&[entry(1, 0), entry(9, 1), entry(2, 2), entry(17, 3)]);
        assert_eq!(
            layout(&table),
            [None, Some(0), Some(1), Some(2), Some(3), None, None, None]
        );
        // The entry is at its home, and the shift examines the four buckets after it.
        assert_eq!(remove(&mut table, 1, entry(1, 0).handle), 4);
        assert_eq!(
            layout(&table),
            [None, Some(1), Some(2), Some(3), None, None, None, None]
        );
        assert_eq!(table.len, 3);
    }

    #[test]
    fn removing_an_entry_leaves_an_entry_that_sits_at_its_home() {
        // Homes 1, 1, and 3: the third entry sits at its home, after the second.
        let mut table = table(&[entry(1, 0), entry(5, 1), entry(3, 2)]);
        assert_eq!(layout(&table), [None, Some(0), Some(1), Some(2)]);
        assert_eq!(remove(&mut table, 1, entry(1, 0).handle), 3);
        assert_eq!(layout(&table), [None, Some(1), None, Some(2)]);
    }

    #[test]
    fn removing_an_entry_shifts_back_across_the_end_of_the_table() {
        // 4 buckets, homes 3, 3, and 3: the second and third wrap around to buckets 0 and 1.
        let mut table = table(&[entry(3, 0), entry(7, 1), entry(11, 2)]);
        assert_eq!(layout(&table), [Some(1), Some(2), None, Some(0)]);
        assert_eq!(remove(&mut table, 3, entry(3, 0).handle), 3);
        assert_eq!(layout(&table), [Some(2), None, None, Some(1)]);
    }

    #[test]
    fn removing_an_entry_the_table_lacks_changes_nothing() {
        let mut table = table(&[entry(1, 0), entry(5, 1)]);
        // Each walk ends at the empty bucket 3: from bucket 1, two buckets past the first, and
        // from bucket 2, one.
        assert_eq!(remove(&mut table, 1, entry(1, 7).handle), 2);
        assert_eq!(remove(&mut table, 2, entry(2, 0).handle), 1);
        assert_eq!(layout(&table), [None, Some(0), Some(1), None]);
        assert_eq!(table.len, 2);
    }

    #[test]
    fn a_lookup_counts_each_bucket_past_its_first() {
        let (mut strings, mut meter, mut work) = (Strings::new(), Meter::new(), Work::new());
        let key = Key::from_seed(1);
        let first = strings
            .create(b"first", key, &mut meter, &mut work)
            .unwrap();
        let hash = strings.hash(first, key, &mut work).unwrap();
        let mut work = Work::new();
        // The string is at its home bucket.
        assert_eq!(
            strings
                .interned
                .find(&strings.arena, hash, b"first", &mut work),
            Some(first)
        );
        assert_eq!(work.units(), 0);
        // A string with the same hash and other bytes walks past the first to the empty bucket
        // after it.
        assert_eq!(
            strings
                .interned
                .find(&strings.arena, hash, b"other", &mut work),
            None
        );
        assert_eq!(work.units(), 1);
        // An empty table has no bucket to examine.
        assert_eq!(
            Interned::default().find(&strings.arena, hash, b"first", &mut work),
            None
        );
        assert_eq!(work.units(), 1);
    }

    #[test]
    fn an_empty_table_finds_nothing() {
        assert_eq!(Interned::default().walk(5, |_| true), (None, 0));
    }
}
