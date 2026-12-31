//! The operators and the tests: what the interpreter does for each arithmetic, bitwise, and unary
//! operator, for `#`, for the comparisons, `in`, and `is`, and for the tests of truth. A module of
//! its own because these share the rules of the language spec's "Meanings" and need the heap only
//! for strings and tables; the rules on numbers alone are in `crate::number`.
//!
//! Each operator works on numbers, and on strings where it takes them, without a metamethod. For
//! any other operands it calls the metamethod of the first that has one, then the second's, and
//! raises its error when neither does.
//!
//! An operator whose work grows with its operands counts that work before it starts, one unit for
//! each 64 bytes of strings and one for each value of a collection (ADR-0107), as `super::budget`
//! says.

use std::cmp::Ordering;

use super::compare::{Question, sequences};
use super::interpreter::integer;
use super::metamethods::{Finish, Then, is_number};
use super::{Frame, Vm};
use crate::collection::SetOp;
use crate::meta::Event;
use crate::number::{self, Arithmetic, Bitwise};
use crate::work::byte_units;
use crate::{Arenas, Error, Handle, Value};

/// Returns the metamethod event of an arithmetic operator.
const fn arithmetic_event(op: Arithmetic) -> Event {
    match op {
        Arithmetic::Add => Event::Add,
        Arithmetic::Subtract => Event::Sub,
        Arithmetic::Multiply => Event::Mul,
        Arithmetic::Modulo => Event::Mod,
        Arithmetic::Power => Event::Pow,
        Arithmetic::Divide => Event::Div,
        Arithmetic::FloorDivide => Event::IDiv,
    }
}

/// Returns the metamethod event of a bitwise operator.
const fn bitwise_event(op: Bitwise) -> Event {
    match op {
        Bitwise::And => Event::BAnd,
        Bitwise::Or => Event::BOr,
        Bitwise::Xor => Event::BXor,
        Bitwise::ShiftLeft => Event::Shl,
        Bitwise::ShiftRight => Event::Shr,
    }
}

/// Returns whether two values compare without a metamethod: two numbers, or two strings. Two
/// lists, two tuples, and two sets compare before this is asked.
const fn ordered(a: Value, b: Value) -> bool {
    is_number(a) && is_number(b) || matches!((a, b), (Value::String(_), Value::String(_)))
}

/// Returns whether `a op b` for an arithmetic operator takes a list, a tuple, or a set without a
/// metamethod: `+` of two lists or two tuples, `*` of one and a number, in either order, and `-` of
/// two sets.
const fn collection_arithmetic(op: Arithmetic, a: Value, b: Value) -> bool {
    match op {
        Arithmetic::Add => sequences(a, b),
        Arithmetic::Multiply => {
            matches!(a, Value::List(_) | Value::Tuple(_)) && is_number(b)
                || is_number(a) && matches!(b, Value::List(_) | Value::Tuple(_))
        }
        Arithmetic::Subtract => matches!((a, b), (Value::Set(_), Value::Set(_))),
        Arithmetic::Modulo | Arithmetic::Power | Arithmetic::Divide | Arithmetic::FloorDivide => {
            false
        }
    }
}

/// Returns the set operator a bitwise operator is for two sets: `|`, `&`, or `^`.
const fn set_operator(op: Bitwise) -> Option<SetOp> {
    match op {
        Bitwise::Or => Some(SetOp::Union),
        Bitwise::And => Some(SetOp::Intersection),
        Bitwise::Xor => Some(SetOp::SymmetricDifference),
        Bitwise::ShiftLeft | Bitwise::ShiftRight => None,
    }
}

/// Moves `frame` past the next instruction, a jump, unless a test's `result` is `jump_if`, as each
/// test of the bytecode spec's "Jumps and tests" does. Returns `None`: the frame goes on.
pub(super) const fn branch(frame: &mut Frame, result: bool, jump_if: bool) -> Option<usize> {
    if result != jump_if {
        frame.pc = frame.pc.saturating_add(1);
    }
    None
}

