//! The quick paths: the operations on values, tables, lists, and cells that the interpreter's quick
//! loop does itself, because each takes a few steps and nothing else has a say in it: no metamethod,
//! no weak table, no object to free, and no memory to allocate. They are a module of their own
//! because they all keep one promise.
//!
//! A quick path either does the whole operation, and leaves the heap as the general code would
//! leave it, or changes nothing and says so, with `None` or `false`. Its caller then runs the
//! general code, which also raises every error. The work units that an operation counts are part of
//! the promise: a quick path returns the links that it followed, and its caller counts them.
//!
//! Each is inlined into the loop, except those that are long or that few instructions reach. A
//! value that one of these gets is passed by reference, because the compiler keeps a value whose
//! address a call takes in memory, and the loop would then write and read it there every time.

use std::mem;

use crate::function::{Cell, Proto};
use crate::meta::{Event, type_index};
use crate::number::Arithmetic;
use crate::table::Sizes;
use crate::work::wide;
use crate::{Arenas, Error, Handle, Heap, Value};

/// How many `__index` tables [`Heap::quick_inherited`] follows before it leaves the rest to the
/// general code: more than the classes that scripts derive from each other.
const MAX_STEPS: usize = 16;

/// The most work that [`Heap::budget_left`] says is left, half of what a signed count holds, so that
/// the loop's sums with the lengths of functions stay in range.
const MAX_BUDGET: u64 = 1 << 62;

/// Returns `a op b` for two integers or two floats. Returns `None` for every other pair, for an
/// operator that the loop leaves to the general code, and for a divisor that may need more than one
/// division: 0, and for `%` a negative integer.
#[inline(always)]
pub(crate) fn arithmetic(op: Arithmetic, a: Value, b: Value) -> Option<Value> {
    match (a, b) {
        (Value::Integer(a), Value::Integer(b)) => match op {
            Arithmetic::Add => Some(Value::Integer(a.wrapping_add(b))),
            Arithmetic::Subtract => Some(Value::Integer(a.wrapping_sub(b))),
            Arithmetic::Multiply => Some(Value::Integer(a.wrapping_mul(b))),
            Arithmetic::Modulo if b > 0 => Some(Value::Integer(a.rem_euclid(b))),
            Arithmetic::Modulo
            | Arithmetic::Divide
            | Arithmetic::FloorDivide
            | Arithmetic::Power => None,
        },
        (Value::Float(a), Value::Float(b)) => match op {
            Arithmetic::Add => Some(Value::Float(a + b)),
            Arithmetic::Subtract => Some(Value::Float(a - b)),
            Arithmetic::Multiply => Some(Value::Float(a * b)),
            Arithmetic::Divide if b != 0.0 => Some(Value::Float(a / b)),
            Arithmetic::Divide
            | Arithmetic::Modulo
            | Arithmetic::FloorDivide
            | Arithmetic::Power => None,
        },
        _ => None,
    }
}

/// Returns whether `a < b`, for two integers or two floats.
#[inline(always)]
pub(crate) fn less(a: Value, b: Value) -> Option<bool> {
    match (a, b) {
        (Value::Integer(a), Value::Integer(b)) => Some(a < b),
        (Value::Float(a), Value::Float(b)) => Some(a < b),
        _ => None,
    }
}

/// Returns whether `a <= b`, for two integers or two floats.
#[inline(always)]
pub(crate) fn less_equal(a: Value, b: Value) -> Option<bool> {
    match (a, b) {
        (Value::Integer(a), Value::Integer(b)) => Some(a <= b),
        (Value::Float(a), Value::Float(b)) => Some(a <= b),
        _ => None,
    }
}

/// Returns whether `a == b`, for two values of one plain type, for one string and itself, and for
/// `nil` or a boolean and anything else.
#[inline(always)]
pub(crate) fn equal(a: Value, b: Value) -> Option<bool> {
    match (a, b) {
        (Value::Integer(a), Value::Integer(b)) => Some(a == b),
        (Value::Float(a), Value::Float(b)) => Some(a == b),
        (Value::Boolean(a), Value::Boolean(b)) => Some(a == b),
        (Value::Nil, Value::Nil) => Some(true),
        (Value::Nil | Value::Boolean(_), _) | (_, Value::Nil | Value::Boolean(_)) => Some(false),
        (Value::String(a), Value::String(b)) if a == b => Some(true),
        _ => None,
    }
}

/// Returns the truth of `nil`, a boolean, or a number.
#[inline(always)]
pub(crate) fn truth(value: Value) -> Option<bool> {
    match value {
        Value::Nil => Some(false),
        Value::Boolean(truth) => Some(truth),
        Value::Integer(number) => Some(number != 0),
        Value::Float(number) => Some(number != 0.0),
        _ => None,
    }
}

impl Heap {
    /// Adds a counted reference to the object `value` names, as [`Heap::increment`] does. Returns
    /// whether `value` names a live object, or none.
    #[inline(always)]
    pub(crate) fn retain(&mut self, value: Value) -> bool {
        match value {
            Value::Nil
            | Value::Boolean(_)
            | Value::Integer(_)
            | Value::Float(_)
            | Value::Unassigned => true,
            Value::String(handle) => self.strings.retain(handle),
            Value::Table(handle) => self.tables.retain(handle),
            Value::List(handle) | Value::Tuple(handle) => self.sequences.retain(handle),
            Value::Set(handle) => self.sets.retain(handle),
            Value::Function(handle) => self.closures.retain(handle),
            Value::Native(handle) => self.natives.retain(handle),
            Value::Userdata(handle) => self.userdata.retain(handle),
            Value::Thread(handle) => self.threads.retain(handle),
        }
    }

