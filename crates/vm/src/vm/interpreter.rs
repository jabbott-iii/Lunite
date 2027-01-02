//! The interpreter's loop: it runs each instruction of the running frame, most of them in the quick
//! loop of the module `quick`, and the rest here, in the general code, which runs any instruction.
//! It is a module of its own because it holds a function for each kind of instruction, which the
//! rest of the state's code doesn't need to see.
//!
//! Every handler reads its registers through the stack's checked accessors, so code that breaks
//! the bytecode's rules reads `nil` or raises [`Error::InvalidCode`] instead of panicking.

use std::mem;

use lunite_bytecode::{Instruction, UpvalueDesc};

use super::metamethods::{Callee, Then, is_number};
use super::names::Name;
use super::native::Request;
use super::quick::Exit;
use super::text::TextOp;
use super::thread::Purpose;
use super::{Flow, Frame, Kind, NativeLevel, Results, Thread, Vm, for_loop, operators};
use crate::collection;
use crate::function::{Cell, cells_charge};
use crate::meta::Event;
use crate::number::{self, Arithmetic, Bitwise};
use crate::work::value_units;
use crate::{Arenas, Error, Handle, Value};

/// The largest count a named vararg table's field `n` may hold: PUC-Rio Lua 5.5.1's `INT_MAX / 2`.
const MAX_VARARGS: i64 = 1_073_741_823;

/// Returns [`Flow::Run`]: after the instruction, the running frame goes on.
pub(super) const fn running((): ()) -> Flow {
    Flow::Run
}

/// Returns the stack slot of `register` in `frame`.
pub(super) fn slot(frame: &Frame, register: u8) -> usize {
    frame.base + usize::from(register)
}

/// Returns `count` as an integer value.
pub(super) fn integer(count: usize) -> Value {
    Value::Integer(i64::try_from(count).unwrap_or(i64::MAX))
}

/// Returns the number of `__call` metamethods that took a call of `asked` arguments to `count`,
/// each of which added one: at most 15.
fn added(asked: usize, count: usize) -> u8 {
    u8::try_from(count.saturating_sub(asked)).unwrap_or(u8::MAX)
}

/// Returns the index of the instruction `offset` instructions from `pc`, or one past every
/// instruction when that would be before the first.
fn jump(pc: usize, offset: i32) -> usize {
    isize::try_from(offset)
        .ok()
        .and_then(|offset| pc.checked_add_signed(offset))
        .unwrap_or(usize::MAX)
}

/// The right operand of a binary operator: a register, a constant, or a small integer in the
/// instruction itself.
#[derive(Clone, Copy, Debug)]
enum Operand {
    Register(u8),
    Constant(u8),
    Integer(i8),
}

/// A binary operator: arithmetic or bitwise.
#[derive(Clone, Copy, Debug)]
enum Binary {
    Arithmetic(Arithmetic),
    Bitwise(Bitwise),
}

impl From<Arithmetic> for Binary {
    fn from(op: Arithmetic) -> Self {
        Self::Arithmetic(op)
    }
}

impl From<Bitwise> for Binary {
    fn from(op: Bitwise) -> Self {
        Self::Bitwise(op)
    }
}

/// Returns the operand of an `EXTRA` word, or `None` for any other instruction.
pub(super) fn extra_operand(instruction: Instruction) -> Option<usize> {
    match instruction {
        Instruction::Extra { value } => Some(usize::try_from(value.get()).unwrap_or(usize::MAX)),
        _ => None,
    }
}

/// Returns the index of the instruction `count` instructions before `pc`, or one past every
/// instruction when that would be before the first.
fn back(pc: usize, count: u16) -> usize {
    pc.checked_sub(usize::from(count)).unwrap_or(usize::MAX)
}

impl Vm {
    /// Runs the instructions of `frame`, and of the functions it calls and returns to, until one
    /// asks for more than the running frame, such as the text of an f-string's field, or until a
    /// loop collection or a finalizer has to come before the next, and returns how to go on, which
    /// [`Vm::run_loop`] does. When the instruction budget runs out before an instruction of a task
    /// that may pause, the task is to pause there.
    ///
    /// The quick loop runs the instructions that it can, and the general code, one at a time, those
    /// where it stops, and every one while the quick loop's conditions don't hold (ADR-0111: a quick
    /// loop beside the general code). The functions that do both, [`Vm::run_quickly`] and
    /// [`Vm::step`], take the most of the native stack, and have returned whenever a native function
    /// runs, which may start another loop of the interpreter. This function waits there then, so it
    /// keeps little on the stack itself, and isn't inlined into the loop that calls it (ADR-0110:
    /// 200 nested calls in 1 MB of stack).
    ///
    /// # Errors
    ///
    /// Returns the error that an instruction raised, or the instruction limit's.
    #[inline(never)]
    pub(super) fn execute(&mut self, frame: &mut Frame) -> Result<Flow, Error> {
        let mut dropped = Ok(());
        loop {
            // The quick loop looks at none of these before an instruction.
            let careful =
                self.hook.mask != 0 || self.resumes_next(frame) || self.heap.safe_point_due();
            let exit = if careful {
                Exit::Careful
            } else {
                self.run_quickly(frame, &mut dropped)
            };
            let ran = match exit {
                Exit::Call(word) => self.run_call(frame, word),
                Exit::Return(word) => self.run_return(frame, word),
                Exit::TailCall(word) => self.run_tail_call(frame, word),
                Exit::Slow(word) => self.run_word(frame, word),
                Exit::Careful => self.run_next(frame),
                Exit::Done => mem::replace(&mut dropped, Ok(())).map(running),
            };
            if !matches!(ran, Ok(Flow::Run)) || self.heap.safe_point_due() {
                return ran;
            }
        }
    }

    /// Runs the running frame's next instruction with every check before it, and returns how to go
    /// on.
    #[inline(never)]
    fn run_next(&mut self, frame: &mut Frame) -> Result<Flow, Error> {
        if let Err(limit) = self.heap.count_instruction() {
            // The budget ran out between two instructions, where a task resumed with
            // `OnLimit::Pause` may pause instead of stopping.
            return self
                .pausing()
                .map_or(Err(limit), |task| Ok(Flow::Pause(task)));
        }
        self.trace(frame)?;
        let word = self.fetch(frame)?;
        self.run_word(frame, word)
    }