/// Returns whether `needle` occurs in `haystack`, in time linear in their lengths and with no
/// memory of its own, so that no pair of strings makes `in` run long, or take more memory than the
/// strings do (ADR-0109). The empty string occurs in every string.
///
/// It is the two-way search of Maxime Crochemore and Dominique Perrin's "Two-way string-matching"
/// (1991), which glibc's `memmem` and Rust's `str::find` use too. [`cut`] splits the needle in two.
/// At each place in the haystack, the search compares the second part from its start, and the first
/// part only once all of the second fits. The cut is such that no occurrence starts between a place
/// where the second part stops fitting and one byte past that point, so the search never looks
/// back further than the first part.
fn occurs(needle: &[u8], haystack: &[u8]) -> bool {
    let (cut, period) = cut(needle);
    let Some(&first) = needle.get(cut) else {
        return true;
    };
    // When the first part comes again one period later, the whole needle repeats itself at that
    // distance. Otherwise no occurrence starts before the longer part has been passed.
    let repeats = needle[period..].starts_with(&needle[..cut]);
    let shift = if repeats {
        period
    } else {
        cut.max(needle.len() - cut) + 1
    };
    // The bytes at the needle's start that the place before this one showed to fit.
    let mut known = 0;
    let mut at = 0;
    loop {
        if known == 0 {
            // No occurrence starts before the second part's first byte fits.
            let rest = haystack.get(at + cut..).unwrap_or_default();
            let Some(skipped) = rest.iter().position(|&byte| byte == first) else {
                return false;
            };
            at += skipped;
        }
        let Some(window) = haystack.get(at..at + needle.len()) else {
            return false;
        };
        let start = known.max(cut);
        let fits = needle[start..]
            .iter()
            .zip(&window[start..])
            .take_while(|(a, b)| a == b)
            .count();
        if start + fits < needle.len() {
            at += start + fits - cut + 1;
            known = 0;
        } else if needle[known.min(cut)..cut] == window[known.min(cut)..cut] {
            return true;
        } else {
            at += shift;
            known = if repeats { needle.len() - period } else { 0 };
        }
    }
}

/// Returns where [`occurs`] cuts `needle`, and the period of the part from there on: the least
/// distance at which it repeats itself. The cut is the later start of its two greatest suffixes, by
/// the order of bytes and by the opposite order.
fn cut(needle: &[u8]) -> (usize, usize) {
    let forward = greatest_suffix(needle, |a, b| a < b);
    let backward = greatest_suffix(needle, |a, b| a > b);
    if forward.0 > backward.0 {
        forward
    } else {
        backward
    }
}

/// Returns the start and the period of the greatest suffix of `needle`, by the order in which
/// `less` compares bytes.
fn greatest_suffix(needle: &[u8], less: fn(u8, u8) -> bool) -> (usize, usize) {
    // The greatest suffix found so far starts at `start` and repeats itself every `period` bytes
    // up to `next`, where the suffix it is compared with starts, `offset` bytes of which are equal.
    let (mut start, mut period) = (0, 1);
    let (mut next, mut offset) = (1, 0);
    while let Some(&byte) = needle.get(next + offset) {
        let greatest = needle[start + offset];
        if byte == greatest {
            offset += 1;
            if offset == period {
                next += period;
                offset = 0;
            }
        } else if less(byte, greatest) {
            next += offset + 1;
            offset = 0;
            period = next - start;
        } else {
            start = next;
            next += 1;
            offset = 0;
            period = 1;
        }
    }
    (start, period)
}

