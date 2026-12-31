//! The budget for the memory of reading a source: [`Meter`] counts the bytes that the lexer, the
//! parser, and the compact tree's builder hold in their lists, by a fixed charge for each element
//! of each list, and refuses a charge that would pass the budget that [`Limits`](crate::Limits)
//! sets (ADR-0042: reading a source takes at most 176 bytes per byte, counted by a state's memory
//! limit).
//!
//! A module of its own because the three parts count alike: each grows its lists only through
//! the functions here, so every list is sized by a rule of Lunite's own and reserved exactly,
//! and the same source counts the same bytes on every target. The count never comes from what the
//! allocator returns, as the heap's count doesn't (ADR-0021: bytes counted alike on all targets).
//!
//! A refusal sticks: once the meter has refused a charge, or the system an allocation, the meter
//! refuses every later charge, and the functions here add nothing more to any list. So the part
//! that reads the source can finish its step without checking after each push, and check the meter
//! once, at a point of its own.

use std::collections::TryReserveError;
use std::hint;

use crate::compact::{
    AttName, Branch, Comparison, Expr, ExprId, FStringPart, Function, Name, Stat, StatId,
    TableField, Target,
};
use crate::{Error, Event, Habit, LexError, NodeKind, ParseError, Token, Trivia};

/// The capacity a list takes when it first grows by doubling, as the heap's buffers do.
const MIN_CAPACITY: usize = 4;

/// The bytes that the small allocations of one error take at most, besides its copies of the
/// source's text: the error's own box, its habit's, and its place in the list of errors when that
/// is short.
const ERROR_PARTS: usize = 1_024;

/// Why a [`Meter`] refuses every charge.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Refusal {
    /// A charge would have passed the budget.
    OverBudget,
    /// The system refused an allocation.
    OutOfMemory,
}

/// Counts the bytes that reading a source holds, against a budget.
///
/// A charge that would take the count past the budget is refused, and so is every charge after
/// it, so the count never passes the budget. Every charge after an allocation that the system
/// refused is refused too.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Meter {
    /// The bytes counted.
    bytes: u64,
    /// The most bytes the count may reach.
    budget: u64,
    /// Why the meter refuses every charge, or `None` while it refuses none.
    refusal: Option<Refusal>,
}

impl Meter {
    /// Returns a meter that counts `bytes` already, the charges of what an earlier step of the
    /// reading holds, against `budget`.
    pub(crate) const fn new(bytes: u64, budget: u64) -> Self {
        Self {
            bytes,
            budget,
            refusal: if bytes > budget {
                Some(Refusal::OverBudget)
            } else {
                None
            },
        }
    }

    /// Returns the bytes counted.
    pub(crate) const fn bytes(&self) -> u64 {
        self.bytes
    }

    /// Returns the budget.
    pub(crate) const fn budget(&self) -> u64 {
        self.budget
    }

    /// Returns whether the meter has refused a charge, or the system an allocation.
    pub(crate) const fn has_refused(&self) -> bool {
        self.refusal.is_some()
    }

    /// Adds `bytes` to the count and returns `true`, or, when the count would pass the budget or
    /// the meter or the system has refused before, counts nothing and returns `false`.
    pub(crate) const fn charge(&mut self, bytes: u64) -> bool {
        if self.has_refused() {
            return false;
        }
        let total = self.bytes.saturating_add(bytes);
        if total > self.budget {
            self.refusal = Some(Refusal::OverBudget);
            return false;
        }
        self.bytes = total;
        true
    }

    /// Returns whether the system gave the memory that `reserved` says was asked for, and refuses
    /// every charge from now on if it didn't.
    fn given(&mut self, reserved: Result<(), TryReserveError>) -> bool {
        if reserved.is_err() {
            self.refusal = Some(Refusal::OutOfMemory);
        }
        reserved.is_ok()
    }

    /// Returns whether an error can take a copy of `len` bytes of the source, and the small
    /// allocations that come with one, none of which can say that the system refused it. It asks
    /// the system for all of them at once and gives them back, so that they find room, and refuses
    /// every charge from now on if the system refuses. It charges nothing: the error's own charge
    /// comes when it goes in its list.
    pub(crate) fn has_room_for_error(&mut self, len: usize) -> bool {
        let mut whole: Vec<u8> = Vec::new();
        let asked = whole.try_reserve_exact(len.saturating_add(ERROR_PARTS));
        // The compiler may leave out an allocation that nothing looks at.
        hint::black_box(&whole);
        !self.has_refused() && self.given(asked)
    }

    /// Takes `bytes` off the count, for memory given back.
    pub(crate) const fn refund(&mut self, bytes: u64) {
        self.bytes = self.bytes.saturating_sub(bytes);
    }