    /// Runs the instruction in `word`, which the instruction budget has counted, and which the
    /// running frame is past, and returns how to go on.
    fn run_word(&mut self, frame: &mut Frame, word: u32) -> Result<Flow, Error> {
        match Instruction::decode(word) {
            Ok(instruction) => self.step(frame, instruction),
            Err(error) => Err(error.into()),
        }
    }

    /// Runs `instruction`, as [`Vm::run_word`] does.
    #[inline(never)]
    fn step(&mut self, frame: &mut Frame, instruction: Instruction) -> Result<Flow, Error> {
        match instruction {
            Instruction::Move { dst, src } => self
                .copy_to(slot(frame, dst), self.register(frame, src))
                .map(running),
            Instruction::LoadI { dst, value } => self
                .put(slot(frame, dst), Value::Integer(i64::from(value)))
                .map(running),
            Instruction::LoadF { dst, value } => self
                .put(slot(frame, dst), Value::Float(f64::from(value)))
                .map(running),
            Instruction::LoadK { dst, constant } => self
                .copy_to(
                    slot(frame, dst),
                    self.constant(frame, usize::from(constant)),
                )
                .map(running),
            Instruction::LoadKx { dst } => self
                .extra(frame)
                .and_then(|index| self.copy_to(slot(frame, dst), self.constant(frame, index)))
                .map(running),
            Instruction::LoadFalse { dst } => self
                .put(slot(frame, dst), Value::Boolean(false))
                .map(running),
            Instruction::LFalseSkip { dst } => {
                frame.pc = frame.pc.saturating_add(1);
                self.put(slot(frame, dst), Value::Boolean(false))
                    .map(running)
            }
            Instruction::LoadTrue { dst } => self
                .put(slot(frame, dst), Value::Boolean(true))
                .map(running),
            Instruction::LoadNil { first, count } => {
                self.fill(frame, first, count, Value::Nil).map(running)
            }
            Instruction::Unassign { first, count } => self
                .fill(frame, first, count, Value::Unassigned)
                .map(running),
            Instruction::CheckAssigned { src, name } => {
                if self.register(frame, src) == Value::Unassigned {
                    self.name(frame, name)
                        .and_then(|name| Err(Error::ReadBeforeAssignment(name)))
                } else {
                    Ok(Flow::Run)
                }
            }
            Instruction::CheckGlobal { src, name } => {
                if self.register(frame, src) == Value::Nil {
                    Ok(Flow::Run)
                } else {
                    self.name(frame, name)
                        .and_then(|name| Err(Error::GlobalAlreadyDefined(name)))
                }
            }
            Instruction::GetUpval { dst, upvalue } => self
                .copy_to(slot(frame, dst), self.upvalue(frame, upvalue))
                .map(running),
            Instruction::SetUpval { src, upvalue } => self
                .set_upvalue(frame, upvalue, self.register(frame, src))
                .map(running),
            Instruction::LoadSelf { dst } => self
                .copy_to(slot(frame, dst), Value::Function(frame.closure))
                .map(running),
            Instruction::GetTabUp { dst, upvalue, key } => {
                let (object, key) = (
                    self.upvalue(frame, upvalue),
                    self.constant(frame, usize::from(key)),
                );
                self.get_into(frame, dst, object, key)
            }
            Instruction::GetTable { dst, table, key } => {
                let (object, key) = (self.register(frame, table), self.register(frame, key));
                self.get_into(frame, dst, object, key)
            }
            Instruction::GetI { dst, table, index } => {
                let object = self.register(frame, table);
                self.get_into(frame, dst, object, Value::Integer(i64::from(index)))
            }
            Instruction::GetField { dst, table, key } => {
                let (object, key) = (
                    self.register(frame, table),
                    self.constant(frame, usize::from(key)),
                );
                self.get_into(frame, dst, object, key)
            }
            Instruction::SetTabUp { upvalue, key, src } => {
                let (object, key, value) = (
                    self.upvalue(frame, upvalue),
                    self.constant(frame, usize::from(key)),
                    self.register(frame, src),
                );
                self.set_into(frame, object, key, value)
            }
            Instruction::SetTable { table, key, src } => {
                let (object, key, value) = (
                    self.register(frame, table),
                    self.register(frame, key),
                    self.register(frame, src),
                );
                self.set_into(frame, object, key, value)
            }
            Instruction::SetI { table, index, src } => {
                let (object, value) = (self.register(frame, table), self.register(frame, src));
                self.set_into(frame, object, Value::Integer(i64::from(index)), value)
            }
            Instruction::SetField { table, key, src } => {
                let (object, key, value) = (
                    self.register(frame, table),
                    self.constant(frame, usize::from(key)),
                    self.register(frame, src),
                );
                self.set_into(frame, object, key, value)
            }
            Instruction::Method { dst, object, key } => self.method(frame, dst, object, key),
            Instruction::NewTable { dst, array, hash } => self
                .heap
                .create_table(usize::from(array), usize::from(hash))
                .and_then(|table| self.put(slot(frame, dst), table))
                .map(running),
            Instruction::SetList { table, count } => {
                self.set_list(frame, table, count).map(running)
            }
            Instruction::Jmp { offset } => {
                frame.pc = jump(frame.pc, offset.get());
                Ok(Flow::Run)
            }
            Instruction::Call {
                func,
                args,
                results,
            } => {
                let at = slot(frame, func);
                let count = self.count(at + 1, args);
                self.invoke(frame, at, count, Kind::Lua(results.checked_sub(1)))
            }
            Instruction::TailCall { func, args } => {
                let at = slot(frame, func);
                let count = self.count(at + 1, args);
                self.tail_call(frame, at, count)
            }
            Instruction::Return { first, values } => {
                let start = slot(frame, first);
                let count = self.count(start, values);
                self.finish_return(frame, start, count)
            }
            Instruction::Return0 => {
                let base = frame.base;
                self.finish_return(frame, base, 0)
            }
            Instruction::Return1 { src } => {
                let at = slot(frame, src);
                self.finish_return(frame, at, 1)
            }
            Instruction::Vararg { dst, results } => self.vararg(frame, dst, results).map(running),
            Instruction::VarargTab {
                dst,
                table,
                results,
            } => self.vararg_table(frame, dst, table, results).map(running),
            Instruction::VarargPack { dst } => self.vararg_pack(frame, dst).map(running),
            Instruction::ForPrep { base, skip } => self.for_prep(frame, base, skip).map(running),
            Instruction::ForLoop { base, back } => self.for_loop(frame, base, back).map(running),
            Instruction::TForPrep { base, skip } => self.tfor_prep(frame, base, skip).map(running),
            Instruction::TForCall { base, results } => self.tfor_call(frame, base, results),
            Instruction::TForLoop { base, back: count } => {
                let at = slot(frame, base);
                // A loop over a list or a tuple goes on while its position is set, since its
                // values may be `nil` (ADR-0050); any other loop while its control value is set.
                let going = match self.stack.get(at) {
                    Value::List(_) | Value::Tuple(_) => self.stack.get(at + 1),
                    _ => self.stack.get(at + 3),
                };
                if going != Value::Nil {
                    frame.pc = back(frame.pc, count);
                }
                Ok(Flow::Run)
            }
            Instruction::Closure { dst, child } => self.closure(frame, dst, child).map(running),
            Instruction::Close { first } => {
                let level = slot(frame, first);
                self.close(level)
                    .and_then(|()| self.close_variable(frame, level, level))
                    .map(|closed| closed.unwrap_or(Flow::Run))
            }
            Instruction::Tbc { src } => self.mark_closable(frame, usize::from(src)).map(running),
            Instruction::Extra { .. } => Err(Error::InvalidCode),
            Instruction::Add { dst, lhs, rhs } => {
                self.binary_op(frame, dst, Arithmetic::Add, lhs, Operand::Register(rhs))
            }
            Instruction::Sub { dst, lhs, rhs } => self.binary_op(
                frame,
                dst,
                Arithmetic::Subtract,
                lhs,
                Operand::Register(rhs),
            ),
            Instruction::Mul { dst, lhs, rhs } => self.binary_op(
                frame,
                dst,
                Arithmetic::Multiply,
                lhs,
                Operand::Register(rhs),
            ),
            Instruction::Mod { dst, lhs, rhs } => {
                self.binary_op(frame, dst, Arithmetic::Modulo, lhs, Operand::Register(rhs))
            }
            Instruction::Pow { dst, lhs, rhs } => {
                self.binary_op(frame, dst, Arithmetic::Power, lhs, Operand::Register(rhs))
            }
            Instruction::Div { dst, lhs, rhs } => {
                self.binary_op(frame, dst, Arithmetic::Divide, lhs, Operand::Register(rhs))
            }
            Instruction::IDiv { dst, lhs, rhs } => self.binary_op(
                frame,
                dst,
                Arithmetic::FloorDivide,
                lhs,
                Operand::Register(rhs),
            ),
            Instruction::BAnd { dst, lhs, rhs } => {
                self.binary_op(frame, dst, Bitwise::And, lhs, Operand::Register(rhs))
            }
            Instruction::BOr { dst, lhs, rhs } => {
                self.binary_op(frame, dst, Bitwise::Or, lhs, Operand::Register(rhs))
            }
            Instruction::BXor { dst, lhs, rhs } => {
                self.binary_op(frame, dst, Bitwise::Xor, lhs, Operand::Register(rhs))
            }
            Instruction::Shl { dst, lhs, rhs } => {
                self.binary_op(frame, dst, Bitwise::ShiftLeft, lhs, Operand::Register(rhs))
            }
            Instruction::Shr { dst, lhs, rhs } => {
                self.binary_op(frame, dst, Bitwise::ShiftRight, lhs, Operand::Register(rhs))
            }
            Instruction::AddK { dst, lhs, constant } => self.binary_op(
                frame,
                dst,
                Arithmetic::Add,
                lhs,
                Operand::Constant(constant),
            ),
            Instruction::SubK { dst, lhs, constant } => self.binary_op(
                frame,
                dst,
                Arithmetic::Subtract,
                lhs,
                Operand::Constant(constant),
            ),
            Instruction::MulK { dst, lhs, constant } => self.binary_op(
                frame,
                dst,
                Arithmetic::Multiply,
                lhs,
                Operand::Constant(constant),
            ),
            Instruction::ModK { dst, lhs, constant } => self.binary_op(
                frame,
                dst,
                Arithmetic::Modulo,
                lhs,
                Operand::Constant(constant),
            ),
            Instruction::PowK { dst, lhs, constant } => self.binary_op(
                frame,
                dst,
                Arithmetic::Power,
                lhs,
                Operand::Constant(constant),
            ),
            Instruction::DivK { dst, lhs, constant } => self.binary_op(
                frame,
                dst,
                Arithmetic::Divide,
                lhs,
                Operand::Constant(constant),
            ),
            Instruction::IDivK { dst, lhs, constant } => self.binary_op(
                frame,
                dst,
                Arithmetic::FloorDivide,
                lhs,
                Operand::Constant(constant),
            ),
            Instruction::BAndK { dst, lhs, constant } => {
                self.binary_op(frame, dst, Bitwise::And, lhs, Operand::Constant(constant))
            }
            Instruction::BOrK { dst, lhs, constant } => {
                self.binary_op(frame, dst, Bitwise::Or, lhs, Operand::Constant(constant))
            }
            Instruction::BXorK { dst, lhs, constant } => {
                self.binary_op(frame, dst, Bitwise::Xor, lhs, Operand::Constant(constant))
            }
            Instruction::ShlK { dst, lhs, constant } => self.binary_op(
                frame,
                dst,
                Bitwise::ShiftLeft,
                lhs,
                Operand::Constant(constant),
            ),
            Instruction::ShrK { dst, lhs, constant } => self.binary_op(
                frame,
                dst,
                Bitwise::ShiftRight,
                lhs,
                Operand::Constant(constant),
            ),
            Instruction::AddI { dst, lhs, value } => {
                self.binary_op(frame, dst, Arithmetic::Add, lhs, Operand::Integer(value))
            }
            Instruction::Unm { dst, src } => {
                self.unary_meta(frame, dst, src, Event::Unm, is_number, number::negate)
            }
            Instruction::Plus { dst, src } => {
                self.unary(frame, dst, src, number::plus).map(running)
            }
            Instruction::BNot { dst, src } => self.unary_meta(
                frame,
                dst,
                src,
                Event::BNot,
                |value| matches!(value, Value::Integer(_)),
                number::bit_not,
            ),
            Instruction::Not { dst, src } => {
                let value = self.register(frame, src);
                self.truth_then(frame, value, Then::Not(dst))
            }
            Instruction::Len { dst, src } => self.length(frame, dst, src),
            Instruction::Repr { dst, src } => self.text(frame, TextOp::Repr { dst, src }),
            Instruction::Join { first, count } => self.text(frame, TextOp::Join { first, count }),
            Instruction::Eq { lhs, rhs, jump_if } => {
                let (a, b) = (self.register(frame, lhs), self.register(frame, rhs));
                self.equal(frame, a, b, jump_if)
            }
            Instruction::Is { lhs, rhs, jump_if } => self
                .raw_equal(self.register(frame, lhs), self.register(frame, rhs))
                .map(|equal| operators::branch(frame, equal, jump_if)),
            Instruction::EqK {
                lhs,
                constant,
                jump_if,
            } => self
                .raw_equal(
                    self.register(frame, lhs),
                    self.constant(frame, usize::from(constant)),
                )
                .map(|equal| operators::branch(frame, equal, jump_if)),
            Instruction::EqI {
                lhs,
                value,
                jump_if,
            } => {
                let equal = number::equal(self.register(frame, lhs), Value::Integer(value.into()));
                Ok(operators::branch(frame, equal == Some(true), jump_if))
            }
            Instruction::Lt { lhs, rhs, jump_if } => {
                let (a, b) = (self.register(frame, lhs), self.register(frame, rhs));
                self.compare(frame, a, b, false, jump_if)
            }
            Instruction::Le { lhs, rhs, jump_if } => {
                let (a, b) = (self.register(frame, lhs), self.register(frame, rhs));
                self.compare(frame, a, b, true, jump_if)
            }
            Instruction::LtI {
                lhs,
                value,
                jump_if,
            } => {
                let a = self.register(frame, lhs);
                self.compare(frame, a, Value::Integer(value.into()), false, jump_if)
            }
            Instruction::LeI {
                lhs,
                value,
                jump_if,
            } => {
                let a = self.register(frame, lhs);
                self.compare(frame, a, Value::Integer(value.into()), true, jump_if)
            }
            Instruction::GtI {
                lhs,
                value,
                jump_if,
            } => {
                let b = self.register(frame, lhs);
                self.compare(frame, Value::Integer(value.into()), b, false, jump_if)
            }
            Instruction::GeI {
                lhs,
                value,
                jump_if,
            } => {
                let b = self.register(frame, lhs);
                self.compare(frame, Value::Integer(value.into()), b, true, jump_if)
            }
            Instruction::In { lhs, rhs, jump_if } => {
                let (key, container) = (self.register(frame, lhs), self.register(frame, rhs));
                self.membership(frame, key, container, jump_if)
            }
            Instruction::Test { src, jump_if } => {
                let value = self.register(frame, src);
                self.truth_then(frame, value, Then::Branch(jump_if))
            }
            Instruction::TestSet { dst, src, jump_if } => {
                let value = self.register(frame, src);
                self.truth_then(frame, value, Then::TestSet { dst, src, jump_if })
            }
            Instruction::NewList { dst, capacity } => self
                .heap
                .create_list(usize::from(capacity))
                .and_then(|list| self.put(slot(frame, dst), list))
                .map(running),
            Instruction::Append { list, count } => self.append(frame, list, count).map(running),
            Instruction::Tuple { list } => {
                let at = slot(frame, list);
                match self.stack.get(at) {
                    Value::List(handle) => self
                        .heap
                        .tuple_of_list(handle)
                        .and_then(|tuple| self.put(at, tuple))
                        .map(running),
                    _ => Err(Error::InvalidCode),
                }
            }
            Instruction::Format { dst, value, spec } => {
                self.text(frame, TextOp::Format { dst, value, spec })
            }
        }
    }

