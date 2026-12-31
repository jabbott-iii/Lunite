//! Finalizers: running the `__gc` metamethods of the tables and userdata queued for finalization,
//! at the safe points of the memory spec, and when the state is dropped. It is a module of its own
//! because a finalizer runs as a call of its own, apart from the instruction it follows, and turns
//! its error into a warning instead of stopping the script, unless a limit or `os.exit` stopped it,
//! which stops the call it runs in and holds the finalizers that wait for the next collection
//! (ADR-0059, ADR-0068).

use super::metamethods::MAX_NESTED;
use super::{FRAME_CHARGE, Frame, Kind, Vm};
use crate::error::{RuntimeError, Variable, VariableKind, unless_refused};
use crate::meta::Event;
use crate::meter;
use crate::stack::MAX_SLOTS;
use crate::work::byte_units;
use crate::{Arenas, Error, Value};

impl Vm {
    /// Runs every pending finalizer, in the order its object was queued, including those that the
    /// finalizers themselves queue, unless a finalizer is running already: then they wait for it to
    /// return, as PUC-Rio Lua 5.5.1 runs no finalizer inside another. The registers' top is kept,
    /// so the instruction that follows sees what it would have seen. Those held for the next
    /// collection don't run, and no hook runs while they do, as PUC-Rio's `GCTM` stops hooks
    /// (ADR-0072).
    ///
    /// Each finalizer counts a work unit before it runs, as an instruction does, since a native one
    /// runs none (ADR-0107). Where a task may pause, the finalizers left once its budget has run
    /// out stay in the queue, and the task pauses before its next instruction.
    ///
    /// # Errors
    ///
    /// Returns the error that stopped a finalizer, a limit's, [`Error::MemoryLimit`] or
    /// [`Error::InstructionLimit`], or [`Error::Exit`], after holding every finalizer that waits
    /// for the next collection, as [`Vm::hold_after`] does.
    pub(super) fn run_finalizers(&mut self) -> Result<(), Error> {
        if self.heap.finalizing {
            return Ok(());
        }
        self.heap.finalizing = true;
        let (top, blocked) = (self.top, self.hook.blocked);
        self.hook.blocked = true;
        let mut ran = Ok(());
        while ran.is_ok() && self.heap.has_finalizers() {
            match self.heap.spend(1) {
                Err(_) if self.pausing().is_some() => break,
                Err(limit) => ran = Err(limit),
                Ok(()) => {
                    ran = self
                        .heap
                        .next_finalizer()
                        .and_then(|object| object.map_or(Ok(()), |object| self.finalize(object)));
                }
            }
        }
        self.top = top;
        self.hook.blocked = blocked;
        self.heap.finalizing = false;
        self.hold_after(ran)
    }

    /// Returns `ran`, which says how a run of the waiting finalizers ended, after an error held
    /// those that still wait for the next collection. A limit's error or [`Error::Exit`] stops the
    /// call too (ADR-0059). A refusal of the system doesn't: it comes before a finalizer starts,
    /// for the list of suspended frames or for finding what leaves the tables of weak values, and
    /// the program asked for neither. It goes on, as it does after a scheduled collection that the
    /// system refuses (see [`Heap::collect_if_due`]).
    ///
    /// [`Heap::collect_if_due`]: crate::Heap::collect_if_due
    fn hold_after(&mut self, ran: Result<(), Error>) -> Result<(), Error> {
        if ran.is_err() {
            self.heap.hold_finalizers();
        }
        unless_refused(ran, ())
    }

    /// Runs the finalizers that wait at the safe point after an instruction of `frame`, the running
    /// frame, which waits in the list of suspended frames meanwhile, so that it stays a level of
    /// their stacks, below the finalizer's (ADR-0072). Nothing runs while a finalizer runs already,
    /// as [`Vm::run_finalizers`] checks.
    ///
    /// # Errors
    ///
    /// Returns the errors of [`Vm::run_finalizers`], and [`Error::MemoryLimit`] when the list of
    /// suspended frames can't grow.
    #[inline(never)]
    pub(super) fn finalize_after(&mut self, frame: &Frame) -> Result<(), Error> {
        let frames = self.frames.len();
        let ran = self
            .heap
            .with_room(|heap| {
                meter::reserve(
                    &mut self.frames,
                    frames + 1,
                    MAX_SLOTS,
                    FRAME_CHARGE,
                    &mut heap.meter,
                )
            })
            .and_then(|()| {
                self.frames.push(*frame);
                let ran = self.run_finalizers();
                self.frames.truncate(frames);
                ran
            });
        self.hold_after(ran)
    }

