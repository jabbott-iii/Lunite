//! What an operation of a script does when its work would pass the instruction limit, and how it
//! counts a buffer that it holds while script code runs. It is a module of its own because the
//! answer depends on where the operation runs, and so belongs to neither the heap, which counts the
//! work, nor the operators: the limit's error stops a script, but a task made to pause goes on in a
//! later call from the host (ADR-0037: a budget can pause a script), so an operator that runs near
//! the end of a call must not end the task (ADR-0107).

use super::Vm;
use crate::work::wide;
use crate::{Error, Heap};

impl Vm {
    /// Counts `units` work units for work about to be done, or refuses them with
    /// [`Error::InstructionLimit`] when they would pass the instruction limit, as [`Heap::spend`]
    /// does. Where a task may pause, it counts them all the same and the work goes on, and the task
    /// pauses at its next instruction, unless the instruction it runs now has already gone more than
    /// a whole budget past the limit. That suits work that grows only as fast as the data it is done
    /// on, which the memory limit bounds.
    ///
    /// # Errors
    ///
    /// Returns [`Error::InstructionLimit`], and counts nothing.
    pub(super) fn spend(&mut self, units: usize) -> Result<(), Error> {
        // Most operators work on little data and count none, so they skip the arithmetic.
        if units == 0 {
            return Ok(());
        }
        self.spend_units(wide(units))
    }

    /// Counts `units` work units as [`Vm::spend`] does, for a number that a script chooses, as
    /// [`Heap::spend_units`] describes.
    ///
    /// # Errors
    ///
    /// Returns [`Error::InstructionLimit`], and counts nothing.
    pub(super) fn spend_units(&mut self, units: u64) -> Result<(), Error> {
        self.heap.spend_units(units).or_else(|refused| {
            self.pausing()
                .filter(|_| self.heap.may_overrun())
                .map(|_| self.heap.work.add_units(units))
                .ok_or(refused)
        })
    }

    /// Runs `operation`, which stops at the instruction limit and may make more than it is given: an
    /// operator on lists, tuples, or sets, or the count of a field's padding. Where a task may
    /// pause, one that stopped runs again with a whole instruction budget of its own, and the task
    /// pauses at its next instruction, so that only an operation that needs more than a whole budget
    /// ends the task.
    ///
    /// # Errors
    ///
    /// Returns the errors of `operation`.
    pub(super) fn within_budget<T>(
        &mut self,
        operation: impl Fn(&mut Heap) -> Result<T, Error>,
    ) -> Result<T, Error> {
        operation(&mut self.heap).or_else(|error| match error {
            Error::InstructionLimit { .. } if self.pausing().is_some() => {
                self.heap.with_budget(operation)
            }
            error => Err(error),
        })
    }

    /// Runs `operation`, which calls script code, while the `len` elements of `each` bytes of a
    /// buffer that its caller holds are set aside, as [`Heap::holding`] sets them, so that what
    /// the script code allocates fits beside the buffer (ADR-0109).
    ///
    /// # Errors
    ///
    /// Returns the errors of [`Heap::set_aside`] and of `operation`.
    pub(super) fn holding<T>(
        &mut self,
        len: usize,
        each: u64,
        operation: impl FnOnce(&mut Self) -> Result<T, Error>,
    ) -> Result<T, Error> {
        let before = self.heap.meter.aside();
        let done = self
            .heap
            .hold_buffer(len, each)
            .and_then(|()| operation(self));
        self.heap.meter.give_back(before);
        done
    }
}
