//! Comparisons of lists and tuples: `==`, `<`, `<=`, and `in`, which compare elements as `==` and
//! the orderings do, calling `__eq`, `__lt`, or `__le` for a pair of tables (ADR-0050: elements
//! compared with their metamethods). It is a module of its own because such a comparison may need
//! many metamethod calls, and the interpreter makes none by recursion in Rust: the comparison keeps
//! its progress in the state's list of levels, waits while each metamethod runs in a frame of its
//! own, and goes on when the instruction runs again after it returns, as a return runs again after
//! a `__close`.
//!
//! A comparison is a stack of levels, one for each pair of collections being compared, the outer
//! first, which goes no deeper than 200 levels. Each level asks a question of each pair of elements
//! in turn, and takes the answer: from the values themselves, from a level of its own for a pair of
//! collections, or from a metamethod.
//!
//! A native function compares too, as `table.sort` does with `<` (ADR-0062). Its comparison runs
//! the same levels, and calls each metamethod by a plain call, which returns before the comparison
//! goes on, instead of waiting for it in a frame.
//!
//! Two collections that hold the same few values many times over have far more pairs of elements
//! than memory, so a comparison checks the instruction limit before each pair, and stops there
//! (ADR-0107). In a task made to pause, an instruction's comparison waits instead, as for a
//! metamethod, and goes on when the instruction runs again in the next call from the host.

use super::metamethods::{Finish, Then};
use super::operators::{branch, ordered};
use super::{Flow, Frame, Vm};
use crate::collection::MAX_DEPTH;
use crate::meta::Event;
use crate::meter;
use crate::stack::MAX_SLOTS;
use crate::{Arenas, Error, Handle, Value};

/// The bytes each entry of the list of levels counts.
pub(super) const LEVEL_CHARGE: u64 = 56;

/// The bytes each entry of the list of waiting comparisons counts.
pub(super) const WAITING_CHARGE: u64 = 32;

/// What a level of a comparison works out about its two values.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Goal {
    /// Whether two lists or two tuples are equal: their lengths and each pair of elements.
    Equal,
    /// Whether one list or tuple orders before the other, or, when set, before or equal to it: the
    /// order of the first pair of elements that aren't equal, or of their lengths.
    Order(bool),
    /// Whether a list or a tuple holds an element equal to a value.
    Contains,
}

/// One level of a comparison in progress.
#[derive(Clone, Copy, Debug)]
pub(super) struct Level {
    goal: Goal,
    /// The first list or tuple, or the one searched, a counted reference.
    a: Value,
    /// The second list or tuple, or the value searched for, a counted reference.
    b: Value,
    /// The position of the pair of elements the level asks about.
    index: usize,
    /// For an ordering: the pair at `index` isn't equal, so the level asks for its order.
    ordering: bool,
    /// The slot of register 0 of the frame whose instruction compares, so that an error that
    /// leaves the frame drops the level.
    base: usize,
}

impl Level {
    /// Returns the two values the level holds counted references to.
    pub(super) const fn values(&self) -> [Value; 2] {
        [self.a, self.b]
    }
}

/// A comparison that waits for a metamethod's result, or for the next call from the host.
#[derive(Clone, Copy, Debug)]
pub(super) struct Waiting {
    /// The slot of register 0 of the frame whose instruction compares.
    base: usize,
    /// The index of that instruction, which runs again to go on with the comparison.
    pc: usize,
    /// The position of the comparison's first level in the list of levels.
    start: usize,
    /// The truth of the metamethod's result, once it has returned. It stays `None` for a comparison
    /// that the instruction limit stopped between two pairs of elements.
    decided: Option<bool>,
}

/// A question a comparison asks of two values.
#[derive(Clone, Copy, Debug)]
pub(super) enum Question {
    /// `x == y`.
    Equal(Value, Value),
    /// `x < y`, or `x <= y` when set.
    Order(Value, Value, bool),
    /// Whether the list or tuple `x` holds an element equal to `y`.
    Contains(Value, Value),
}

/// What a comparison does next.
#[derive(Clone, Copy, Debug)]
enum Next {
    /// Asks the next question of the top level.
    Advance,
    /// Settles a question.
    Ask(Question),
    /// Gives an answer to the level above.
    Answer(bool),
}