    /// Drops a counted reference to the object `value` names, as [`Arenas::release`] does, when
    /// that leaves nothing else to do: no object to free or to queue for its finalizer, and no
    /// candidate to record. Returns whether it did, or `value` names no object.
    #[inline(always)]
    pub(crate) fn shed(&mut self, value: Value) -> bool {
        match value {
            Value::Nil
            | Value::Boolean(_)
            | Value::Integer(_)
            | Value::Float(_)
            | Value::Unassigned => true,
            Value::String(handle) => self.strings.shed(handle),
            Value::Table(handle) => self.tables.shed(handle),
            Value::List(handle) | Value::Tuple(handle) => self.sequences.shed(handle),
            Value::Set(handle) => self.sets.shed(handle),
            Value::Function(handle) => self.closures.shed(handle),
            Value::Native(handle) => self.natives.shed(handle),
            Value::Userdata(handle) => self.userdata.shed(handle),
            Value::Thread(handle) => self.threads.shed(handle),
        }
    }

    /// Adds a counted reference to each of `a` and `b`, as [`Heap::retain`] does, or to neither.
    /// Returns whether both name a live object, or none.
    #[inline(always)]
    pub(crate) fn retain_both(&mut self, a: Value, b: Value) -> bool {
        if !self.retain(a) {
            return false;
        }
        let both = self.retain(b);
        if !both {
            let spilled = a;
            self.undo_retain(&spilled);
        }
        both
    }

    /// Takes back the reference that [`Heap::retain`] counted for an operation that the general
    /// code does after all, which leaves the object as it was.
    #[inline(never)]
    pub(crate) fn undo_retain(&mut self, value: &Value) {
        // The object is live and has another reference, because `retain` found it live, so this
        // neither fails nor frees it.
        let _ = self.decrement_value(*value, false);
    }

    /// Drops a counted reference to the object `value` names, as [`Arenas::release`] does, trying
    /// [`Heap::shed`] and [`Heap::shed_to_candidate`] first.
    #[inline(never)]
    pub(crate) fn release_object(&mut self, value: Value) -> Result<(), Error> {
        if self.shed(value) || self.shed_to_candidate(value) {
            Ok(())
        } else {
            self.release(value)
        }
    }

    /// Drops a counted reference that [`Heap::shed`] didn't, for the quick loop, and keeps the error
    /// in `dropped` unless that holds one already. Returns the work units that it counted, and
    /// whether the loop may go on: not after an error, nor when something waits for a safe point
    /// now, such as the finalizer of the object.
    #[inline(never)]
    pub(crate) fn release_in_loop(
        &mut self,
        value: &Value,
        dropped: &mut Result<(), Error>,
    ) -> (i64, bool) {
        if self.shed_to_candidate(*value) {
            return (0, true);
        }
        let before = self.work.units();
        let released = self.release(*value);
        if dropped.is_ok() {
            *dropped = released;
        }
        let units = self.work.units().saturating_sub(before);
        (
            units.cast_signed(),
            dropped.is_ok() && !self.safe_point_due(),
        )
    }

    /// Returns the value of the integer `key` in the table `table` names, without a counted
    /// reference of its own, as [`Table::quick_index`](crate::table::Table::quick_index) gives it.
    #[inline(always)]
    pub(crate) fn quick_index(&self, table: Handle, key: i64) -> Option<Value> {
        self.tables.find(table)?.quick_index(key)
    }

    /// Returns the value of the short string `key` in the table `table` names, without a counted
    /// reference of its own, and the links followed, as
    /// [`Table::quick_field`](crate::table::Table::quick_field) gives them.
    #[inline(always)]
    pub(crate) fn quick_field(&self, table: Handle, key: Handle) -> Option<(Value, usize)> {
        let hash = self.strings.short_hash(key)?;
        self.tables.find(table)?.quick_field(key, hash)
    }

    /// Returns the value of `key` in the table `table` names as [`Heap::peek`] finds it, and the
    /// links followed, when `key` is a short string and no entry of the table can be dead.
    #[inline(always)]
    pub(crate) fn quick_peek(&self, table: Handle, key: Value) -> Option<(Value, usize)> {
        let Value::String(key) = key else { return None };
        let hash = self.strings.short_hash(key)?;
        self.tables.find(table)?.strong_field(key, hash)
    }

    /// Returns what indexing `object` with the short string `key` gives, without a counted reference
    /// of its own, and the work units of finding it: the links followed, and one for each
    /// `__index` that leads to another table (ADR-0107: an operation whose work grows counts it).
    /// Returns `None` when something other than tables has a say, such as an `__index` function,
    /// when there is nothing to index, and after [`MAX_STEPS`] tables.
    #[inline(never)]
    pub(crate) fn quick_inherited(&self, object: Value, key: Handle) -> Option<(Value, usize)> {
        let index = self.events[Event::Index as usize]?;
        let hashes = self.strings.short_hash(key);
        let (hash, index_hash) = hashes.zip(self.strings.short_hash(index))?;
        let field = |table: Handle, key, hash| {
            let table = self.tables.find(table)?;
            let (value, links) = table.strong_field(key, hash)?;
            Some((value, links, table.meta()))
        };
        let (mut object, mut units) = (object, 0);
        for _ in 0..MAX_STEPS {
            let metatable = match object {
                Value::Table(table) => {
                    let (value, links, meta) = field(table, key, hash)?;
                    units += links;
                    match meta {
                        Some(meta) if value == Value::Nil => meta.table,
                        _ => return Some((value, units)),
                    }
                }
                Value::Userdata(userdata) => self.userdata.find(userdata)?.metatable?,
                other => type_index(other).and_then(|index| self.type_metatables[index])?,
            };
            let (next, links, _) = field(metatable, index, index_hash)?;
            units += links;
            match next {
                Value::Table(_) => {
                    units += 1;
                    object = next;
                }
                Value::Nil if matches!(object, Value::Table(_)) => return Some((next, units)),
                _ => return None,
            }
        }
        None
    }