impl Vm {
    /// Puts `a op b` in register `dst`, or calls the operator's metamethod. Two strings with `+`
    /// join into a new string, and so do two lists or two tuples into a new one; a list or a tuple
    /// `*` an integer repeats it; and `-` of two sets is their difference (ADR-0026).
    pub(super) fn arithmetic(
        &mut self,
        frame: &mut Frame,
        dst: u8,
        op: Arithmetic,
        a: Value,
        b: Value,
    ) -> Result<(), Error> {
        let needs = Self::needs_arithmetic_metamethod(op == Arithmetic::Add, a, b)
            && !collection_arithmetic(op, a, b);
        self.binary(
            frame,
            dst,
            (a, b),
            arithmetic_event(op),
            needs,
            move |vm, a, b| match (op, a, b) {
                (Arithmetic::Add, Value::String(a), Value::String(b)) => vm.join_strings(a, b),
                (Arithmetic::Add, Value::List(a), Value::List(b)) => {
                    vm.within_budget(|heap| heap.concatenate(a, b, Value::List))
                }
                (Arithmetic::Add, Value::Tuple(a), Value::Tuple(b)) => {
                    vm.within_budget(|heap| heap.concatenate(a, b, Value::Tuple))
                }
                (Arithmetic::Multiply, Value::List(list), times)
                | (Arithmetic::Multiply, times, Value::List(list))
                    if is_number(times) =>
                {
                    vm.within_budget(|heap| heap.repeat(list, times, Value::List))
                }
                (Arithmetic::Multiply, Value::Tuple(tuple), times)
                | (Arithmetic::Multiply, times, Value::Tuple(tuple))
                    if is_number(times) =>
                {
                    vm.within_budget(|heap| heap.repeat(tuple, times, Value::Tuple))
                }
                (Arithmetic::Subtract, Value::Set(a), Value::Set(b)) => {
                    vm.within_budget(|heap| heap.set_operation(SetOp::Difference, a, b))
                }
                _ => number::arithmetic(op, a, b),
            },
        )
    }

    /// Returns a new string, the bytes of `a` followed by those of `b`, as a counted reference.
    fn join_strings(&mut self, a: Handle, b: Handle) -> Result<Value, Error> {
        let mut joined = Vec::new();
        let len = self.both_lengths(a, b);
        self.spend(byte_units(len))
            .and_then(|()| self.heap.reserve_exact(&mut joined, len, 1))
            .and_then(|()| {
                [a, b].into_iter().try_for_each(|part| {
                    self.heap
                        .string_bytes(part)
                        .map(|bytes| joined.extend_from_slice(bytes))
                })
            })
            .and_then(|()| self.heap.create_string_from(joined))
    }

    /// Puts `a op b` in register `dst`, for a bitwise operator, or calls its metamethod: two
    /// integers take it without one, and so do two sets `|`, `&`, and `^`, which give their union,
    /// intersection, and symmetric difference (ADR-0026).
    pub(super) fn bitwise(
        &mut self,
        frame: &mut Frame,
        dst: u8,
        op: Bitwise,
        a: Value,
        b: Value,
    ) -> Result<(), Error> {
        let sets = match (a, b, set_operator(op)) {
            (Value::Set(a), Value::Set(b), Some(op)) => Some((op, a, b)),
            _ => None,
        };
        let needs = !matches!((a, b), (Value::Integer(_), Value::Integer(_))) && sets.is_none();
        self.binary(
            frame,
            dst,
            (a, b),
            bitwise_event(op),
            needs,
            move |vm, a, b| match sets {
                Some((op, a, b)) => vm.within_budget(|heap| heap.set_operation(op, a, b)),
                None => number::bitwise(op, a, b),
            },
        )
    }

    /// Puts what `operator` gives for register `src` in register `dst`, for unary `+`, which takes
    /// only numbers and has no metamethod (ADR-0024).
    pub(super) fn unary(
        &mut self,
        frame: &Frame,
        dst: u8,
        src: u8,
        operator: fn(Value) -> Result<Value, Error>,
    ) -> Result<(), Error> {
        operator(self.register(frame, src))
            .and_then(|value| self.put(super::interpreter::slot(frame, dst), value))
    }

    /// Puts `#R[src]` in register `dst`: a string's length in bytes, a list's, a tuple's, or a
    /// set's exact length, or the result of the value's `__len` metamethod, or a table's border
    /// when it has none. A string or a collection never calls `__len`.
    pub(super) fn length(&mut self, frame: &mut Frame, dst: u8, src: u8) -> Result<(), Error> {
        let value = self.register(frame, src);
        let needs = !matches!(
            value,
            Value::String(_) | Value::List(_) | Value::Tuple(_) | Value::Set(_)
        );
        self.binary(
            frame,
            dst,
            (value, value),
            Event::Len,
            needs,
            |vm, value, _| vm.raw_length(value),
        )
    }