/// What a step of a comparison leads to.
#[derive(Debug)]
enum Step {
    /// The comparison goes on.
    Go(Next),
    /// The comparison ends, or waits.
    Stop(Stop),
}

/// Why a run of a comparison stops.
#[derive(Debug)]
enum Stop {
    /// It has its answer.
    Known(bool),
    /// The metamethod `handler`, called with `x` and `y`, decides a pair of elements: the truth of
    /// its first result is the answer.
    Call { handler: Value, x: Value, y: Value },
    /// The instruction limit, whose error this is, refused the next pair of elements.
    Limit(Error),
}

/// Returns whether `a` and `b` are two lists or two tuples.
pub(super) const fn sequences(a: Value, b: Value) -> bool {
    matches!(
        (a, b),
        (Value::List(_), Value::List(_)) | (Value::Tuple(_), Value::Tuple(_))
    )
}

/// Returns the handle of a list or a tuple.
const fn sequence_handle(value: Value) -> Option<Handle> {
    match value {
        Value::List(handle) | Value::Tuple(handle) => Some(handle),
        _ => None,
    }
}

impl Vm {
    /// Returns the comparison that waited in `frame`'s running instruction, which runs again now:
    /// the position of its first level, and what it does next. One that waited for a metamethod
    /// takes the truth the metamethod gave, which is always there, since its instruction runs again
    /// only after that; one that the instruction limit stopped asks its next question.
    fn resume(&mut self, frame: &Frame) -> Option<(usize, Next)> {
        self.resuming(frame)
            .then(|| self.waiting.pop())
            .flatten()
            .map(|waiting| {
                (
                    waiting.start,
                    waiting.decided.map_or(Next::Advance, Next::Answer),
                )
            })
    }

    /// Gives the truth of the metamethod a comparison waited for to that comparison, the latest
    /// one waiting, and has `frame` run its instruction again, which goes on with the comparison.
    pub(super) fn decide_element(&mut self, frame: &mut Frame, truth: bool) -> Result<(), Error> {
        self.waiting
            .last_mut()
            .map(|waiting| {
                waiting.decided = Some(truth);
                frame.pc = waiting.pc;
            })
            .ok_or(Error::InvalidCode)
    }

    /// Runs the comparison that `question` starts, or goes on with the one that waited in `frame`'s
    /// running instruction, if any. Once it has its answer, the instruction skips the next one
    /// unless the answer is `jump_if`. Until then the comparison waits, for a metamethod or for a
    /// paused task's next call from the host, and the instruction runs again. Returns how to go on.
    ///
    /// # Errors
    ///
    /// Returns [`Error::Compare`] for a pair of elements with no order, [`Error::CStackOverflow`]
    /// for collections nested more than 200 deep, [`Error::InstructionLimit`] when the comparison
    /// takes more than the limit allows, and the errors of the metamethods' calls.
    pub(super) fn comparison(
        &mut self,
        frame: &mut Frame,
        question: Question,
        jump_if: bool,
    ) -> Result<Flow, Error> {
        let (start, next) = self
            .resume(frame)
            .unwrap_or((self.levels.len(), Next::Ask(question)));
        self.drive(frame.base, start, next)
            .and_then(|stop| match stop {
                Stop::Known(answer) => Ok(branch(frame, answer, jump_if)),
                Stop::Call { handler, x, y } => self.push_waiting(frame, start).and_then(|()| {
                    let at = self.stack.len();
                    let finish = Finish::Truth(Then::Element);
                    self.call_meta(frame, handler, &[x, y], at, finish)
                }),
                // Where a task may pause, the comparison waits instead: `frame` goes back to the
                // instruction, before which the task pauses, and which goes on with the comparison
                // in the next call from the host.
                Stop::Limit(_) if self.pausing().is_some() => {
                    self.push_waiting(frame, start).map(|()| {
                        frame.pc = frame.pc.wrapping_sub(1);
                        Flow::Run
                    })
                }
                Stop::Limit(limit) => Err(limit),
            })
            .or_else(|error| self.drop_comparison(start).and(Err(error)))
    }