    /// Stores `value` for the integer `key` in the table `table` names, as
    /// [`Table::quick_store`](crate::table::Table::quick_store) does, and returns the value it
    /// replaces. The caller settles the references to both.
    #[inline(always)]
    pub(crate) fn quick_store(&mut self, table: Handle, key: i64, value: Value) -> Option<Value> {
        self.tables.find_mut(table)?.quick_store(key, value)
    }

    /// Stores `value` over the value of the short string `key` in the table `table` names, as
    /// [`Table::quick_store_field`](crate::table::Table::quick_store_field) does, and returns the
    /// value it replaces and the links followed, of which there are at most `most`. The caller
    /// settles the references to both.
    #[inline(always)]
    pub(crate) fn quick_store_field(
        &mut self,
        table: Handle,
        key: Handle,
        value: Value,
        most: usize,
    ) -> Option<(Value, usize)> {
        let hash = self.strings.short_hash(key)?;
        self.tables
            .find_mut(table)?
            .quick_store_field(key, hash, value, most)
    }

    /// Adds the short string `key` with `value`, whose reference the table takes over, to the table
    /// `table` names, as [`Table::quick_add`](crate::table::Table::quick_add) does, and returns the
    /// links followed, of which there are at most `most`.
    #[inline(never)]
    pub(crate) fn quick_add(
        &mut self,
        table: Handle,
        key: Handle,
        value: &Value,
        most: usize,
    ) -> Option<usize> {
        let hash = self.strings.short_hash(key)?;
        let table = self.tables.find_mut(table)?;
        let links = table.quick_add(key, hash, *value, most)?;
        self.strings.retain(key);
        Some(links)
    }

    /// Returns the value of the list or the tuple `sequence` at `index`, without a counted reference
    /// of its own, as [`Heap::element`] finds it, or `None` when it has none there.
    #[inline(always)]
    pub(crate) fn quick_element(&self, sequence: Handle, index: i64) -> Option<Value> {
        let values = &self.sequences.find(sequence)?.values;
        values.get(quick_position(index, values.len())).copied()
    }

    /// Puts `value` in the list `list` at `index`, as [`Heap::list_store`] does, and returns the
    /// value it replaces, or `None` when the list has none there. The caller settles the references
    /// to both.
    #[inline(always)]
    pub(crate) fn quick_replace(
        &mut self,
        list: Handle,
        index: i64,
        value: Value,
    ) -> Option<Value> {
        let values = &mut self.sequences.find_mut(list)?.values;
        let position = quick_position(index, values.len());
        Some(mem::replace(values.get_mut(position)?, value))
    }

    /// Returns the handle of a new, empty table with room for `array` and `hash` entries, as
    /// [`Heap::create_table`] makes it, or `None`, with the heap as it was, when that takes a loop
    /// collection first.
    #[inline(never)]
    pub(crate) fn quick_table(&mut self, array: usize, hash: usize) -> Option<Handle> {
        Sizes::new(array, hash)
            .and_then(|sizes| self.try_table(sizes))
            .ok()
    }

    /// Returns what the cell of upvalue `n` of the closure `closure` holds.
    #[inline(always)]
    pub(crate) fn upvalue_cell(&self, closure: Handle, n: usize) -> Option<Cell> {
        let cell = *self.closures.find(closure)?.cells.get(n)?;
        self.cells.find(cell).copied()
    }

    /// Returns what the cell of upvalue `n` of the closure `closure` holds, to change it.
    #[inline(always)]
    pub(crate) fn upvalue_cell_mut(&mut self, closure: Handle, n: usize) -> Option<&mut Cell> {
        let cell = *self.closures.find(closure)?.cells.get(n)?;
        self.cells.find_mut(cell)
    }

    /// Returns the prototype of the closure `closure`, and its handle.
    #[inline(always)]
    pub(crate) fn callee(&self, closure: Handle) -> Option<(Handle, &Proto)> {
        let handle = self.closures.find(closure)?.proto;
        self.prototypes.find(handle).map(|proto| (handle, proto))
    }

    /// Returns the instructions and work units that the running call from the host may still take,
    /// or [`MAX_BUDGET`] when that is less.
    #[inline(always)]
    pub(crate) fn budget_left(&self) -> i64 {
        self.limits()
            .instructions
            .map_or(MAX_BUDGET, |limit| {
                limit.saturating_sub(self.spent()).min(MAX_BUDGET)
            })
            .cast_signed()
    }

    /// Counts `count` more instructions, which the quick loop ran within the budget.
    #[inline(always)]
    pub(crate) fn count_instructions(&mut self, count: u64) {
        self.collector.instructions = self.collector.instructions.saturating_add(count);
    }
}

/// Returns `count`, of links, instructions, or registers in memory, as the quick loop counts them.
#[inline(always)]
pub(crate) fn signed(count: usize) -> i64 {
    wide(count).cast_signed()
}

/// Returns the position that the integer `index` names in a list or a tuple of `len` values, as
/// [`position`](crate::collection::position) does, or one past the last when it names none.
#[inline(always)]
fn quick_position(index: i64, len: usize) -> usize {
    let distance = usize::try_from(index.unsigned_abs()).unwrap_or(usize::MAX);
    if index < 0 {
        // A distance past the first value wraps around to a position past the last.
        len.wrapping_sub(distance)
    } else {
        distance
    }
}