    /// Puts `R[lhs] op rhs` in register `dst`, for a binary operator whose right operand is
    /// `rhs`.
    fn binary_op(
        &mut self,
        frame: &mut Frame,
        dst: u8,
        op: impl Into<Binary>,
        lhs: u8,
        rhs: Operand,
    ) -> Result<Flow, Error> {
        let a = self.register(frame, lhs);
        let b = match rhs {
            Operand::Register(register) => self.register(frame, register),
            Operand::Constant(index) => self.constant(frame, usize::from(index)),
            Operand::Integer(value) => Value::Integer(value.into()),
        };
        match op.into() {
            Binary::Arithmetic(op) => self.arithmetic(frame, dst, op, a, b),
            Binary::Bitwise(op) => self.bitwise(frame, dst, op, a, b),
        }
    }

    /// Returns the word of the running frame's next instruction, and moves past it.
    fn fetch(&self, frame: &mut Frame) -> Result<u32, Error> {
        let word = self
            .heap
            .prototypes
            .find(frame.proto)
            .and_then(|proto| proto.body.words.get(frame.pc).copied());
        frame.pc = frame.pc.saturating_add(1);
        word.ok_or(Error::InvalidCode)
    }

    /// Returns the operand of the `EXTRA` word that must come next, and moves past it.
    fn extra(&self, frame: &mut Frame) -> Result<usize, Error> {
        self.fetch(frame)
            .and_then(|word| Instruction::decode(word).map_err(Error::from))
            .and_then(|instruction| extra_operand(instruction).ok_or(Error::InvalidCode))
    }