    /// Calls the `__gc` metamethod of `object`, which the queue held a counted reference to, as
    /// PUC-Rio's `GCTM` does: looked up now, and not called when it is `nil`. An error stops the
    /// finalizer and becomes the warning `error in __gc (` and its message and `)`, apart from one
    /// that stops the script, a limit's or [`Error::Exit`], which is returned.
    fn finalize(&mut self, object: Value) -> Result<(), Error> {
        let (func, frames, nested) = (self.stack.len(), self.frames.len(), self.nested);
        let ran = self.heap.metamethod(object, Event::Gc).and_then(|gc| {
            if gc == Value::Nil {
                return self.heap.release(object);
            }
            if self.nested >= MAX_NESTED {
                return self.heap.release(object).and(Err(Error::CStackOverflow));
            }
            self.nested += 1;
            // The object goes first, taking the queue's reference, so that a failure to grow the
            // stack releases it; then the function goes in front of it.
            self.stack
                .push(object, &mut self.heap)
                .and_then(|()| self.heap.increment(gc))
                .and_then(|()| self.stack.push(gc, &mut self.heap))
                .and_then(|()| {
                    let argument = self.stack.take(func);
                    let function = self.stack.take(func + 1);
                    self.put(func, function).and(self.put(func + 1, argument))
                })
                .and_then(|()| self.run(func, 1, Kind::Finalizer))
                .and_then(|results| {
                    results
                        .into_iter()
                        .try_for_each(|result| self.heap.release(result))
                })
        });
        self.nested = nested;
        if let Err(error) = ran {
            // The error is the finalizer's to report, as a warning; unwinding its frames releases
            // what they held, and its own errors would come from the same broken state.
            let _ = self.unwind(func, frames);
            if error.is_stop() {
                return Err(error);
            }
            let error = match error {
                // A `__gc` that can't be called: PUC-Rio's `funcnamefromcall` names it as a
                // finalizer's metamethod.
                Error::NotCallable(_) => Error::Runtime(Box::new(RuntimeError::new(
                    error,
                    None,
                    Some(Variable::new(VariableKind::Metamethod, "__gc")),
                ))),
                other => other,
            };
            self.warn_finalizer(&error);
            // Releasing an error value can only fail on a stale handle, which leaves nothing to do.
            let _ = self.discard(error);
        }
        Ok(())
    }

    /// Writes the warning for `error`, a finalizer's: `error in __gc (`, the error's message, and
    /// `)`, as PUC-Rio's `luaE_warnerror` writes it, which writes a string error object and no
    /// other. It counts a work unit for each 64 bytes of the message, as a protected call that
    /// catches the error does. When there is no room for a long message, the warning gives the
    /// error of that instead.
    fn warn_finalizer(&mut self, error: &Error) {
        let message = match error {
            Error::Value(Value::String(handle)) => {
                let mut message = Vec::new();
                let len = self.heap.string_len(*handle).saturating_add(AROUND.len());
                self.heap.reserve_exact(&mut message, len, 1).map(|()| {
                    message.extend_from_slice(self.heap.string_bytes(*handle).unwrap_or_default());
                    message
                })
            }
            Error::Value(_) => Ok(b"error object is not a string".to_vec()),
            other => self.heap.text(other),
        };
        let warning = message
            .and_then(|mut message| {
                self.heap.work.add(byte_units(message.len()));
                self.heap
                    .reserve_exact(&mut message, AROUND.len(), 1)
                    .map(|()| warning(message))
            })
            .unwrap_or_else(|refused| warning(refused.to_string().into_bytes()));
        self.warn(&warning);
    }
}

/// What a warning for a finalizer's error writes before the error's message, and the `)` after it.
const AROUND: &[u8] = b"error in __gc ()";

/// Returns the warning that gives `message`, the message of a finalizer's error, in the message's
/// own buffer, so that no second copy of a long one is made.
fn warning(mut message: Vec<u8>) -> Vec<u8> {
    let (start, end) = AROUND.split_at(AROUND.len() - 1);
    message.extend_from_slice(start);
    message.rotate_right(start.len());
    message.extend_from_slice(end);
    message
}

impl Drop for Vm {
    /// Runs the finalizers that wait, those held for the next collection first, then those of every
    /// table and userdata still marked for finalization, in the reverse of the order they were
    /// marked, as `lua_close` does, before the heap frees what is left. They run as one call from
    /// the host, under the state's limits (ADR-0059). Their errors become warnings, which reach the
    /// sink the host set; one that stops the script, a limit's or [`Error::Exit`], becomes the
    /// warning `error in __gc (` and its message and `)`, and the finalizers left don't run.
    fn drop(&mut self) {
        self.heap.start_budget();
        self.heap.release_finalizers();
        let ran = self.run_finalizers().and_then(|()| {
            self.heap.queue_marked();
            // Those that a refusal of the system held can run now, since none takes a look at the
            // tables of weak values from here on.
            self.heap.release_finalizers();
            self.run_finalizers()
        });
        if let Err(error) = ran {
            self.warn(&warning(error.to_string().into_bytes()));
        }
    }
}