#[cfg(test)]
mod tests {
    use std::rc::Rc;

    use lunite_bytecode::Prototype;
    use lunite_testkit::{Config, Source};

    use super::*;
    use crate::collection::Sequence;
    use crate::{Limits, NativeCall, Vm, number};

    /// A handle that names no object of any kind.
    const STALE: Handle = Handle::new(1_000, 0);

    /// A value of each plain type, with the edges of the two types of numbers.
    const PLAIN: [Value; 18] = [
        Value::Nil,
        Value::Boolean(false),
        Value::Boolean(true),
        Value::Integer(i64::MIN),
        Value::Integer(-7),
        Value::Integer(-1),
        Value::Integer(0),
        Value::Integer(1),
        Value::Integer(3),
        Value::Integer(i64::MAX),
        Value::Float(f64::NEG_INFINITY),
        Value::Float(-2.5),
        Value::Float(-0.0),
        Value::Float(0.0),
        Value::Float(1.5),
        Value::Float(3.0),
        Value::Float(f64::INFINITY),
        Value::Float(f64::NAN),
    ];

    /// Returns every pair of two of [`PLAIN`].
    fn pairs() -> impl Iterator<Item = (Value, Value)> {
        PLAIN.into_iter().flat_map(|a| PLAIN.map(|b| (a, b)))
    }

    /// Returns the handle of the string with the bytes of `text`, which it makes if need be.
    fn named(heap: &mut Heap, text: &str) -> Handle {
        heap.strings
            .create(text.as_bytes(), heap.key, &mut heap.meter, &mut heap.work)
            .unwrap()
    }

    /// Returns a string with the bytes of `text`.
    fn string(heap: &mut Heap, text: &str) -> Value {
        Value::String(named(heap, text))
    }

    /// Returns a new table that is the metatable of nothing yet, with `value` in its field `event`.
    fn metatable(heap: &mut Heap, event: &str, value: Value) -> Handle {
        let table = heap.new_table(0, 1).unwrap();
        let event = string(heap, event);
        heap.table_set(table, event, value).unwrap();
        table
    }

    /// A native function that returns nothing.
    fn nothing(_: &mut NativeCall<'_>) -> Result<(), Error> {
        Ok(())
    }

    /// Returns a state, and an object of each kind, whose only reference the test has.
    fn objects() -> (Vm, [Value; 9]) {
        let mut vm = Vm::with_seed(0).unwrap();
        let function = vm.load_text(b"", b"=test", None).unwrap();
        let heap = vm.heap_mut();
        let body = heap.create_native(nothing).unwrap();
        let thread = heap.create_thread(body).unwrap();
        heap.release(body).unwrap();
        let objects = [
            string(heap, "text"),
            heap.create_table(0, 0).unwrap(),
            heap.create_list(0).unwrap(),
            heap.create_tuple(&[]).unwrap(),
            heap.create_set(0).unwrap(),
            function,
            heap.create_native(nothing).unwrap(),
            heap.create_userdata(Rc::new(()), 0).unwrap(),
            thread,
        ];
        (vm, objects)
    }

    /// Returns whether `object` is a string, which refers to nothing, so that it never becomes a
    /// candidate of the loop collector.
    const fn is_leaf(object: Value) -> bool {
        matches!(object, Value::String(_))
    }

    #[test]
    fn quick_arithmetic_gives_what_the_general_code_gives() {
        use Arithmetic::{Add, Divide, FloorDivide, Modulo, Multiply, Power, Subtract};
        for op in [Add, Subtract, Multiply, Modulo, Divide, FloorDivide, Power] {
            for (a, b) in pairs() {
                let takes = match (a, b) {
                    (Value::Integer(_), Value::Integer(b)) => {
                        matches!(op, Add | Subtract | Multiply) || (op == Modulo && b > 0)
                    }
                    (Value::Float(_), Value::Float(b)) => {
                        matches!(op, Add | Subtract | Multiply) || (op == Divide && b != 0.0)
                    }
                    _ => false,
                };
                let quick = arithmetic(op, a, b);
                assert_eq!(quick.is_some(), takes, "{a:?} {op:?} {b:?}");
                // A float is compared by its bits, which tell -0.0 from 0.0; every NaN is one.
                let bits = |value| match value {
                    Value::Float(float) if !float.is_nan() => Ok(float.to_bits()),
                    other => Err(format!("{other:?}")),
                };
                if let Some(quick) = quick {
                    let general = number::arithmetic(op, a, b).unwrap();
                    assert_eq!(bits(quick), bits(general), "{a:?} {op:?} {b:?}");
                }
            }
        }
    }

    #[test]
    fn a_quick_comparison_answers_as_the_general_code_does() {
        let mut heap = Heap::with_seed(0);
        for (a, b) in pairs() {
            let alike = matches!(
                (a, b),
                (Value::Integer(_), Value::Integer(_)) | (Value::Float(_), Value::Float(_))
            );
            let order = alike.then(|| number::less_than(a, b).unwrap());
            assert_eq!(less(a, b), order, "{a:?} < {b:?}");
            let order = alike.then(|| number::less_equal(a, b).unwrap());
            assert_eq!(less_equal(a, b), order, "{a:?} <= {b:?}");
            // An integer and a float may be equal, which takes more steps to find out.
            let mixed = matches!(
                (a, b),
                (Value::Integer(_), Value::Float(_)) | (Value::Float(_), Value::Integer(_))
            );
            let equality = (!mixed).then(|| heap.raw_equal(a, b).unwrap());
            assert_eq!(equal(a, b), equality, "{a:?} == {b:?}");
        }
        let (one, other) = (string(&mut heap, "one"), string(&mut heap, "other"));
        assert_eq!(equal(one, one), Some(true));
        assert_eq!(equal(one, other), None);
        for (a, b) in [(one, Value::Nil), (Value::Boolean(true), one)] {
            assert_eq!(equal(a, b), Some(false));
        }
        assert_eq!((less(one, other), less_equal(one, other)), (None, None));
    }