    /// Returns the answer to `question`, `x == y`, `x < y`, or `x <= y`, for a native function
    /// that the running frame `caller` called, as the instructions find it, with each metamethod
    /// called by a plain call and the truth of its first result taken, as [`Vm::truth_plain`]
    /// finds it.
    ///
    /// # Errors
    ///
    /// Returns the errors of [`Vm::comparison`], and [`Error::Compare`] for an ordering of two
    /// values that have none and no metamethod for it.
    pub(super) fn compare_plain(
        &mut self,
        caller: &Frame,
        question: Question,
    ) -> Result<bool, Error> {
        // Two numbers or two strings, which a sort compares most, need neither levels nor calls.
        match question {
            Question::Order(x, y, or_equal) if ordered(x, y) => return self.order(x, y, or_equal),
            Question::Equal(x, y) if ordered(x, y) => return self.raw_equal(x, y),
            Question::Order(..) | Question::Equal(..) | Question::Contains(..) => {}
        }
        let start = self.levels.len();
        let mut next = Next::Ask(question);
        loop {
            // A comparison from a native function never waits: each metamethod is called here, once
            // `drive` has returned, so that its frame isn't on the native stack meanwhile.
            let (handler, operands) = match self.drive(caller.base, start, next) {
                Ok(Stop::Known(answer)) => return Ok(answer),
                Ok(Stop::Call { handler, x, y }) => (handler, [x, y]),
                Ok(Stop::Limit(error)) | Err(error) => {
                    return self.drop_comparison(start).and(Err(error));
                }
            };
            let results = self.plain_call(caller, handler, &operands);
            next = Next::Answer(self.truth_of_results(caller, start, results)?);
        }
    }

    /// Returns the truth of the first of `results`, which the metamethod of a comparison from a
    /// native function gave, or drops the comparison's levels when it failed.
    #[inline(never)]
    fn truth_of_results(
        &mut self,
        caller: &Frame,
        start: usize,
        results: Result<Vec<Value>, Error>,
    ) -> Result<bool, Error> {
        let truth = self.keep_first(results).and_then(|result| {
            let truth = self.truth_plain(caller, result);
            self.heap.release(result).and(truth)
        });
        truth.or_else(|error| self.drop_comparison(start).and(Err(error)))
    }

    /// Drops the levels and the waiting entry of a comparison that failed, whose first level, if it
    /// has any, is at position `start`.
    fn drop_comparison(&mut self, start: usize) -> Result<(), Error> {
        let waiting = self
            .waiting
            .partition_point(|waiting| waiting.start < start);
        self.waiting.truncate(waiting);
        self.drop_levels(start)
    }

    /// Returns whether a comparison waits in `frame`'s running instruction, which runs again to go
    /// on with it.
    pub(super) fn resuming(&self, frame: &Frame) -> bool {
        self.waits_at(frame, frame.pc.wrapping_sub(1))
    }

    /// Returns whether a comparison waits in `frame`'s next instruction, which will go on with it
    /// whatever its registers hold by then.
    pub(super) fn resumes_next(&self, frame: &Frame) -> bool {
        self.waits_at(frame, frame.pc)
    }

    /// Returns whether a comparison waits in `frame`'s instruction at position `pc`.
    fn waits_at(&self, frame: &Frame, pc: usize) -> bool {
        self.waiting
            .last()
            .is_some_and(|waiting| waiting.base == frame.base && waiting.pc == pc)
    }

    /// Drops the levels from position `start` on, releasing the values they held.
    fn drop_levels(&mut self, start: usize) -> Result<(), Error> {
        let mut released = Ok(());
        while self.levels.len() > start {
            released = released.and(self.pop_level());
        }
        released
    }

    /// Drops the levels and the waiting comparisons of the frames whose registers start above slot
    /// `func`, which an error abandons, releasing the values the levels held.
    pub(super) fn abandon_comparisons(&mut self, func: usize) -> Result<(), Error> {
        let waiting = self.waiting.partition_point(|waiting| waiting.base <= func);
        self.waiting.truncate(waiting);
        let levels = self.levels.partition_point(|level| level.base <= func);
        self.drop_levels(levels)
    }