    /// Returns `#value` without a metamethod: a string's length in bytes, a list's, a tuple's, or
    /// a set's exact length, or a table's border.
    ///
    /// # Errors
    ///
    /// Returns [`Error::Length`] for a value of any other type.
    pub(super) fn raw_length(&mut self, value: Value) -> Result<Value, Error> {
        match value {
            Value::String(handle) => self
                .heap
                .string_bytes(handle)
                .map(|bytes| integer(bytes.len())),
            Value::Table(handle) => self.heap.table_length(handle).map(Value::Integer),
            Value::List(handle) | Value::Tuple(handle) => self
                .heap
                .elements(handle)
                .map(|values| integer(values.len())),
            Value::Set(handle) => self.heap.set_len(handle).map(integer),
            other => Err(Error::Length(other.type_name())),
        }
    }

    /// Runs `EQ` on `a` and `b`, skipping the next instruction unless their equality is `jump_if`:
    /// two tables, or two userdata, that aren't the same object are equal when the `__eq`
    /// metamethod of the first that has one says so; two lists or two tuples when they have the
    /// same length and each pair of elements is equal, by `==`; two sets when they have the same
    /// members; and every other pair compares without metamethods.
    pub(super) fn equal(
        &mut self,
        frame: &mut Frame,
        a: Value,
        b: Value,
        jump_if: bool,
    ) -> Result<(), Error> {
        if self.resuming(frame) || sequences(a, b) && a != b {
            return self
                .comparison(frame, Question::Equal(a, b))
                .map(|answer| Self::finish_test(frame, answer, jump_if));
        }
        if let (Value::Set(x), Value::Set(y)) = (a, b) {
            return self
                .within_budget(|heap| heap.sets_equal(x, y))
                .map(|equal| branch_on(frame, equal, jump_if));
        }
        let handler = match (a, b) {
            (Value::Table(x), Value::Table(y)) | (Value::Userdata(x), Value::Userdata(y))
                if x != y =>
            {
                self.binary_handler(a, b, Event::Eq)
            }
            _ => Ok(Value::Nil),
        };
        handler.and_then(|handler| {
            if handler == Value::Nil {
                self.raw_equal(a, b)
                    .map(|equal| branch_on(frame, equal, jump_if))
            } else {
                let at = self.stack.len();
                let finish = Finish::Truth(Then::Branch(jump_if));
                self.call_meta(frame, handler, &[a, b], at, finish)
            }
        })
    }

    /// Runs an ordering test: `a < b`, or `a <= b` when `or_equal` is set, skipping the next
    /// instruction unless its result is `jump_if`. Two numbers and two strings compare without a
    /// metamethod; two lists or two tuples by the first pair of elements that isn't equal, or by
    /// their lengths, as Python orders them; two sets as a subset of the other; and any other pair
    /// calls the `__lt` or `__le` metamethod of the first that has one.
    pub(super) fn compare(
        &mut self,
        frame: &mut Frame,
        a: Value,
        b: Value,
        or_equal: bool,
        jump_if: bool,
    ) -> Result<(), Error> {
        if self.resuming(frame) || sequences(a, b) {
            return self
                .comparison(frame, Question::Order(a, b, or_equal))
                .map(|answer| Self::finish_test(frame, answer, jump_if));
        }
        if let (Value::Set(x), Value::Set(y)) = (a, b) {
            return self
                .within_budget(|heap| heap.subset(x, y, !or_equal))
                .map(|result| branch_on(frame, result, jump_if));
        }
        let event = if or_equal { Event::Le } else { Event::Lt };
        let handler = if ordered(a, b) {
            Ok(Value::Nil)
        } else {
            self.binary_handler(a, b, event)
        };
        handler.and_then(|handler| {
            if handler == Value::Nil {
                self.order(a, b, or_equal)
                    .map(|result| branch_on(frame, result, jump_if))
            } else {
                let at = self.stack.len();
                let finish = Finish::Truth(Then::Branch(jump_if));
                self.call_meta(frame, handler, &[a, b], at, finish)
            }
        })
    }

