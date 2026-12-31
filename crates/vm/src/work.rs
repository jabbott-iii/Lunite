//! The count of work units: the steps inside one operation that the instruction limit counts on top
//! of instructions (the sandbox spec's "Limits"). It is a module of its own because every part of
//! the heap and of the interpreter whose work grows with a script's data adds to it, each at the
//! rates here: one unit for each step of a search and for each call that no instruction makes, and
//! one for each 64 bytes that an operation copies, compares, or reads (ADR-0107: one work unit for
//! each 64 bytes in the VM).
//!
//! The count changes through a shared reference, so that what only reads the state, such as the
//! search for the name of a value in an error's message, counts its work too.

use std::cell::Cell;

/// The bytes that an operation copies, compares, or reads for each work unit it counts, so that a
/// unit takes about as long as an instruction does.
const UNIT_BYTES: usize = 64;

/// The bytes a value takes, by which a copy of values counts.
const VALUE_BYTES: usize = 16;

/// The bytes an instruction of a function's code takes, by which a search through a function's code,
/// or through the list of its locals, counts.
const INSTRUCTION_BYTES: usize = 4;

/// Returns the work units of an operation on `bytes` bytes, rounded down, so that one on a short
/// string counts none.
pub(crate) const fn byte_units(bytes: usize) -> usize {
    bytes / UNIT_BYTES
}

/// Returns the work units of a copy of `values` values, rounded down, so that a call with a few
/// arguments counts none.
pub(crate) const fn value_units(values: usize) -> usize {
    values / (UNIT_BYTES / VALUE_BYTES)
}

/// Returns the work units of reading `instructions` instructions of a function's code, or as many
/// of its locals or lines, rounded down.
pub(crate) const fn code_units(instructions: usize) -> usize {
    instructions / (UNIT_BYTES / INSTRUCTION_BYTES)
}

/// Returns `count`, of things in memory, as a `u64`, which holds it on every target.
pub(crate) fn wide(count: usize) -> u64 {
    u64::try_from(count).unwrap_or(u64::MAX)
}

/// A count of work units, which stops at `u64::MAX`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Work {
    units: Cell<u64>,
}

impl Work {
    /// Returns a count of no units.
    pub(crate) const fn new() -> Self {
        Self {
            units: Cell::new(0),
        }
    }

    /// Returns the units counted.
    pub(crate) const fn units(&self) -> u64 {
        self.units.get()
    }

    /// Counts one unit.
    pub(crate) fn step(&self) {
        self.units.set(self.units.get().saturating_add(1));
    }

    /// Counts `units` units, a number that data in memory gives.
    pub(crate) fn add(&self, units: usize) {
        self.add_units(wide(units));
    }

    /// Counts `units` units, a number that a script may have chosen, which a `usize` of 32 bits may
    /// not hold.
    pub(crate) fn add_units(&self, units: u64) {
        self.units.set(self.units.get().saturating_add(units));
    }

    /// Takes back `units` units that something else has paid for.
    pub(crate) fn take_back(&self, units: u64) {
        self.units.set(self.units.get().saturating_sub(units));
    }

    /// Counts the units of going through parts that count `charge` bytes in the meter, such as a
    /// table's slots and nodes, whose charges are the same on every target.
    pub(crate) fn add_charge(&self, charge: u64) {
        self.add_units(charge / UNIT_BYTES as u64);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_new_count_has_no_units() {
        assert_eq!(Work::new().units(), 0);
        assert_eq!(Work::default(), Work::new());
    }

    #[test]
    fn steps_and_additions_add_up() {
        let work = Work::new();
        work.step();
        work.add(4);
        work.step();
        assert_eq!(work.units(), 6);
        work.add_units(1 << 40);
        assert_eq!(work.units(), (1 << 40) + 6);
        work.take_back(1 << 40);
        assert_eq!(work.units(), 6);
        work.take_back(2);
        assert_eq!(work.units(), 4);
        work.take_back(5);
        assert_eq!(work.units(), 0);
    }

    #[test]
    fn a_unit_stands_for_64_bytes_4_values_or_16_instructions_rounded_down() {
        assert_eq!([0, 63, 64, 127, 128].map(byte_units), [0, 0, 1, 1, 2]);
        assert_eq!([0, 3, 4, 7, 8].map(value_units), [0, 0, 1, 1, 2]);
        assert_eq!([0, 15, 16, 31, 32].map(code_units), [0, 0, 1, 1, 2]);
        let work = Work::new();
        work.add_charge(63);
        assert_eq!(work.units(), 0);
        work.add_charge(130);
        assert_eq!(work.units(), 2);
    }

    #[test]
    fn the_count_stops_at_the_maximum() {
        let work = Work::new();
        work.add(usize::MAX);
        work.add(usize::MAX);
        work.step();
        assert_eq!(work.units(), u64::MAX);
        work.add_units(u64::MAX);
        assert_eq!(work.units(), u64::MAX);
        work.add_charge(u64::MAX);
        assert_eq!(work.units(), u64::MAX);
    }
}