    /// Runs a comparison whose first level, if it has any, is at position `start`, from `next`,
    /// until it has an answer for its first question, or something else has to come first. `base`
    /// is the slot of register 0 of the frame whose instruction, or native function, compares.
    #[inline(never)]
    fn drive(&mut self, base: usize, start: usize, mut next: Next) -> Result<Stop, Error> {
        loop {
            let step = match next {
                Next::Advance => self.next_question(),
                Next::Ask(question) => self.settle(base, start, question),
                Next::Answer(answer) if self.levels.len() <= start => {
                    Ok(Step::Stop(Stop::Known(answer)))
                }
                Next::Answer(answer) => self
                    .take_answer(answer)
                    .map(|finished| Step::Go(finished.map_or(Next::Advance, Next::Answer))),
            };
            next = match step? {
                Step::Go(following) => following,
                Step::Stop(stop) => return Ok(stop),
            };
        }
    }

    /// Settles `question` from the values alone where it can, by a level of its own for two lists
    /// or two tuples, or by a metamethod, which the caller calls.
    fn settle(&mut self, base: usize, start: usize, question: Question) -> Result<Step, Error> {
        let known = |answer| Step::Go(Next::Answer(answer));
        // The values settle most questions of equality, long strings byte by byte.
        if let Question::Equal(x, y) = question
            && self.raw_equal(x, y)?
        {
            return Ok(known(true));
        }
        match question {
            Question::Equal(x, y) => match (x, y) {
                (Value::List(p), Value::List(q)) | (Value::Tuple(p), Value::Tuple(q)) => {
                    if self.heap.len_of(p) == self.heap.len_of(q) {
                        self.push_level(base, start, Goal::Equal, x, y)
                    } else {
                        Ok(known(false))
                    }
                }
                (Value::Set(p), Value::Set(q)) => {
                    self.within_budget(|heap| heap.sets_equal(p, q)).map(known)
                }
                (Value::Table(_), Value::Table(_)) | (Value::Userdata(_), Value::Userdata(_)) => {
                    self.binary_handler(x, y, Event::Eq).map(|handler| {
                        if handler == Value::Nil {
                            known(false)
                        } else {
                            Step::Stop(Stop::Call { handler, x, y })
                        }
                    })
                }
                _ => Ok(known(false)),
            },
            Question::Order(x, y, or_equal) => match (x, y) {
                _ if sequences(x, y) => self.push_level(base, start, Goal::Order(or_equal), x, y),
                (Value::Set(p), Value::Set(q)) => self
                    .within_budget(|heap| heap.subset(p, q, !or_equal))
                    .map(known),
                (Value::Integer(_) | Value::Float(_), Value::Integer(_) | Value::Float(_))
                | (Value::String(_), Value::String(_)) => self.order(x, y, or_equal).map(known),
                _ => {
                    let event = if or_equal { Event::Le } else { Event::Lt };
                    self.binary_handler(x, y, event).and_then(|handler| {
                        if handler == Value::Nil {
                            Err(Error::Compare {
                                left: x.type_name(),
                                right: y.type_name(),
                            })
                        } else {
                            Ok(Step::Stop(Stop::Call { handler, x, y }))
                        }
                    })
                }
            },
            Question::Contains(x, y) => self.push_level(base, start, Goal::Contains, x, y),
        }
    }

    /// Puts a level of `goal` for `a` and `b` on top of the comparison that starts at `start`,
    /// with a counted reference to each, for the frame whose register 0 is slot `base`.
    ///
    /// # Errors
    ///
    /// Returns [`Error::CStackOverflow`] when the comparison already has 200 levels.
    fn push_level(
        &mut self,
        base: usize,
        start: usize,
        goal: Goal,
        a: Value,
        b: Value,
    ) -> Result<Step, Error> {
        if self.levels.len() - start >= MAX_DEPTH {
            return Err(Error::CStackOverflow);
        }
        let len = self.levels.len() + 1;
        self.heap
            .with_room(|heap| {
                meter::reserve(
                    &mut self.levels,
                    len,
                    MAX_SLOTS,
                    LEVEL_CHARGE,
                    &mut heap.meter,
                )
            })
            // Both values are elements of live collections or values in registers, so both are live.
            .and_then(|()| self.heap.increment(a))
            .and_then(|()| self.heap.increment(b))
            .map(|()| {
                self.levels.push(Level {
                    goal,
                    a,
                    b,
                    index: 0,
                    ordering: false,
                    base,
                });
                Step::Go(Next::Advance)
            })
    }