    /// Runs `IN`: `key in container`, skipping the next instruction unless its result is
    /// `jump_if`. A container whose metatable has `__contains` decides by calling it with itself
    /// and the key, and the truth of its result is the answer (ADR-0024). Otherwise a list or a
    /// tuple holds the key when an element `==` it, and a set when a member equals it as a table's
    /// key does.
    pub(super) fn membership(
        &mut self,
        frame: &mut Frame,
        key: Value,
        container: Value,
        jump_if: bool,
    ) -> Result<(), Error> {
        if self.resuming(frame) {
            return self
                .comparison(frame, Question::Contains(container, key))
                .map(|answer| Self::finish_test(frame, answer, jump_if));
        }
        self.heap
            .metamethod(container, Event::Contains)
            .and_then(|handler| {
                if handler == Value::Nil {
                    match container {
                        Value::List(_) | Value::Tuple(_) => self
                            .comparison(frame, Question::Contains(container, key))
                            .map(|answer| Self::finish_test(frame, answer, jump_if)),
                        _ => self
                            .contains(key, container)
                            .map(|found| branch_on(frame, found, jump_if)),
                    }
                } else {
                    let at = self.stack.len();
                    let finish = Finish::Truth(Then::Branch(jump_if));
                    self.call_meta(frame, handler, &[container, key], at, finish)
                }
            })
    }

    /// Returns whether `a` and `b` are equal without metamethods, as [`Heap::raw_equal`] finds it,
    /// after counting the bytes that it compares.
    ///
    /// # Errors
    ///
    /// Returns [`Error::InstructionLimit`] when its work units would pass the instruction limit,
    /// and the error of [`Heap::raw_equal`].
    ///
    /// [`Heap::raw_equal`]: crate::Heap::raw_equal
    pub(super) fn raw_equal(&mut self, a: Value, b: Value) -> Result<bool, Error> {
        self.spend(self.heap.equal_units(a, b))
            .and_then(|()| self.heap.raw_equal(a, b))
    }

    /// Returns the length of the string `a` plus that of `b`.
    fn both_lengths(&self, a: Handle, b: Handle) -> usize {
        self.heap
            .string_len(a)
            .saturating_add(self.heap.string_len(b))
    }

    /// Returns whether `a < b`, or `a <= b` when `or_equal` is set, without metamethods: for two
    /// numbers by value, and for two strings by their bytes, as C's `strcmp` orders them. Two
    /// strings count the bytes of the shorter one, the most that the comparison reads of either.
    ///
    /// # Errors
    ///
    /// Returns [`Error::Compare`] for any other pair, naming `a`'s type, then `b`'s, and
    /// [`Error::InstructionLimit`] when its work units would pass the instruction limit.
    pub(super) fn order(&mut self, a: Value, b: Value, or_equal: bool) -> Result<bool, Error> {
        let numbers = if or_equal {
            number::less_equal(a, b)
        } else {
            number::less_than(a, b)
        };
        match (numbers, a, b) {
            (Some(result), _, _) => Ok(result),
            (None, Value::String(a), Value::String(b)) => {
                let shorter = self.heap.string_len(a).min(self.heap.string_len(b));
                self.spend(byte_units(shorter)).and_then(|()| {
                    self.heap.string_bytes(a).and_then(|a| {
                        self.heap.string_bytes(b).map(|b| match a.cmp(b) {
                            Ordering::Less => true,
                            Ordering::Equal => or_equal,
                            Ordering::Greater => false,
                        })
                    })
                })
            }
            _ => Err(Error::Compare {
                left: a.type_name(),
                right: b.type_name(),
            }),
        }
    }