    /// Returns [`Error::OverBudget`] if the meter has refused a charge, or [`Error::OutOfMemory`]
    /// if the system refused an allocation first.
    pub(crate) const fn check(&self) -> Result<(), Error> {
        match self.refusal {
            None => Ok(()),
            Some(Refusal::OverBudget) => Err(Error::OverBudget {
                budget: self.budget,
            }),
            Some(Refusal::OutOfMemory) => Err(Error::OutOfMemory),
        }
    }
}

/// A type whose values a list of the reading holds, with the bytes each element of such a list
/// counts.
pub(crate) trait Charged: Sized {
    /// The bytes that each element of a list's capacity counts, the same on every target.
    /// [`charge_of`] checks at compile time that it is no smaller than the type's size.
    const CHARGE: u64;
}

/// Returns the bytes that `len` elements of `T` count.
///
/// The build fails for a type whose charge is smaller than its size on the target being built.
pub(crate) const fn charge_of<T: Charged>(len: usize) -> u64 {
    const {
        assert!(
            size_of::<T>() as u64 <= T::CHARGE,
            "an element's charge is smaller than its size"
        );
    }
    (len as u64).saturating_mul(T::CHARGE)
}

/// How a list grows when it is full.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Growth {
    /// To twice its capacity, and to at least 4 elements, as the heap's buffers grow.
    Double,
    /// By a quarter of its capacity, and 8 elements more, so that it holds at most about a
    /// quarter more room than it needs.
    Quarter,
    /// To exactly the elements it must hold.
    Exact,
}

impl Growth {
    /// Returns the capacity that a full list of `capacity` elements grows to.
    const fn grown(self, capacity: usize) -> usize {
        match self {
            Self::Double => {
                let doubled = capacity.saturating_mul(2);
                if doubled > MIN_CAPACITY {
                    doubled
                } else {
                    MIN_CAPACITY
                }
            }
            Self::Quarter => capacity.saturating_add(capacity / 4).saturating_add(8),
            Self::Exact => capacity,
        }
    }
}

/// Makes room in `list` for `additional` more elements, and returns whether it did.
///
/// A list without the room grows as `growth` says, or to just the elements it must hold when that
/// is more, and reserves exactly that capacity. The meter is charged for each element of capacity
/// added first, and when it refuses, or has refused before, or the system refuses the memory, the
/// list is left as it is, and this returns `false`.
pub(crate) fn make_room<T: Charged>(
    list: &mut Vec<T>,
    additional: usize,
    growth: Growth,
    meter: &mut Meter,
) -> bool {
    if meter.has_refused() {
        return false;
    }
    let capacity = list.capacity();
    let needed = list.len().saturating_add(additional);
    if needed <= capacity {
        return true;
    }
    let target = growth.grown(capacity).max(needed);
    meter.charge(charge_of::<T>(target - capacity))
        && meter.given(list.try_reserve_exact(target - list.len()))
}

/// Appends `item` to `list`, which grows as `growth` says when it is full, and returns whether it
/// did, as [`make_room`] decides.
pub(crate) fn push<T: Charged>(
    list: &mut Vec<T>,
    item: T,
    growth: Growth,
    meter: &mut Meter,
) -> bool {
    let room = make_room(list, 1, growth, meter);
    if room {
        list.push(item);
    }
    room
}

/// Appends each of `items` to `list`, as [`push`] appends one: once the meter refuses, the rest
/// are dropped.
pub(crate) fn extend<T: Charged>(
    list: &mut Vec<T>,
    items: impl IntoIterator<Item = T>,
    growth: Growth,
    meter: &mut Meter,
) {
    for item in items {
        push(list, item, growth, meter);
    }
}

/// Gives back the room `list` holds beyond its elements, and refunds its charge.
pub(crate) fn shrink<T: Charged>(list: &mut Vec<T>, meter: &mut Meter) {
    let capacity = list.capacity();
    list.shrink_to_fit();
    meter.refund(charge_of::<T>(capacity - list.capacity()));
}

/// Frees `list`, and refunds the charge of its capacity.
pub(crate) fn release<T: Charged>(list: Vec<T>, meter: &mut Meter) {
    meter.refund(charge_of::<T>(list.capacity()));
}

/// Returns the bytes that a parse error counts while it is held, behind its `Box`: the error
/// itself, the bytes of its `near` text and of the attribute its kind names, and its habit, behind
/// a `Box` of its own.
pub(crate) fn error_charge(error: &ParseError) -> u64 {
    let near = match &error.near {
        Some(crate::Near::Text(text)) => text.capacity(),
        Some(crate::Near::Eof) | None => 0,
    };
    let name = match &error.kind {
        crate::ParseErrorKind::UnknownAttribute { name } => name.capacity(),
        _ => 0,
    };
    charge_of::<ParseError>(1)
        .saturating_add(charge_of::<u8>(near))
        .saturating_add(charge_of::<u8>(name))
        .saturating_add(charge_of::<Habit>(usize::from(error.habit.is_some())))
}