    #[test]
    fn quick_truth_is_the_truth_that_the_general_code_decides() {
        let mut heap = Heap::with_seed(0);
        for value in PLAIN {
            let decided = heap.decide(value).unwrap();
            assert_eq!(truth(value), decided.ok(), "{value:?}");
        }
        // The truth of a string is in its length.
        assert_eq!(truth(string(&mut heap, "")), None);
    }

    #[test]
    fn a_quick_path_counts_a_reference_and_lets_go_of_one_that_leaves_nothing_to_do() {
        let (mut vm, objects) = objects();
        let heap = vm.heap_mut();
        for object in objects {
            assert!(!heap.shed(object), "the last reference to {object:?}");
            assert!(heap.retain(object));
            // The general code makes an object a candidate when it lets go of a reference that
            // isn't the last, and the quick path does so from then on.
            assert_eq!(heap.shed(object), is_leaf(object));
            if !is_leaf(object) {
                heap.release(object).unwrap();
                assert!(heap.retain(object));
                assert!(heap.shed(object));
            }
            assert!(!heap.shed(object));
            heap.release(object).unwrap();
            assert!(!heap.retain(object), "{object:?} is gone");
            assert!(!heap.shed(object));
        }
        for plain in PLAIN.into_iter().chain([Value::Unassigned]) {
            assert!(heap.retain(plain));
            assert!(heap.shed(plain));
        }
    }

    #[test]
    fn a_reference_that_leaves_a_candidate_goes_at_once_when_the_list_has_room_for_it() {
        let [mut quick, mut general] = [(); 2].map(|()| objects());
        // The list has room for four entries, one of which is the thread's function, and then for
        // four more. It gets room only from the general code.
        let recorded = quick.1.map(|object| {
            let heap = quick.0.heap_mut();
            assert!(!heap.shed_to_candidate(object), "the last reference");
            heap.increment(object).unwrap();
            let recorded = heap.shed_to_candidate(object);
            assert!(recorded || heap.release(object).is_ok());
            assert!(!heap.shed_to_candidate(object), "a candidate, or the last");
            recorded
        });
        assert_eq!(
            recorded,
            [false, true, true, true, false, true, true, true, false]
        );
        for object in general.1 {
            let heap = general.0.heap_mut();
            heap.increment(object).unwrap();
            heap.release(object).unwrap();
        }
        let [quick, general] = [quick, general].map(|(vm, _)| format!("{:?}", vm.heap()));
        assert_eq!(quick, general);
    }

    #[test]
    fn a_value_that_is_no_live_object_that_refers_to_others_is_never_made_a_candidate() {
        let (mut vm, [text, table, ..]) = objects();
        let heap = vm.heap_mut();
        for object in [text, table] {
            heap.increment(object).unwrap();
        }
        // This gives the list room.
        heap.release(table).unwrap();
        let stale = Value::Table(STALE);
        for value in PLAIN
            .into_iter()
            .chain([Value::Unassigned, text, stale, Value::List(STALE)])
        {
            assert!(!heap.shed_to_candidate(value), "{value:?}");
        }
    }

    #[test]
    fn a_reference_taken_back_leaves_an_object_as_it_was() {
        let (mut vm, objects) = objects();
        let heap = vm.heap_mut();
        let stale = Value::Table(STALE);
        for object in objects {
            assert!(heap.retain(object));
            heap.undo_retain(&object);
            assert!(!heap.retain_both(stale, object));
            assert!(!heap.retain_both(object, stale));
            // The object has one reference, as before, and is no candidate.
            assert!(heap.retain_both(object, Value::Nil));
            assert_eq!(heap.shed(object), is_leaf(object));
            if !is_leaf(object) {
                heap.release(object).unwrap();
            }
            heap.release(object).unwrap();
            assert!(!heap.retain(object), "{object:?} is gone");
        }
    }

    #[test]
    fn a_release_does_what_is_left_to_do_and_returns_its_error() {
        let mut heap = Heap::with_seed(0);
        let handle = named(&mut heap, "text");
        let text = Value::String(handle);
        heap.increment(text).unwrap();
        assert_eq!(heap.release_object(text), Ok(()));
        assert!(heap.string_bytes(handle).is_ok());
        assert_eq!(heap.release_object(text), Ok(()));
        let gone = Err(Error::StaleHandle(handle));
        assert_eq!(heap.string_bytes(handle).map(drop), gone);
        assert_eq!(heap.release_object(text), gone);
    }