    /// Returns the value of `register` in `frame`, without a reference of its own.
    pub(super) fn register(&self, frame: &Frame, register: u8) -> Value {
        self.stack.get(slot(frame, register))
    }

    /// Returns the running function's constant `index`, without a reference of its own: `nil`
    /// past the last.
    pub(super) fn constant(&self, frame: &Frame, index: usize) -> Value {
        self.heap
            .prototypes
            .get(frame.proto)
            .ok()
            .and_then(|proto| proto.body.constants.get(index).copied())
            .unwrap_or(Value::Nil)
    }

    /// Returns the number of values from `start` that an operand of `B` or `C` names: one fewer
    /// than the operand, or every value up to the top for 0.
    #[inline]
    pub(super) fn count(&self, start: usize, operand: u8) -> usize {
        match operand {
            0 => self.top.saturating_sub(start),
            operand => usize::from(operand) - 1,
        }
    }

    /// Puts `value`, a counted reference, in `slot`.
    pub(super) fn put(&mut self, slot: usize, value: Value) -> Result<(), Error> {
        self.stack.put(slot, value, &mut self.heap)
    }

    /// Puts a copy of `value` in `slot`, with a counted reference of its own.
    pub(super) fn copy_to(&mut self, slot: usize, value: Value) -> Result<(), Error> {
        self.heap
            .increment(value)
            .and_then(|()| self.put(slot, value))
    }