/// Returns the bytes that `events`, as [`parse`](crate::parse) returns them, count: each event,
/// and each parse error that an [`Event::Error`] holds.
pub(crate) fn events_charge(events: &[Event]) -> u64 {
    events
        .iter()
        .filter_map(|event| match event {
            Event::Error(error) => Some(error_charge(error)),
            Event::Start(_) | Event::Token(..) | Event::Finish => None,
        })
        .fold(charge_of::<Event>(events.len()), u64::saturating_add)
}

/// Implements [`Charged`] for each type, with its charge in bytes.
macro_rules! charges {
    ($($type:ty => $charge:expr),* $(,)?) => {
        $(impl Charged for $type {
            const CHARGE: u64 = $charge;
        })*
    };
}

charges! {
    u8 => 1,
    u32 => 4,
    usize => 8,
    Token => 28,
    Trivia => 16,
    LexError => 48,
    Event => 16,
    NodeKind => 1,
    ParseError => 72,
    Habit => 20,
    Option<Box<ParseError>> => 8,
    Stat => 60,
    Expr => 64,
    Function => 52,
    Name => 20,
    Target => 40,
    AttName => 24,
    Branch => 12,
    TableField => 28,
    Comparison => 20,
    FStringPart => 32,
    StatId => 4,
    ExprId => 4,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn refuses_a_charge_past_the_budget_and_every_charge_after_it() {
        let mut meter = Meter::new(10, 20);
        assert!(meter.charge(10));
        assert_eq!(meter.bytes(), 20);
        assert_eq!(meter.check(), Ok(()));
        assert!(!meter.charge(1));
        assert_eq!(meter.bytes(), 20);
        meter.refund(15);
        assert_eq!(meter.bytes(), 5);
        assert!(!meter.charge(1), "a refusal sticks");
        assert_eq!(meter.check(), Err(Error::OverBudget { budget: 20 }));
    }

    #[test]
    fn starts_over_its_budget_when_an_earlier_step_holds_more() {
        let meter = Meter::new(21, 20);
        assert!(meter.has_refused());
        assert_eq!(meter.check(), Err(Error::OverBudget { budget: 20 }));
        assert_eq!(meter.budget(), 20);
    }

    #[test]
    fn counts_no_more_than_u64_max() {
        let mut meter = Meter::new(u64::MAX - 1, u64::MAX);
        assert!(meter.charge(5));
        assert_eq!(meter.bytes(), u64::MAX);
        assert_eq!(charge_of::<Event>(usize::MAX), u64::MAX);
    }

    #[test]
    fn grows_a_full_list_by_its_rule_and_charges_each_element_added() {
        let mut meter = Meter::new(0, u64::MAX);
        let mut doubled: Vec<u32> = Vec::new();
        assert!(push(&mut doubled, 1, Growth::Double, &mut meter));
        assert_eq!(doubled.capacity(), 4);
        assert_eq!(meter.bytes(), 16);
        for value in 2..=5 {
            assert!(push(&mut doubled, value, Growth::Double, &mut meter));
        }
        assert_eq!(doubled.capacity(), 8);
        assert_eq!(meter.bytes(), 32);

        let mut meter = Meter::new(0, u64::MAX);
        let mut quartered: Vec<u32> = vec![0; 100];
        assert!(push(&mut quartered, 1, Growth::Quarter, &mut meter));
        assert_eq!(quartered.capacity(), 133);
        assert_eq!(meter.bytes(), 4 * 33);
        let mut empty: Vec<u32> = Vec::new();
        assert!(push(&mut empty, 1, Growth::Quarter, &mut meter));
        assert_eq!(empty.capacity(), 8);
    }

    #[test]
    fn grows_to_just_the_room_asked_for_when_that_is_more_than_its_rule() {
        let mut meter = Meter::new(0, u64::MAX);
        let mut list: Vec<u8> = Vec::new();
        assert!(make_room(&mut list, 100, Growth::Double, &mut meter));
        assert_eq!(list.capacity(), 100);
        assert!(make_room(&mut list, 100, Growth::Double, &mut meter));
        assert_eq!(list.capacity(), 100, "a list with room stays as it is");
        let mut exact: Vec<u8> = Vec::new();
        assert!(make_room(&mut exact, 3, Growth::Exact, &mut meter));
        assert_eq!(exact.capacity(), 3);
        assert_eq!(meter.bytes(), 103);
    }

    #[test]
    fn leaves_a_list_as_it_is_when_the_meter_refuses() {
        let mut meter = Meter::new(0, 15);
        let mut list: Vec<u32> = Vec::new();
        assert!(!push(&mut list, 1, Growth::Double, &mut meter));
        assert_eq!((list.len(), list.capacity(), meter.bytes()), (0, 0, 0));
        // Once refused, even a list with room takes nothing more.
        let mut roomy: Vec<u32> = Vec::with_capacity(4);
        assert!(!push(&mut roomy, 1, Growth::Double, &mut meter));
        assert!(roomy.is_empty());
    }

    #[test]
    fn leaves_a_list_as_it_is_when_the_system_refuses_and_refuses_every_charge_after_it() {
        let mut meter = Meter::new(0, u64::MAX);
        let mut list: Vec<u8> = vec![1];
        // No system has this many bytes.
        let most = isize::MAX.unsigned_abs() - 1;
        assert!(!make_room(&mut list, most, Growth::Exact, &mut meter));
        assert_eq!((list.as_slice(), list.capacity()), (&[1][..], 1));
        assert!(meter.has_refused());
        assert_eq!(meter.check(), Err(Error::OutOfMemory));
        assert!(!meter.charge(1), "a refusal sticks");
        assert!(!push(&mut list, 2, Growth::Double, &mut meter));
        assert_eq!(meter.check(), Err(Error::OutOfMemory));
    }

    #[test]
    fn finds_room_for_an_error_only_while_nothing_was_refused() {
        let mut meter = Meter::new(0, 0);
        assert!(meter.has_room_for_error(100));
        assert_eq!((meter.bytes(), meter.check()), (0, Ok(())));
        assert!(!meter.has_room_for_error(isize::MAX.unsigned_abs()));
        assert_eq!(meter.check(), Err(Error::OutOfMemory));
        assert!(!meter.has_room_for_error(100), "a refusal sticks");

        let mut over = Meter::new(1, 0);
        assert!(!over.has_room_for_error(0));
        assert_eq!(over.check(), Err(Error::OverBudget { budget: 0 }));
    }

    #[test]
    fn refunds_the_room_given_back_and_a_list_freed() {
        let mut meter = Meter::new(0, u64::MAX);
        let mut list: Vec<u32> = Vec::new();
        assert!(make_room(&mut list, 10, Growth::Exact, &mut meter));
        list.extend([1, 2, 3]);
        shrink(&mut list, &mut meter);
        assert_eq!(list.capacity(), 3);
        assert_eq!(meter.bytes(), 12);
        release(list, &mut meter);
        assert_eq!(meter.bytes(), 0);
    }

    #[test]
    fn charges_a_parse_error_with_its_text_and_its_attributes_name() {
        let span = crate::Span {
            source: crate::SourceId::new(0),
            start: 0,
            end: 1,
        };
        let plain = ParseError {
            kind: crate::ParseErrorKind::SyntaxError,
            span,
            line: 1,
            near: None,
            habit: None,
        };
        assert_eq!(error_charge(&plain), 72);
        let named = ParseError {
            kind: crate::ParseErrorKind::UnknownAttribute {
                name: b"abc".to_vec(),
            },
            near: Some(crate::Near::Text(b"de".to_vec())),
            ..plain.clone()
        };
        assert_eq!(error_charge(&named), 77);
        let at_end = ParseError {
            near: Some(crate::Near::Eof),
            habit: Some(Box::new(Habit {
                kind: crate::HabitKind::Def,
                span: plain.span,
                line: 1,
            })),
            ..plain.clone()
        };
        let events = [
            Event::Start(NodeKind::Chunk),
            Event::Error(Box::new(named)),
            Event::Error(Box::new(at_end)),
            Event::Finish,
        ];
        assert_eq!(events_charge(&events), 4 * 16 + 77 + 92);
    }

    // The budget's charges for public types, which `docs/specs/syntax.md` lists. On a 64-bit
    // target, each is the type's size.
    #[cfg(target_pointer_width = "64")]
    #[test]
    fn charges_each_public_type_its_size_on_a_64_bit_target() {
        fn exact<T: Charged>() -> bool {
            size_of::<T>() as u64 == T::CHARGE
        }
        assert!(exact::<u8>() && exact::<u32>() && exact::<usize>());
        assert!(exact::<Token>() && exact::<Trivia>() && exact::<LexError>());
        assert!(exact::<Event>() && exact::<NodeKind>() && exact::<ParseError>());
        assert!(exact::<Option<Box<ParseError>>>());
        assert!(exact::<Stat>() && exact::<Expr>() && exact::<Function>() && exact::<Name>());
        assert!(exact::<Target>() && exact::<AttName>() && exact::<Branch>());
        assert!(exact::<TableField>() && exact::<Comparison>() && exact::<FStringPart>());
        assert!(exact::<StatId>() && exact::<ExprId>());
    }
}