    #[test]
    fn a_release_in_the_loop_counts_its_work_and_says_whether_the_loop_may_go_on() {
        let mut dropped = Ok(());
        // A collection that is due would wait for a safe point too.
        let mut heap = Heap::with_seed(0);
        heap.set_automatic(false);
        // Six strings fill three quarters of the intern table, where some have to be looked for.
        let strings = ["a", "b", "c", "d", "e", "f"].map(|text| string(&mut heap, text));
        let before = heap.work_units();
        let mut counted = 0;
        for string in strings {
            let (units, goes_on) = heap.release_in_loop(&string, &mut dropped);
            assert!(goes_on);
            counted += units;
        }
        assert!(counted > 0);
        assert_eq!(counted.cast_unsigned(), heap.work_units() - before);

        // A table that has a finalizer waits for it, which a safe point runs.
        let finalizer = heap.create_native(nothing).unwrap();
        let (table, meta) = (
            heap.create_table(0, 0).unwrap(),
            metatable(&mut heap, "__gc", finalizer),
        );
        heap.set_metatable(table, Some(meta)).unwrap();
        assert!(!heap.release_in_loop(&table, &mut dropped).1);
        assert_eq!(dropped, Ok(()));

        // The loop ends after an error, and the first one stays.
        let mut heap = Heap::with_seed(0);
        heap.set_automatic(false);
        for generation in [1, 2] {
            let stale = Value::List(Handle::new(7, generation));
            assert_eq!(heap.release_in_loop(&stale, &mut dropped), (0, false));
            assert_eq!(dropped, Err(Error::StaleHandle(Handle::new(7, 1))));
        }
    }

    #[test]
    fn a_quick_path_to_a_field_needs_a_live_table_and_a_short_key() {
        let mut heap = Heap::with_seed(0);
        let table = heap.new_table(1, 4).unwrap();
        let (key, other, long) = (
            named(&mut heap, "short"),
            named(&mut heap, "other"),
            named(&mut heap, &"long".repeat(11)),
        );
        let short = Value::String(key);
        let (one, two) = (Value::Integer(1), Value::Integer(2));
        for key in [Value::Integer(0), short, Value::String(long)] {
            heap.table_set(table, key, one).unwrap();
        }
        let before = heap.work_units();
        assert_eq!(heap.peek(table, short), Ok(one));
        let links = usize::try_from(heap.work_units() - before).unwrap();

        assert_eq!(heap.quick_index(table, 0), Some(one));
        assert_eq!(heap.quick_index(STALE, 0), None);
        assert_eq!(heap.quick_store(table, 0, two), Some(one));
        assert_eq!(heap.quick_index(table, 0), Some(two));
        assert_eq!(heap.quick_store(STALE, 0, two), None);

        assert_eq!(heap.quick_field(table, key), Some((one, links)));
        assert_eq!(heap.quick_peek(table, short), Some((one, links)));
        let stored = heap.quick_store_field(table, key, two, links);
        assert_eq!(stored, Some((one, links)));
        assert_eq!(heap.quick_field(table, key), Some((two, links)));
        for (table, key) in [(STALE, key), (table, long), (table, STALE)] {
            assert_eq!(heap.quick_field(table, key), None);
            assert_eq!(heap.quick_peek(table, Value::String(key)), None);
            assert_eq!(heap.quick_store_field(table, key, two, 9), None);
            assert_eq!(heap.quick_add(table, key, &two, 9), None);
        }
        assert_eq!(heap.quick_peek(table, one), None);

        // A table counts a reference of its own to a key that it gains, and none to one it has.
        let empty = heap.new_table(0, 4).unwrap();
        assert_eq!(heap.quick_add(empty, other, &one, 0), Some(0));
        assert_eq!(heap.quick_add(empty, other, &one, 0), None);
        heap.release(Value::String(other)).unwrap();
        assert_eq!(heap.string_bytes(other), Ok(&b"other"[..]));
        heap.release(Value::Table(empty)).unwrap();
        assert_eq!(heap.string_bytes(other), Err(Error::StaleHandle(other)));
    }

    #[test]
    fn a_quick_path_reads_a_read_only_table_and_stores_only_what_a_script_may() {
        let mut heap = Heap::with_seed(0);
        let [first, second, new] = ["first", "second", "new"].map(|name| named(&mut heap, name));
        let (one, two) = (Value::Integer(1), Value::Integer(2));
        let [closed, partly] = [(); 2].map(|()| {
            let table = heap.new_table(1, 4).unwrap();
            for key in [
                Value::Integer(0),
                Value::String(first),
                Value::String(second),
            ] {
                heap.table_set(table, key, one).unwrap();
            }
            table
        });
        // The quick paths leave even a setting to the general code, which knows its name.
        heap.make_read_only(closed, "closed", &["second"]).unwrap();
        heap.make_entry_read_only(partly, Value::String(first), "partly")
            .unwrap();
        for (table, element, others) in [(closed, None, None), (partly, Some(one), Some(one))] {
            assert_eq!(heap.quick_index(table, 0), Some(one));
            assert_eq!(heap.quick_store(table, 0, two), element);
            assert_eq!(
                heap.quick_field(table, first).map(|(value, _)| value),
                Some(one)
            );
            assert_eq!(heap.quick_store_field(table, first, two, 9), None);
            let stored = heap.quick_store_field(table, second, two, 9);
            assert_eq!(stored.map(|(value, _)| value), others);
            assert_eq!(
                heap.quick_add(table, new, &two, 9).is_some(),
                others.is_some()
            );
            let left = [Value::Integer(0), Value::String(second), Value::String(new)]
                .map(|key| heap.peek(table, key).unwrap());
            let changed = if others.is_some() {
                [two; 3]
            } else {
                [one, one, Value::Nil]
            };
            assert_eq!(left, changed);
            assert_eq!(heap.peek(table, Value::String(first)), Ok(one));
        }
    }

    /// A table in a chain that a test looks fields up in: the fields it has, one for each bit, and
    /// what its metatable says. The two bits past those give the number of fields that its metatable
    /// has before `__index`, which may take the place of that one.
    type Link = (u64, Next);

    /// What a table of a chain has for the fields that it lacks.
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    enum Next {
        /// No metatable.
        Nothing,
        /// A metatable without `__index`.
        NoIndex,
        /// The next table, or nothing for the last.
        Table,
        /// The next table, in a table whose values are weak.
        Weak,
        /// A function, which returns nothing.
        Function,
        /// A string, which has no fields of its own.
        Text,
    }