    /// Puts `value` in the `count` registers from `first`.
    fn fill(&mut self, frame: &Frame, first: u8, count: u8, value: Value) -> Result<(), Error> {
        let start = slot(frame, first);
        (0..usize::from(count)).try_for_each(|index| self.put(start + index, value))
    }

    /// Returns the name that the operand `operand` of `CHECKASSIGNED` or `CHECKGLOBAL` names: the
    /// string constant `operand - 1`, or `?` for 0 or a constant that isn't a string.
    fn name(&mut self, frame: &Frame, operand: u16) -> Result<Box<str>, Error> {
        let index = usize::from(operand).checked_sub(1).unwrap_or(usize::MAX);
        self.name_text(Name::constant(frame.proto, index))
    }

    /// Returns the cell of the running function's upvalue `upvalue`, and what it holds.
    fn cell(&self, frame: &Frame, upvalue: u8) -> Option<(Handle, Cell)> {
        self.closure_cell(frame.closure, usize::from(upvalue))
    }

    /// Returns the cell of upvalue `n`, counted from 0, of the closure `closure`, and what it
    /// holds, or `None` when the closure has no such upvalue.
    pub(super) fn closure_cell(&self, closure: Handle, n: usize) -> Option<(Handle, Cell)> {
        self.heap
            .closures
            .get(closure)
            .ok()
            .and_then(|closure| closure.cells.get(n).copied())
            .and_then(|handle| self.heap.cells.get(handle).ok().map(|&cell| (handle, cell)))
    }

    /// Returns the value of the running function's upvalue `upvalue`, without a reference of its
    /// own.
    pub(super) fn upvalue(&self, frame: &Frame, upvalue: u8) -> Value {
        self.cell_value(self.cell(frame, upvalue))
    }

    /// Returns the value the cell `cell` holds, without a reference of its own: its local's while
    /// it is open, or its own once it is closed; `nil` for no cell.
    pub(super) fn cell_value(&self, cell: Option<(Handle, Cell)>) -> Value {
        cell.map_or(Value::Nil, |(_, cell)| match cell {
            Cell::Open { thread, slot } => self.open_value(thread, slot),
            Cell::Closed(value) => value,
        })
    }

    /// Returns the value in slot `slot` of the stack of the coroutine `thread`, or of the main
    /// thread for `None`, without a reference of its own: the running thread's stack is the
    /// state's own, and a waiting thread's is in its place.
    pub(super) fn open_value(&self, thread: Option<Handle>, slot: u32) -> Value {
        let slot = usize::try_from(slot).unwrap_or(usize::MAX);
        if thread == self.running {
            self.stack.get(slot)
        } else {
            thread
                .map_or(Some(&self.main), |thread| {
                    self.heap.threads.get(thread).ok().map(Thread::state)
                })
                .map_or(Value::Nil, |state| state.stack.get(slot))
        }
    }

    /// Puts `value`, a counted reference, in slot `slot` of the stack of the coroutine `thread`, or
    /// of the main thread for `None`, and releases the value it held.
    pub(super) fn store_open(
        &mut self,
        thread: Option<Handle>,
        slot: u32,
        value: Value,
    ) -> Result<(), Error> {
        self.store_in(thread, usize::try_from(slot).unwrap_or(usize::MAX), value)
    }

    /// Puts `value`, a counted reference, in slot `slot` of the stack of the coroutine `thread`, or
    /// of the main thread for `None`, and releases the value it held. A coroutine that was freed
    /// has no slot to hold it, so it is released at once.
    pub(super) fn store_in(
        &mut self,
        thread: Option<Handle>,
        slot: usize,
        value: Value,
    ) -> Result<(), Error> {
        if thread == self.running {
            return self.put(slot, value);
        }
        let old = match thread {
            None => self.main.stack.replace(slot, value),
            Some(thread) => self.heap.threads.get_mut(thread).map_or(value, |object| {
                object.state_mut().stack.replace(slot, value)
            }),
        };
        self.heap.release(old)
    }

    /// Sets the running function's upvalue `upvalue` to a copy of `value`: the local's slot while
    /// its cell is open, or the cell itself once it is closed.
    fn set_upvalue(&mut self, frame: &Frame, upvalue: u8, value: Value) -> Result<(), Error> {
        self.store_cell(self.cell(frame, upvalue), value)
    }

    /// Stores a copy of `value` in the cell `cell`: in its local's slot while it is open, or in the
    /// cell itself once it is closed, releasing the value it replaces; nothing for no cell.
    pub(super) fn store_cell(
        &mut self,
        cell: Option<(Handle, Cell)>,
        value: Value,
    ) -> Result<(), Error> {
        self.heap.increment(value).and_then(|()| match cell {
            Some((_, Cell::Open { thread, slot })) => self.store_open(thread, slot, value),
            Some((handle, Cell::Closed(old))) => self
                .heap
                .cells
                .get_mut(handle)
                .map(|place| *place = Cell::Closed(value))
                .and_then(|()| self.heap.release(old)),
            None => self.heap.release(value),
        })
    }

    /// Runs `METHOD`: puts the object in `dst + 1`, then its field `key` in `dst`, through
    /// `__index` metamethods.
    fn method(&mut self, frame: &mut Frame, dst: u8, object: u8, key: u8) -> Result<Flow, Error> {
        let object = self.register(frame, object);
        let key = self.constant(frame, usize::from(key));
        self.copy_to(slot(frame, dst) + 1, object)
            .and_then(|()| self.get_into(frame, dst, object, key))
    }