    /// Adds the comparison that starts at `start`, in `frame`'s running instruction, to the list of
    /// those that wait.
    fn push_waiting(&mut self, frame: &Frame, start: usize) -> Result<(), Error> {
        let len = self.waiting.len() + 1;
        self.heap
            .with_room(|heap| {
                meter::reserve(
                    &mut self.waiting,
                    len,
                    MAX_SLOTS,
                    WAITING_CHARGE,
                    &mut heap.meter,
                )
            })
            .map(|()| {
                self.waiting.push(Waiting {
                    base: frame.base,
                    pc: frame.pc.wrapping_sub(1),
                    start,
                    decided: None,
                });
            })
    }

    /// Gives `answer` to the question the top level asked. Returns the level's own answer when that
    /// settles it, after dropping the level, or `None` when it goes on.
    fn take_answer(&mut self, answer: bool) -> Result<Option<bool>, Error> {
        let finished = self.levels.last_mut().and_then(|level| match level.goal {
            Goal::Equal if !answer => Some(false),
            Goal::Contains if answer => Some(true),
            Goal::Order(_) if level.ordering => Some(answer),
            Goal::Order(_) if !answer => {
                level.ordering = true;
                None
            }
            Goal::Equal | Goal::Contains | Goal::Order(_) => {
                level.index += 1;
                None
            }
        });
        match finished {
            Some(answer) => self.pop_level().map(|()| Some(answer)),
            None => Ok(None),
        }
    }

    /// Drops the top level, releasing its values.
    fn pop_level(&mut self) -> Result<(), Error> {
        self.levels.pop().map_or(Ok(()), |level| {
            self.heap.release(level.a).and(self.heap.release(level.b))
        })
    }

    /// Asks the next question of the top level, which counts one work unit, or gives its answer
    /// when it has asked about every pair, after dropping it. Each element is read as it is now, so
    /// a list a metamethod changed is compared as it is. Once the comparison has taken the call
    /// past its instruction limit, it stops here, with the question still to ask.
    fn next_question(&mut self) -> Result<Step, Error> {
        // Only a comparison with a level asks for its next question.
        let level = self.levels.last().copied().unwrap_or(Level {
            goal: Goal::Equal,
            a: Value::Nil,
            b: Value::Nil,
            index: 0,
            ordering: false,
            base: 0,
        });
        let element = |vm: &Self, value: Value, index: usize| {
            sequence_handle(value)
                .and_then(|handle| vm.heap.elements(handle).ok())
                .and_then(|values| values.get(index).copied())
        };
        let len = |vm: &Self, value: Value| {
            sequence_handle(value)
                .and_then(|handle| vm.heap.elements(handle).ok())
                .map_or(0, <[Value]>::len)
        };
        let (index, a, b) = (level.index, level.a, level.b);
        let pair = element(self, a, index).zip(element(self, b, index));
        let next = match (level.goal, pair) {
            (Goal::Contains, _) => match element(self, a, index) {
                Some(x) => Next::Ask(Question::Equal(x, b)),
                None => Next::Answer(false),
            },
            (Goal::Equal, Some((x, y))) => Next::Ask(Question::Equal(x, y)),
            (Goal::Equal, None) => Next::Answer(len(self, a) == len(self, b)),
            (Goal::Order(or_equal), Some((x, y))) if level.ordering => {
                Next::Ask(Question::Order(x, y, or_equal))
            }
            (Goal::Order(_), Some((x, y))) => Next::Ask(Question::Equal(x, y)),
            (Goal::Order(or_equal), None) => {
                let (left, right) = (len(self, a), len(self, b));
                Next::Answer(left < right || or_equal && left == right)
            }
        };
        if matches!(next, Next::Answer(_)) {
            return self.pop_level().map(|()| Step::Go(next));
        }
        Ok(match self.heap.check_limit() {
            Ok(()) => {
                self.heap.work.step();
                Step::Go(next)
            }
            Err(limit) => Step::Stop(Stop::Limit(limit)),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_level_and_a_waiting_entry_take_no_more_than_their_charges() {
        assert!(size_of::<Level>() as u64 <= LEVEL_CHARGE);
        assert!(size_of::<Waiting>() as u64 <= WAITING_CHARGE);
    }
}