    /// Returns whether `key in container`: whether a table has an entry for `key`, or a set a
    /// member equal to it, without metamethods, or whether a string occurs in another as plain text
    /// (ADR-0024). A search in a string counts the bytes of both, since it reads each of them once.
    ///
    /// # Errors
    ///
    /// Returns [`Error::MembershipInString`] when `container` is a string and `key` isn't,
    /// [`Error::Unhashable`] when `container` is a table or a set and `key` a list or a set,
    /// [`Error::Membership`] when `container` is neither a table, a set, nor a string, and
    /// [`Error::InstructionLimit`] when a search's work units would pass the instruction limit.
    pub(super) fn contains(&mut self, key: Value, container: Value) -> Result<bool, Error> {
        match (key, container) {
            (_, Value::Set(set)) => self.heap.set_contains(set, key),
            (_, Value::Table(table)) => self.heap.table_get(table, key).and_then(|value| {
                self.heap
                    .release(value)
                    .map(|()| !matches!(value, Value::Nil))
            }),
            (Value::String(needle), Value::String(haystack)) => self
                .spend(byte_units(self.both_lengths(needle, haystack)))
                .and_then(|()| self.heap.string_bytes(needle))
                .and_then(|needle| {
                    self.heap
                        .string_bytes(haystack)
                        .map(|haystack| occurs(needle, haystack))
                }),
            (other, Value::String(_)) => Err(Error::MembershipInString(other.type_name())),
            (_, other) => Err(Error::Membership(other.type_name())),
        }
    }
}

/// Moves `frame` past the next instruction unless `result` is `jump_if`, as [`branch`] does, for a
/// test whose handler returns nothing.
fn branch_on(frame: &mut Frame, result: bool, jump_if: bool) {
    branch(frame, result, jump_if);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_needle_occurs_where_its_bytes_appear_in_order() {
        let cases: [(&[u8], &[u8], bool); 11] = [
            (b"", b"", true),
            (b"", b"abc", true),
            (b"b", b"abc", true),
            (b"abc", b"abc", true),
            (b"abcd", b"abc", false),
            (b"ac", b"abc", false),
            (b"aab", b"aaab", true),
            (b"abab", b"abaabab", true),
            (b"abac", b"ababac", true),
            (b"\0", b"a\0b", true),
            // After `aa`, the `b` must fall back twice, to no match; one step back would keep an
            // `a` matched and find `aaa` in the `baa` that follows.
            (b"aaa", b"aabaa", false),
        ];
        for (needle, haystack, found) in cases {
            assert_eq!(occurs(needle, haystack), found, "{needle:?} {haystack:?}");
        }
    }

    #[test]
    fn a_search_finds_what_comparing_at_every_place_finds() {
        /// Returns every string of `len` bytes made of `letters`.
        fn strings(letters: &[u8], len: u32) -> Vec<Vec<u8>> {
            let base = letters.len();
            (0..base.pow(len))
                .map(|n| {
                    (0..len)
                        .map(|digit| letters[n / base.pow(digit) % base])
                        .collect()
                })
                .collect()
        }
        // Two letters give every way in which a needle can repeat itself, and three give every
        // order of its greatest suffixes.
        for (letters, needles, haystacks) in [(&b"ab"[..], 0..=7, 11), (b"abc", 0..=4, 6)] {
            let haystacks = strings(letters, haystacks);
            for needle in needles.flat_map(|len| strings(letters, len)) {
                for haystack in &haystacks {
                    let found =
                        needle.is_empty() || haystack.windows(needle.len()).any(|w| w == needle);
                    assert_eq!(occurs(&needle, haystack), found, "{needle:?} {haystack:?}");
                }
            }
        }
    }

    #[test]
    fn a_search_runs_in_time_linear_in_the_lengths() {
        // A naive search compares about 500,000 bytes at each of 500,000 places.
        let haystack = vec![b'a'; 1_000_000];
        let mut needle = vec![b'a'; 500_000];
        needle.push(b'b');
        assert!(!occurs(&needle, &haystack));
        // A needle that fits everywhere but in its first byte.
        needle.rotate_right(1);
        assert!(!occurs(&needle, &haystack));
    }
}