    /// Runs `SETLIST`: stores the `count` values after the table in `table` at the positions from
    /// the `EXTRA` word's operand on, first growing the table's array part to hold them all. The
    /// compiler emits it for a new table alone, but a precompiled chunk may name any, such as a
    /// library's, which no script changes.
    fn set_list(&mut self, frame: &mut Frame, table: u8, count: u8) -> Result<(), Error> {
        let at = slot(frame, table);
        let count = match count {
            0 => self.top.saturating_sub(at + 1),
            count => usize::from(count),
        };
        self.heap.work.add(value_units(count));
        let extent = frame.extent;
        self.extra(frame)
            .and_then(|start| match self.stack.get(at) {
                Value::Table(handle) => self
                    .heap
                    .check_writable(handle, integer(start))
                    .and_then(|()| self.heap.table_grow_array(handle, start + count))
                    .and_then(|()| {
                        (0..count).try_for_each(|index| {
                            self.heap.table_set(
                                handle,
                                integer(start + index),
                                self.stack.get(at + 1 + index),
                            )
                        })
                    })
                    // Values up to the top past the frame's registers are no longer needed.
                    .and_then(|()| self.stack.truncate(extent, &mut self.heap)),
                _ => Err(Error::InvalidCode),
            })
    }

    /// Runs `APPEND`: adds the `count` values after the list in `list` to its end, or every value
    /// up to the top for 0.
    fn append(&mut self, frame: &Frame, list: u8, count: u8) -> Result<(), Error> {
        let at = slot(frame, list);
        let count = match count {
            0 => self.top.saturating_sub(at + 1),
            count => usize::from(count),
        };
        self.heap.work.add(value_units(count));
        match self.stack.get(at) {
            Value::List(handle) => (0..count)
                .try_for_each(|index| {
                    self.heap
                        .list_append(handle, self.stack.get(at + 1 + index))
                })
                // Values up to the top past the frame's registers are no longer needed.
                .and_then(|()| self.stack.truncate(frame.extent, &mut self.heap)),
            _ => Err(Error::InvalidCode),
        }
    }

    /// Calls the value in slot `func` with the `count` arguments after it, through `__call`
    /// metamethods, for a return that does what `kind` says. A Lua function's frame becomes the
    /// running one, and `frame` waits for it to return, unless it is of no function; a native
    /// function's call is left to [`Vm::run_loop`], as the flow this returns says.
    #[inline(never)]
    pub(super) fn invoke(
        &mut self,
        frame: &mut Frame,
        func: usize,
        count: usize,
        kind: Kind,
    ) -> Result<Flow, Error> {
        let asked = count;
        let (callee, count) = self.callable(func, count)?;
        match callee {
            Callee::Lua(closure) => {
                let caller = *frame;
                if caller.kind != Kind::Base && self.frames.len() == self.frames.capacity() {
                    self.room_for_frame(&caller)?;
                }
                self.enter(frame, closure, func, count, kind)?;
                frame.extra = added(asked, count);
                if caller.kind != Kind::Base {
                    self.frames.push(caller);
                }
                self.hook_lua_call(frame)?;
                Ok(Flow::Run)
            }
            Callee::Native(native) => Ok(Flow::Native {
                level: NativeLevel::new(func, native, kind, added(asked, count)),
                count,
                results: Results::Placed,
            }),
        }
    }

    /// Goes on with `request`, which the native function in slot `func`, called by the running
    /// frame `frame` for a return that does what `kind` says, made, with the `pushed` values it
    /// pushed last. An error the request raises gets no position, as an error a native function
    /// returns gets none (ADR-0051).
    pub(super) fn request(
        &mut self,
        frame: &mut Frame,
        func: usize,
        pushed: usize,
        request: Request,
        kind: Kind,
    ) -> Result<Flow, Error> {
        let lua = frame.kind != Kind::Base;
        self.heap.work.add(value_units(pushed));
        match request {
            Request::Protected { handler, .. } => self.protect(frame, func, pushed, handler, kind),
            Request::Resume(thread) => {
                self.resume_thread(frame, func, pushed, thread, kind, Purpose::Resume)
            }
            Request::Wrap(thread) => {
                self.resume_thread(frame, func, pushed, thread, kind, Purpose::Wrap)
            }
            Request::Yield => self.yield_values(frame, func, pushed, kind),
            Request::Close(thread) => self.close_thread(frame, func, thread, kind),
        }
        .map_err(|error| if lua { error.raised_by_native() } else { error })
    }

    /// Runs `TAILCALL`: closes the running frame's cells, then calls the value in slot `at` with the
    /// `count` arguments after it, through `__call` metamethods, in the running frame's place, so
    /// its results go to the running frame's caller. The compiler emits no `TAILCALL` where a
    /// `<close>` variable is open.
    #[inline(never)]
    pub(super) fn tail_call(
        &mut self,
        frame: &mut Frame,
        at: usize,
        count: usize,
    ) -> Result<Flow, Error> {
        if self.to_close.last().is_some_and(|&open| open >= frame.base) {
            return Err(Error::InvalidCode);
        }
        self.heap.work.add(value_units(count));
        let (target, kind, asked) = (frame.func, frame.kind, count);
        self.close(frame.base)?;
        let (callee, count) = self.callable(at, count)?;
        match callee {
            Callee::Lua(closure) => {
                for index in 0..=count {
                    let value = self.stack.take(at + index);
                    self.put(target + index, value)?;
                }
                self.enter(frame, closure, target, count, kind)?;
                frame.tail = true;
                frame.extra = added(asked, count);
                self.hook_lua_call(frame)?;
                Ok(Flow::Run)
            }
            // A native function a tail call reaches is called by the instruction, as PUC-Rio
            // calls a C function there, so its level is no tail call's.
            Callee::Native(native) => Ok(Flow::Native {
                level: NativeLevel::new(at, native, Kind::Lua(None), added(asked, count)),
                count,
                results: Results::Returned,
            }),
        }
    }