    /// The fields that the tables of a chain have.
    const FIELDS: [&str; 4] = ["first", "second", "third", "fourth"];

    /// Returns the first table of a new chain of `links`.
    fn chain(heap: &mut Heap, links: &[Link]) -> Handle {
        let mut next = None;
        for &(fields, kind) in links.iter().rev() {
            let table = heap.new_table(0, 0).unwrap();
            for (bit, field) in FIELDS.into_iter().enumerate() {
                if fields >> bit & 1 == 1 {
                    let key = string(heap, field);
                    let value = Value::Integer(signed(bit));
                    heap.table_set(table, key, value).unwrap();
                }
            }
            let index = match kind {
                Next::Nothing | Next::NoIndex => None,
                Next::Table | Next::Weak => next.map(Value::Table),
                Next::Function => Some(heap.create_native(nothing).unwrap()),
                Next::Text => Some(string(heap, "text")),
            };
            if kind != Next::Nothing {
                let others = usize::try_from(fields >> 4 & 3).unwrap();
                let meta = heap.new_table(0, others + 1).unwrap();
                for other in ["one", "two", "three"].into_iter().take(others) {
                    let other = string(heap, other);
                    heap.table_set(meta, other, Value::Boolean(true)).unwrap();
                }
                let event = string(heap, "__index");
                heap.table_set(meta, event, index.unwrap_or(Value::Nil))
                    .unwrap();
                if kind == Next::Weak {
                    let (mode, values) = (string(heap, "__mode"), string(heap, "v"));
                    heap.table_set(meta, mode, values).unwrap();
                }
                heap.set_metatable(Value::Table(table), Some(meta)).unwrap();
            }
            next = Some(table);
        }
        next.expect("a chain has a table")
    }

    /// Returns whether the field `bit` of the chain `links` can be found with tables alone.
    fn finds(links: &[Link], bit: usize) -> bool {
        let has = |fields: u64| fields >> bit & 1 == 1;
        // The first table that has the field, or whose metatable leads to no other, decides it.
        let decides = |&&(fields, kind): &&Link| has(fields) || kind != Next::Table;
        links
            .iter()
            .find(decides)
            .is_none_or(|&(fields, kind)| match kind {
                Next::Nothing | Next::NoIndex | Next::Table => true,
                Next::Weak => false,
                Next::Function | Next::Text => has(fields),
            })
    }