    /// Runs a return of the `count` values from slot `first`: closes the frame's `<close>`
    /// variables one at a time, running the return again after each, then leaves the frame.
    #[inline(never)]
    pub(super) fn finish_return(
        &mut self,
        frame: &mut Frame,
        first: usize,
        count: usize,
    ) -> Result<Flow, Error> {
        let base = frame.base;
        self.close(base)?;
        if self.to_close.last().is_some_and(|&slot| slot >= base)
            && let Some(flow) = self.close_variable(frame, base, first + count)?
        {
            return Ok(flow);
        }
        self.leave(frame, first, count)
    }

    /// Makes room for the values an instruction with open results writes from `start` when
    /// `results` is 0, and sets the top after them. Returns the number of values to write: `count`
    /// for 0, and one fewer than `results` otherwise.
    fn open_results(&mut self, start: usize, count: usize, results: u8) -> Result<usize, Error> {
        match results {
            0 => self
                .heap
                .with_room(|heap| self.stack.ensure(start + count, &mut heap.meter))
                .map(|()| {
                    self.top = start + count;
                    count
                }),
            results => Ok(usize::from(results) - 1),
        }
    }

    /// Runs `VARARG`: copies the call's extra arguments to the registers from `dst`.
    fn vararg(&mut self, frame: &Frame, dst: u8, results: u8) -> Result<(), Error> {
        let start = slot(frame, dst);
        let count = frame.varargs;
        let first = frame.base.saturating_sub(count);
        self.open_results(start, count, results).and_then(|wanted| {
            self.heap.work.add(value_units(wanted));
            (0..wanted).try_for_each(|index| {
                let value = if index < count {
                    self.stack.get(first + index)
                } else {
                    Value::Nil
                };
                self.copy_to(start + index, value)
            })
        })
    }

    /// Runs `VARARGPACK`: puts a new table in `dst` with the call's extra arguments at 0 to `n - 1`
    /// and their count `n` in its field `n`. Its array part holds exactly the extra arguments, and
    /// its hash part one node, for `n`.
    fn vararg_pack(&mut self, frame: &Frame, dst: u8) -> Result<(), Error> {
        let count = frame.varargs;
        let first = frame.base.saturating_sub(count);
        let at = slot(frame, dst);
        self.heap.work.add(value_units(count));
        self.heap.new_table(count, 1).and_then(|table| {
            let stored = self
                .heap
                .create_string(b"n")
                .and_then(|n| {
                    self.heap
                        .table_set(table, n, integer(count))
                        .and(self.heap.release(n))
                })
                .and_then(|()| {
                    (0..count).try_for_each(|index| {
                        self.heap
                            .table_set(table, integer(index), self.stack.get(first + index))
                    })
                });
            // The register holds the table even after a failure, so the frame releases it.
            let placed = self.put(at, Value::Table(table));
            stored.and(placed)
        })
    }

    /// Runs `VARARGTAB`: copies the values at 0 to `n - 1` of the vararg table in `table`, where
    /// `n` is its field `n`, to the registers from `dst`.
    fn vararg_table(
        &mut self,
        frame: &Frame,
        dst: u8,
        table: u8,
        results: u8,
    ) -> Result<(), Error> {
        let start = slot(frame, dst);
        match self.register(frame, table) {
            Value::Table(handle) => self.vararg_count(handle).and_then(|count| {
                self.open_results(start, count, results).and_then(|wanted| {
                    self.heap.work.add(value_units(wanted));
                    (0..wanted).try_for_each(|index| {
                        let value = if index < count {
                            self.heap.table_get(handle, integer(index))
                        } else {
                            Ok(Value::Nil)
                        };
                        value.and_then(|value| self.put(start + index, value))
                    })
                })
            }),
            _ => Err(Error::VarargCount),
        }
    }

    /// Returns the count of values in the vararg table `table`: its field `n`, which must be an
    /// integer from 0 to 1,073,741,823, as PUC-Rio Lua 5.5.1's `getnumargs` requires.
    fn vararg_count(&mut self, table: Handle) -> Result<usize, Error> {
        self.heap
            .create_string(b"n")
            .and_then(|n| {
                let value = self.heap.table_get(table, n);
                self.heap.release(n).and(value)
            })
            .and_then(|value| match value {
                Value::Integer(count) if (0..=MAX_VARARGS).contains(&count) => {
                    Ok(usize::try_from(count).unwrap_or(0))
                }
                other => self.heap.release(other).and(Err(Error::VarargCount)),
            })
    }

    /// Puts a numeric loop's three values of state in the registers from `at`.
    fn store_loop(&mut self, at: usize, state: [Value; 3]) -> Result<(), Error> {
        (at..)
            .zip(state)
            .try_for_each(|(slot, value)| self.put(slot, value))
    }

    /// Runs `FORPREP`: makes the loop's state from its start, stop, and step, or jumps past its
    /// `FORLOOP` when it makes no pass.
    fn for_prep(&mut self, frame: &mut Frame, base: u8, skip: u16) -> Result<(), Error> {
        let at = slot(frame, base);
        let [start, stop, step] = [at, at + 1, at + 2].map(|slot| self.stack.get(slot));
        for_loop::prepare(start, stop, step).and_then(|state| match state {
            Some(state) => self.store_loop(at, state),
            None => {
                frame.pc = frame.pc.saturating_add(usize::from(skip) + 1);
                Ok(())
            }
        })
    }

    /// Runs `FORLOOP`: steps the loop, and jumps back `count` instructions when it makes another
    /// pass.
    fn for_loop(&mut self, frame: &mut Frame, base: u8, count: u16) -> Result<(), Error> {
        let at = slot(frame, base);
        let state = [at, at + 1, at + 2].map(|slot| self.stack.get(slot));
        for_loop::next(state).and_then(|state| match state {
            Some(state) => {
                frame.pc = back(frame.pc, count);
                self.store_loop(at, state)
            }
            None => Ok(()),
        })
    }

    /// Runs `TFORPREP`: swaps the loop's control value and closing value, checks that the closing
    /// value can be closed, and jumps `skip` instructions, to the loop's `TFORCALL`. A loop over a
    /// list or a tuple starts its position, in the state's register, at 0 (ADR-0050).
    fn tfor_prep(&mut self, frame: &mut Frame, base: u8, skip: u16) -> Result<(), Error> {
        let at = slot(frame, base);
        let control = self.stack.take(at + 2);
        let closing = self.stack.take(at + 3);
        self.put(at + 2, closing)
            .and(self.put(at + 3, control))
            .and_then(|()| self.mark_closable(frame, usize::from(base) + 2))
            .and_then(|()| match self.stack.get(at) {
                Value::List(_) | Value::Tuple(_) => self.put(at + 1, Value::Integer(0)),
                _ => Ok(()),
            })
            .map(|()| frame.pc = frame.pc.saturating_add(usize::from(skip)))
    }

    /// Runs `TFORCALL`: calls the iterator in `base` with the state in `base + 1` and the control
    /// value in `base + 3`, from a copy of the three in `base + 3` to `base + 5`, keeping `results`
    /// results from `base + 3`. A list, a tuple, or a set in place of the iterator gives its next
    /// value instead, without a call.
    fn tfor_call(&mut self, frame: &mut Frame, base: u8, results: u8) -> Result<Flow, Error> {
        let at = slot(frame, base);
        match self.stack.get(at) {
            Value::List(handle) | Value::Tuple(handle) => self
                .next_element(at, handle, usize::from(results))
                .map(running),
            Value::Set(handle) => self
                .next_member(at, handle, usize::from(results))
                .map(running),
            _ => self
                .copy_to(at + 5, self.stack.get(at + 3))
                .and_then(|()| self.copy_to(at + 4, self.stack.get(at + 1)))
                .and_then(|()| self.copy_to(at + 3, self.stack.get(at)))
                .and_then(|()| self.invoke(frame, at + 3, 2, Kind::Lua(Some(results)))),
        }
    }

    /// Puts the element of the list or the tuple `sequence` at the position in slot `at + 1` in
    /// slot `at + 3`, `nil` in the other `results - 1` variables of the loop, and the next
    /// position in slot `at + 1`; or, past the last element, `nil` in slot `at + 1`, which ends the
    /// loop. The elements are read as they are at each pass, so a list that grows in the loop is
    /// visited to its new end, as Python visits it.
    fn next_element(&mut self, at: usize, sequence: Handle, results: usize) -> Result<(), Error> {
        // The position is an integer that `TFORPREP` and this instruction put there.
        let position = collection::integer_index(self.stack.get(at + 1))
            .ok()
            .and_then(|position| usize::try_from(position).ok());
        let element = position.and_then(|position| {
            self.heap
                .elements(sequence)
                .ok()
                .and_then(|values| values.get(position).copied())
                .map(|value| (position, value))
        });
        match element {
            Some((position, value)) => self
                .copy_to(at + 3, value)
                .and_then(|()| self.clear_variables(at, results))
                .and_then(|()| self.put(at + 1, integer(position + 1))),
            None => self.put(at + 1, Value::Nil),
        }
    }

    /// Puts the member of the set `set` after the one in slot `at + 3`, the loop's control value,
    /// or its first after `nil`, in that slot, as `next` steps through a table's keys, and `nil` in
    /// the other `results - 1` variables of the loop. Past the last member it puts `nil` there,
    /// which ends the loop: a set never holds `nil`.
    fn next_member(&mut self, at: usize, set: Handle, results: usize) -> Result<(), Error> {
        self.heap
            .set_next(set, self.stack.get(at + 3))
            .and_then(|member| self.put(at + 3, member.unwrap_or(Value::Nil)))
            .and_then(|()| self.clear_variables(at, results))
    }

    /// Puts `nil` in the variables of the generic `for` loop at slot `at` after its first, up to
    /// `results` variables in all.
    fn clear_variables(&mut self, at: usize, results: usize) -> Result<(), Error> {
        (1..results).try_for_each(|index| self.put(at + 3 + index, Value::Nil))
    }

    /// Runs `CLOSURE`: puts a new closure of the running function's child `child` in `dst`, with a
    /// cell for each of its upvalues, of which each four count a work unit.
    fn closure(&mut self, frame: &Frame, dst: u8, child: u16) -> Result<(), Error> {
        let found = self
            .heap
            .prototypes
            .get(frame.proto)
            .ok()
            .and_then(|proto| proto.children.get(usize::from(child)).copied());
        let Some(child) = found else {
            return Err(Error::InvalidCode);
        };
        // The child's upvalue descriptions leave it while the cells are made, so the heap can
        // change meanwhile, and go back after.
        let descriptions = self
            .heap
            .prototypes
            .get_mut(child)
            .map(|proto| mem::take(&mut proto.upvalues))
            .unwrap_or_default();
        self.heap.work.add(value_units(descriptions.len()));
        let mut cells = Vec::new();
        let made = cells
            .try_reserve_exact(descriptions.len())
            .map_err(Error::from)
            .and_then(|()| {
                descriptions.iter().try_for_each(|&description| {
                    self.capture(frame, description)
                        .map(|cell| cells.push(cell))
                })
            });
        let restored = self
            .heap
            .prototypes
            .get_mut(child)
            .map(|proto| proto.upvalues = descriptions);
        // The closure's room comes before it takes the cells over, so that a refusal releases them.
        let room = made.and(restored).and_then(|()| {
            self.heap
                .make_room_for(|heap| &heap.closures, cells_charge(cells.len()))
        });
        match room {
            Ok(()) => self
                .heap
                .prototypes
                .increment(child)
                .and_then(|()| self.heap.create_closure(child, cells))
                .and_then(|closure| self.put(slot(frame, dst), Value::Function(closure))),
            Err(error) => {
                let mut released = Ok(());
                for cell in cells {
                    released = released.and(self.heap.decrement_cell(cell, true));
                }
                released.and(self.heap.free_pending()).and(Err(error))
            }
        }
    }

    /// Returns the cell for an upvalue that `description` describes, with a counted reference of
    /// its own: the open cell of a register of the running frame, or a cell of the running
    /// function's own.
    fn capture(&mut self, frame: &Frame, description: UpvalueDesc) -> Result<Handle, Error> {
        match description {
            UpvalueDesc::Register(register) => self.open_cell(slot(frame, register)),
            UpvalueDesc::Upvalue(upvalue) => self
                .cell(frame, upvalue)
                .map_or(Err(Error::InvalidCode), |(handle, _)| {
                    self.heap.cells.increment(handle).map(|()| handle)
                }),
        }
    }
}