    #[test]
    fn a_field_is_inherited_as_the_general_code_finds_it_for_as_many_units() {
        let link = |source: &mut Source| -> Link {
            const KINDS: [Next; 9] = [
                Next::Nothing,
                Next::NoIndex,
                Next::Table,
                Next::Table,
                Next::Table,
                Next::Table,
                Next::Weak,
                Next::Function,
                Next::Text,
            ];
            let kind = KINDS[usize::try_from(source.below(9)).unwrap()];
            (source.below(64), kind)
        };
        let compare = |call: &mut NativeCall<'_>, links: &[Link]| {
            let object = Value::Table(chain(call.heap(), links));
            for (bit, field) in FIELDS.into_iter().enumerate() {
                let key = named(call.heap(), field);
                let quick = call.heap().quick_inherited(object, key);
                assert_eq!(quick.is_some(), finds(links, bit), "{field}");
                let before = call.heap().work_units();
                let general = call.index(object, Value::String(key));
                let units = call.heap().work_units() - before;
                if let Some((value, counted)) = quick {
                    assert_eq!((Ok(value), wide(counted)), (general, units), "{field}");
                }
            }
            Ok(())
        };
        Config::default().with_cases(1_000).assert(
            |source| -> Vec<Link> { (0..=source.below(5)).map(|_| link(source)).collect() },
            |links| {
                let mut vm = Vm::with_seed(0).unwrap();
                let heap = vm.heap_mut();
                ask_for_index(heap);
                let links = links.clone();
                let native = heap.create_native_closure(move |call| compare(call, &links));
                vm.call(native.unwrap(), &[]).map(drop)
            },
        );
    }

    /// Makes `heap` look for `__index` in a metatable, whose name it makes the first time.
    fn ask_for_index(heap: &mut Heap) {
        let (table, meta) = (
            heap.create_table(0, 0).unwrap(),
            heap.new_table(0, 0).unwrap(),
        );
        heap.set_metatable(table, Some(meta)).unwrap();
        assert_eq!(heap.metamethod(table, Event::Index), Ok(Value::Nil));
    }

    #[test]
    fn a_field_is_inherited_from_a_type_s_metatable_and_from_at_most_15_tables_past_the_first() {
        let mut heap = Heap::with_seed(0);
        let (text, key) = (string(&mut heap, "text"), named(&mut heap, FIELDS[0]));
        let first = chain(&mut heap, &[(1, Next::Nothing)]);
        let found = heap.quick_field(first, key).unwrap();
        assert_eq!(found.0, Value::Integer(0));
        // Nobody has asked for an `__index` yet, so the heap has no name for it.
        let methods = Value::Table(first);
        assert_eq!(heap.quick_inherited(methods, key), None);
        ask_for_index(&mut heap);
        assert_eq!(heap.quick_inherited(methods, key), Some(found));

        // A string and a userdata have no fields of their own, so without a metatable an index of
        // one is an error, and with one it finds the field after one step.
        let userdata = heap.create_userdata(Rc::new(()), 0).unwrap();
        for object in [text, userdata] {
            assert_eq!(heap.quick_inherited(object, key), None);
            let meta = metatable(&mut heap, "__index", methods);
            heap.set_metatable(object, Some(meta)).unwrap();
            let inherited = Some((Value::Integer(0), found.1 + 1));
            assert_eq!(heap.quick_inherited(object, key), inherited);
            let bare = metatable(&mut heap, "__name", text);
            heap.set_metatable(object, Some(bare)).unwrap();
            assert_eq!(heap.quick_inherited(object, key), None);
        }

        let mut links = vec![(0, Next::Table); MAX_STEPS];
        links.push((1, Next::Nothing));
        let all = Value::Table(chain(&mut heap, &links));
        let rest = Value::Table(chain(&mut heap, &links[1..]));
        assert_eq!(heap.quick_inherited(all, key), None);
        let (value, _) = heap.quick_inherited(rest, key).unwrap();
        assert_eq!(value, Value::Integer(0));
    }

    #[test]
    fn a_field_is_left_to_the_general_code_for_a_long_key_a_stale_handle_or_a_weak_metatable() {
        let mut heap = Heap::with_seed(0);
        ask_for_index(&mut heap);
        let long = named(&mut heap, &"long".repeat(11));
        let key = named(&mut heap, FIELDS[0]);
        let table = Value::Table(chain(&mut heap, &[(0, Next::NoIndex)]));
        assert_eq!(heap.quick_inherited(table, long), None);
        assert_eq!(heap.quick_inherited(table, STALE), None);
        for gone in [Value::Table(STALE), Value::Userdata(STALE)] {
            assert_eq!(heap.quick_inherited(gone, key), None);
        }
        assert!(heap.quick_inherited(table, key).is_some());
        // The `__index` of a metatable whose own entries may be dead.
        let meta = heap.metatable(table).unwrap().unwrap();
        let mode = string(&mut heap, "k");
        let weak = metatable(&mut heap, "__mode", mode);
        heap.set_metatable(Value::Table(meta), Some(weak)).unwrap();
        assert_eq!(heap.quick_inherited(table, key), None);
    }

    #[test]
    fn an_element_is_read_and_replaced_where_the_general_code_finds_it() {
        let mut heap = Heap::with_seed(0);
        for len in 0..4 {
            let values: Vec<Value> = (0..len).map(Value::Integer).collect();
            // A tuple is a sequence as a list is one.
            let list = heap
                .sequences
                .insert(Sequence::default(), &mut heap.meter)
                .unwrap();
            for &value in &values {
                heap.list_append(list, value).unwrap();
            }
            for index in (-5..5).chain([i64::MIN, i64::MAX]) {
                let key = Value::Integer(index);
                let element = heap.element(list, "list", key).ok();
                assert_eq!(heap.quick_element(list, index), element, "{index}");
                let replaced = heap.quick_replace(list, index, Value::Nil);
                assert_eq!(replaced, element, "{index}");
                if let Some(element) = element {
                    assert_eq!(heap.element(list, "list", key), Ok(Value::Nil));
                    heap.list_store(list, key, element).unwrap();
                }
                assert_eq!(heap.elements(list), Ok(&values[..]));
            }
        }
        assert_eq!(heap.quick_element(STALE, 0), None);
        assert_eq!(heap.quick_replace(STALE, 0, Value::Nil), None);
    }

    #[test]
    fn a_closure_gives_its_cells_and_its_prototype() {
        let mut heap = Heap::with_seed(0);
        let five = Cell::Closed(Value::Integer(5));
        let proto = heap.load(Prototype::default()).unwrap();
        let cell = heap.cells.insert(five, &mut heap.meter).unwrap();
        let closure = heap.create_closure(proto, vec![cell]).unwrap();
        assert_eq!(heap.upvalue_cell(closure, 0), Some(five));
        *heap.upvalue_cell_mut(closure, 0).unwrap() = Cell::Closed(Value::Nil);
        assert_eq!(
            heap.upvalue_cell(closure, 0),
            Some(Cell::Closed(Value::Nil))
        );
        let (callee, body) = heap.callee(closure).unwrap();
        assert_eq!((callee, body.params), (proto, 0));
        // A closure whose prototype and cell are gone, as only a bug of the host leaves one.
        let broken = heap.create_closure(STALE, vec![STALE]).unwrap();
        for (closure, upvalue) in [(closure, 1), (STALE, 0), (broken, 0)] {
            assert_eq!(heap.upvalue_cell(closure, upvalue), None);
            assert_eq!(heap.upvalue_cell_mut(closure, upvalue), None);
        }
        assert!(heap.callee(STALE).is_none());
        assert!(heap.callee(broken).is_none());
    }

    #[test]
    fn the_budget_left_is_what_the_running_call_may_still_take() {
        let mut heap = Heap::with_seed(0);
        heap.set_limits(Limits::none());
        assert_eq!(heap.budget_left(), 1 << 62);
        heap.set_limits(Limits::none().instructions(100));
        heap.count_instructions(30);
        heap.work.add(5);
        assert_eq!(heap.budget_left(), 65);
        heap.start_budget();
        assert_eq!(heap.budget_left(), 100);
        heap.count_instructions(101);
        assert_eq!(heap.budget_left(), 0);
        heap.set_limits(Limits::none().instructions(u64::MAX));
        assert_eq!(heap.budget_left(), 1 << 62);
        // The count stops at the largest number, as the general code's does.
        heap.count_instructions(u64::MAX);
        assert_eq!(heap.collector.instructions, u64::MAX);
    }

    #[test]
    fn a_count_is_signed_as_far_as_memory_holds_one() {
        assert_eq!((signed(0), signed(7)), (0, 7));
        assert_eq!(signed(usize::MAX >> 1), isize::MAX.try_into().unwrap());
    }
}
