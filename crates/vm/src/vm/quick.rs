//! The quick loop: it runs the instructions whose work is a few steps on the running frame's
//! registers, its function's constants and upvalues, and the heap, with the calls of Lua functions
//! and their returns. It leaves every other one to the general code, which runs any instruction:
//! [`Vm::execute`] goes back and forth between the two. Calls of native functions are here too, but
//! the loop ends before each (ADR-0111). This is a module of its own because speed alone decides its
//! shape: it runs most of the instructions of a script.
//!
//! # What it leaves out
//!
//! Before each instruction, the general code looks at the instruction budget, the thread's hook,
//! and the comparisons that wait, and after it, for a loop collection or a finalizer that is due.
//! Few instructions here can change any of these but the budget, so the loop looks at the rest only
//! before it starts, and again after the two kinds that can:
//!
//! - One that drops a reference with more to do than to take one from a count, or to record a
//!   candidate for the loop collector, may free objects, and so queue a finalizer. The loop looks
//!   after each of those, in [`Run::release`].
//! - One that makes a table may make a collection due. The loop looks after it, in
//!   [`Run::new_table`].
//!
//! An instruction that the loop can't finish has changed nothing, so the general code runs it from
//! its start: one that needs a metamethod, for example, or that raises an error.
//!
//! # How it counts
//!
//! An instruction that runs costs one unit of the instruction budget, as it does everywhere. The
//! loop doesn't count each: it checks when a frame starts, and at each jump, that the budget holds
//! every instruction from there to the end of the function's code, and works out how many ran from
//! the position where it stops. [`Run::spare`] says how.

use std::mem;
use std::rc::Rc;

use lunite_bytecode::Opcode;

use super::native::NativeCall;
use super::{Flow, Frame, Kind, NativeLevel, Results, Vm, for_loop};
use crate::function::{Body, Callable, Cell};
use crate::number::Arithmetic;
use crate::quick_paths::{arithmetic, equal, less, less_equal, signed, truth};
use crate::work::value_units;
use crate::{Error, Handle, Heap, Value};

/// Why the quick loop ended, and so what [`Vm::execute`] does next.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Exit {
    /// The instruction in this word, which is counted, and which the frame is past, needs the
    /// general code.
    Slow(u32),
    /// The same of a call.
    Call(u32),
    /// The same of a tail call.
    TailCall(u32),
    /// The same of a return.
    Return(u32),
    /// The next instruction, which isn't counted, needs every check before it.
    Careful,
    /// The last instruction is done, and something has to come before the next: the error of a
    /// reference that it dropped, or a safe point.
    Done,
}

/// A word of code, whose operands the loop reads one at a time, as the instruction needs them: the
/// operands of the [`Instruction`](lunite_bytecode::Instruction) that the word encodes, as a test
/// checks.
#[derive(Clone, Copy, Debug)]
struct Word(u32);

impl Word {
    /// Returns the byte of the opcode.
    #[inline(always)]
    const fn opcode(self) -> u8 {
        let [byte, ..] = self.0.to_le_bytes();
        byte
    }

    /// Returns the operand `A`.
    #[inline(always)]
    fn a(self) -> usize {
        let [_, a, ..] = self.0.to_le_bytes();
        usize::from(a)
    }

    /// Returns the operand `B`.
    #[inline(always)]
    fn b(self) -> usize {
        usize::from(self.byte_b())
    }

    /// Returns the operand `C`.
    #[inline(always)]
    fn c(self) -> usize {
        usize::from(self.byte_c())
    }

    /// Returns the operand `B` as the byte it is.
    #[inline(always)]
    const fn byte_b(self) -> u8 {
        let [.., b, _] = self.0.to_le_bytes();
        b
    }

    /// Returns the operand `C` as the byte it is.
    #[inline(always)]
    const fn byte_c(self) -> u8 {
        let [.., c] = self.0.to_le_bytes();
        c
    }

    /// Returns the operand `sB`.
    #[inline(always)]
    fn signed_b(self) -> i64 {
        i64::from(self.byte_b().cast_signed())
    }

    /// Returns the operand `sC`.
    #[inline(always)]
    const fn signed_c(self) -> i8 {
        self.byte_c().cast_signed()
    }

    /// Returns the operand `k` of a test: whether it jumps for a result of `true`.
    #[inline(always)]
    fn jump_if(self) -> bool {
        self.c() != 0
    }

    /// Returns the operand `Bx`.
    #[inline(always)]
    fn bx(self) -> usize {
        usize::from(self.unsigned_bx())
    }

    /// Returns the operand `Bx` in the 16 bits it has.
    #[inline(always)]
    const fn unsigned_bx(self) -> u16 {
        let [_, _, low, high] = self.0.to_le_bytes();
        u16::from_le_bytes([low, high])
    }

    /// Returns the operand `sBx`.
    #[inline(always)]
    const fn signed_bx(self) -> i16 {
        let [_, _, low, high] = self.0.to_le_bytes();
        i16::from_le_bytes([low, high])
    }

    /// Returns the operand `sJ`.
    #[inline(always)]
    const fn offset(self) -> i32 {
        self.0.cast_signed() >> 8
    }
}

// The bytes of the opcodes that the loop runs. It matches on the byte of a word, because a match on
// the `Opcode` that the byte names took 6% more of the processor's time on the five programs of
// M6.7: it looks every byte up in a table first.
const MOVE: u8 = Opcode::Move.byte();
const LOADI: u8 = Opcode::LoadI.byte();
const LOADF: u8 = Opcode::LoadF.byte();
const LOADK: u8 = Opcode::LoadK.byte();
const LOADFALSE: u8 = Opcode::LoadFalse.byte();
const LOADTRUE: u8 = Opcode::LoadTrue.byte();
const LOADNIL: u8 = Opcode::LoadNil.byte();
const LOADSELF: u8 = Opcode::LoadSelf.byte();
const GETUPVAL: u8 = Opcode::GetUpval.byte();
const SETUPVAL: u8 = Opcode::SetUpval.byte();
const GETTABUP: u8 = Opcode::GetTabUp.byte();
const GETTABLE: u8 = Opcode::GetTable.byte();
const GETI: u8 = Opcode::GetI.byte();
const GETFIELD: u8 = Opcode::GetField.byte();
const SETTABUP: u8 = Opcode::SetTabUp.byte();
const SETTABLE: u8 = Opcode::SetTable.byte();
const SETI: u8 = Opcode::SetI.byte();
const SETFIELD: u8 = Opcode::SetField.byte();
const METHOD: u8 = Opcode::Method.byte();
const ADD: u8 = Opcode::Add.byte();
const SUB: u8 = Opcode::Sub.byte();
const MUL: u8 = Opcode::Mul.byte();
const MOD: u8 = Opcode::Mod.byte();
const DIV: u8 = Opcode::Div.byte();
const ADDK: u8 = Opcode::AddK.byte();
const SUBK: u8 = Opcode::SubK.byte();
const MULK: u8 = Opcode::MulK.byte();
const MODK: u8 = Opcode::ModK.byte();
const DIVK: u8 = Opcode::DivK.byte();
const ADDI: u8 = Opcode::AddI.byte();
const JMP: u8 = Opcode::Jmp.byte();
const LT: u8 = Opcode::Lt.byte();
const LE: u8 = Opcode::Le.byte();
const EQ: u8 = Opcode::Eq.byte();
const EQK: u8 = Opcode::EqK.byte();
const EQI: u8 = Opcode::EqI.byte();
const LTI: u8 = Opcode::LtI.byte();
const LEI: u8 = Opcode::LeI.byte();
const GTI: u8 = Opcode::GtI.byte();
const GEI: u8 = Opcode::GeI.byte();
const TEST: u8 = Opcode::Test.byte();
const FORLOOP: u8 = Opcode::ForLoop.byte();
const FORPREP: u8 = Opcode::ForPrep.byte();
const TFORCALL: u8 = Opcode::TForCall.byte();
const TFORLOOP: u8 = Opcode::TForLoop.byte();
const NEWTABLE: u8 = Opcode::NewTable.byte();
const CALL: u8 = Opcode::Call.byte();
const TAILCALL: u8 = Opcode::TailCall.byte();
const RETURN: u8 = Opcode::Return.byte();
const RETURN0: u8 = Opcode::Return0.byte();
const RETURN1: u8 = Opcode::Return1.byte();

/// The slots of the stack, split at the running frame's first register, so that the loop reaches a
/// register without adding the frame's base to its number.
struct Registers<'a> {
    /// The slots below the frame's registers.
    below: &'a mut [Value],
    /// The frame's registers, and the slots in use after them.
    own: &'a mut [Value],
}

impl<'a> Registers<'a> {
    /// Returns the registers of a frame whose first is at `base` of `slots`.
    #[inline(always)]
    fn new(slots: &'a mut [Value], base: usize) -> Self {
        let (below, own) = slots.split_at_mut(base.min(slots.len()));
        Self { below, own }
    }

    /// Returns the value of `register`, without a reference of its own: `nil` past the last.
    #[inline(always)]
    fn get(&self, register: usize) -> Value {
        self.own.get(register).copied().unwrap_or(Value::Nil)
    }

    /// Puts `value`, a counted reference, in `register`, and returns the value that the register
    /// held, or `value` itself past the last register.
    #[inline(always)]
    fn replace(&mut self, register: usize, value: Value) -> Value {
        match self.own.get_mut(register) {
            Some(place) => mem::replace(place, value),
            None => value,
        }
    }

    /// Returns the value in `slot` of the stack, as [`Registers::get`] does of a register.
    #[inline(always)]
    fn get_slot(&self, slot: usize) -> Value {
        match slot.checked_sub(self.below.len()) {
            Some(register) => self.get(register),
            None => self.below[slot],
        }
    }

    /// Puts `value` in `slot` of the stack, as [`Registers::replace`] does in a register.
    #[inline(always)]
    fn replace_slot(&mut self, slot: usize, value: Value) -> Value {
        match slot.checked_sub(self.below.len()) {
            Some(register) => self.replace(register, value),
            None => mem::replace(&mut self.below[slot], value),
        }
    }
}

/// What the instructions of one frame work on.
///
/// Each method that runs an instruction returns whether the loop goes on. One that returns `false`
/// has changed nothing, unless it set `finished`.
struct Run<'a> {
    words: &'a [u32],
    constants: &'a [Value],
    registers: Registers<'a>,
    heap: &'a mut Heap,
    /// The running closure.
    closure: Handle,
    /// The running coroutine, or `None` for the main thread, in whose stack the registers are.
    thread: Option<Handle>,
    /// The position of the next instruction.
    pc: usize,
    /// The units of the instruction budget that are left once every instruction from `pc` to the
    /// end of the code has run.
    ///
    /// While the code runs straight on, what is left and the instructions still to come go down
    /// together, so this number stays as it is, and an instruction costs the loop nothing to
    /// count. It changes at a jump, by the jump's length, since the instructions between are then
    /// run again or passed over, and by the work units of an instruction that counts some. The
    /// loop ends before it falls below 0.
    spare: i64,
    /// Where the first error of a reference that couldn't be dropped goes.
    dropped: &'a mut Result<(), Error>,
    /// Whether the last instruction is done, although the loop ends after it.
    finished: bool,
}

impl Run<'_> {
    /// Returns the value of `register`, without a reference of its own.
    #[inline(always)]
    fn get(&self, register: usize) -> Value {
        self.registers.get(register)
    }

    /// Returns the constant `index`, without a reference of its own: `nil` past the last.
    #[inline(always)]
    fn constant(&self, index: usize) -> Value {
        self.constants.get(index).copied().unwrap_or(Value::Nil)
    }

    /// Returns the value of the running closure's upvalue `n`, without a reference of its own,
    /// unless it is a local of another thread.
    #[inline(always)]
    fn upvalue(&self, n: usize) -> Option<Value> {
        match self.heap.upvalue_cell(self.closure, n)? {
            Cell::Closed(value) => Some(value),
            Cell::Open { thread, slot } if thread == self.thread => {
                Some(self.registers.get_slot(position(slot)))
            }
            Cell::Open { .. } => None,
        }
    }

    /// Puts `value`, a counted reference, in `register`.
    #[inline(always)]
    fn put(&mut self, register: usize, value: Value) -> bool {
        let old = self.registers.replace(register, value);
        self.drop(old)
    }

    /// Puts `value`, which names no object, in `register`, unless there is none.
    #[inline(always)]
    fn put_some(&mut self, register: usize, value: Option<Value>) -> bool {
        match value {
            Some(value) => self.put(register, value),
            None => false,
        }
    }

    /// Puts a copy of `value` in `register`, with a counted reference of its own.
    #[inline(always)]
    fn copy(&mut self, register: usize, value: Value) -> bool {
        if value.is_object() && !self.heap.retain(value) {
            return false;
        }
        self.put(register, value)
    }

    /// Puts a copy of `value` in `register`, as [`Run::copy`] does, unless there is none.
    #[inline(always)]
    fn copy_some(&mut self, register: usize, value: Option<Value>) -> bool {
        match value {
            Some(value) => self.copy(register, value),
            None => false,
        }
    }

    /// Drops the counted reference `old`.
    #[inline(always)]
    fn drop(&mut self, old: Value) -> bool {
        if !old.is_object() || self.heap.shed(old) {
            return true;
        }
        // The call below takes an address. This copy is the only value that it keeps in memory.
        let spilled = old;
        self.release(&spilled)
    }

    /// Drops the counted reference `old`, which needs more than one taken from a count, and ends
    /// the loop after the instruction when that leaves something to do before the next.
    #[inline(always)]
    fn release(&mut self, old: &Value) -> bool {
        let (units, goes_on) = self.heap.release_in_loop(old, self.dropped);
        self.spare -= units;
        self.finished |= !goes_on || self.spare < 0;
        !self.finished
    }

    /// Ends a store of `value`, which has a counted reference for it already: drops the value that
    /// it replaced, or takes that reference back when the general code has to do the store.
    #[inline(always)]
    fn settle(&mut self, value: Value, replaced: Option<Value>) -> bool {
        match replaced {
            Some(old) => self.drop(old),
            None => {
                if value.is_object() {
                    let spilled = value;
                    self.heap.undo_retain(&spilled);
                }
                false
            }
        }
    }

    /// Returns whether the budget holds `units` work units beside the instructions to come.
    #[inline(always)]
    fn affords(&self, units: usize) -> bool {
        signed(units) <= self.spare
    }

    /// Counts `units` work units, which most instructions have none of.
    #[inline(always)]
    fn count(&mut self, units: usize) {
        if units > 0 {
            self.spare -= signed(units);
            self.heap.work.add(units);
        }
    }

    /// Goes on with the instruction `offset` instructions from position `from`, unless that is
    /// before the first, or the budget may end before the code that starts there does.
    #[inline(always)]
    fn go(&mut self, from: usize, offset: i32) -> bool {
        let spare = self.spare + i64::from(offset);
        let target = isize::try_from(offset)
            .ok()
            .and_then(|offset| from.checked_add_signed(offset));
        match target {
            Some(target) if spare >= 0 => {
                self.pc = target;
                self.spare = spare;
                true
            }
            _ => false,
        }
    }

    /// Ends the test in `w`, whose answer is `result`, as [`branch`](super::operators::branch) does:
    /// the next instruction, a jump, runs only when the answer is the one that the test jumps for.
    ///
    /// The jump runs here too, when the budget allows it. That leaves the processor one branch to
    /// predict for both, which took a quarter off the time of the program `loop` of M6.7.
    #[inline(always)]
    fn test(&mut self, w: Word, result: Option<bool>) -> bool {
        let Some(result) = result else { return false };
        if result == w.jump_if() {
            if let Some(&next) = self.words.get(self.pc)
                && Word(next).opcode() == JMP
            {
                // A jump that doesn't go is the next instruction that the loop runs.
                self.go(self.pc + 1, Word(next).offset());
            }
        } else {
            self.pc += 1;
            self.spare += 1;
        }
        true
    }

    /// Runs the test in `w` of a register that holds an integer against the instruction's own.
    #[inline(always)]
    fn test_integer(&mut self, w: Word, holds: impl FnOnce(i64, i64) -> bool) -> bool {
        let result = match self.get(w.a()) {
            Value::Integer(integer) => Some(holds(integer, w.signed_b())),
            _ => None,
        };
        self.test(w, result)
    }

    /// Puts `R[B] op R[C]` in `R[A]`, for two integers or two floats.
    #[inline(always)]
    fn binary(&mut self, op: Arithmetic, w: Word) -> bool {
        let result = arithmetic(op, self.get(w.b()), self.get(w.c()));
        self.put_some(w.a(), result)
    }

    /// Puts `R[B] op K[C]` in `R[A]`, for two integers or two floats.
    #[inline(always)]
    fn binary_constant(&mut self, op: Arithmetic, w: Word) -> bool {
        let result = arithmetic(op, self.get(w.b()), self.constant(w.c()));
        self.put_some(w.a(), result)
    }

    /// Runs `ADDI`, on an integer or a float.
    #[inline(always)]
    fn add_integer(&mut self, w: Word) -> bool {
        let result = match self.get(w.b()) {
            Value::Integer(integer) => {
                Value::Integer(integer.wrapping_add(i64::from(w.signed_c())))
            }
            Value::Float(float) => Value::Float(float + f64::from(w.signed_c())),
            _ => return false,
        };
        self.put(w.a(), result)
    }

    /// Puts `object[key]` in `register`, when a table, a list, or a tuple has it.
    #[inline(always)]
    fn read(&mut self, register: usize, object: Option<Value>, key: Value) -> bool {
        match (object, key) {
            (Some(Value::Table(table)), Value::String(key)) => {
                self.read_field(register, table, key)
            }
            (Some(Value::Table(table)), Value::Integer(key)) => {
                let value = self.heap.quick_index(table, key);
                self.copy_some(register, value)
            }
            (Some(Value::List(sequence) | Value::Tuple(sequence)), Value::Integer(index)) => {
                let value = self.heap.quick_element(sequence, index);
                self.copy_some(register, value)
            }
            _ => false,
        }
    }

    /// Puts the field `key` of `table` in `register`, or what the tables that its `__index` leads
    /// to have for it.
    #[inline(always)]
    fn read_field(&mut self, register: usize, table: Handle, key: Handle) -> bool {
        let found = match self.heap.quick_field(table, key) {
            None => self.heap.quick_inherited(Value::Table(table), key),
            found => found,
        };
        let Some((value, units)) = found else {
            return false;
        };
        if !self.affords(units) || (value.is_object() && !self.heap.retain(value)) {
            return false;
        }
        self.count(units);
        self.put(register, value)
    }

    /// Stores a copy of `value` in `object[key]`, when a table or a list takes it without more to
    /// do. In a table, `nil` deletes the key, which the general code does.
    #[inline(always)]
    fn write(&mut self, object: Option<Value>, key: Value, value: Value) -> bool {
        if value.is_object() && !self.heap.retain(value) {
            return false;
        }
        let deletes = matches!(value, Value::Nil);
        let replaced = match (object, key) {
            (Some(Value::Table(table)), Value::String(key)) if !deletes => {
                self.write_field(table, key, value)
            }
            (Some(Value::Table(table)), Value::Integer(key)) if !deletes => {
                self.heap.quick_store(table, key, value)
            }
            (Some(Value::List(list)), Value::Integer(index)) => {
                self.heap.quick_replace(list, index, value)
            }
            _ => None,
        };
        self.settle(value, replaced)
    }

    /// Stores `value`, a counted reference, in the field `key` of `table`, and returns the value it
    /// replaces. The general code looks the key up twice, once for `__newindex` and once to store
    /// the value, so each link that the one lookup here follows counts twice.
    #[inline(always)]
    fn write_field(&mut self, table: Handle, key: Handle, value: Value) -> Option<Value> {
        let most = usize::try_from(self.spare / 2).unwrap_or(usize::MAX);
        let (old, links) = match self.heap.quick_store_field(table, key, value, most) {
            Some(stored) => stored,
            None => {
                let spilled = value;
                let links = self.heap.quick_add(table, key, &spilled, most)?;
                (Value::Nil, links)
            }
        };
        self.count(links * 2);
        Some(old)
    }

    /// Runs `SETUPVAL`, unless the upvalue is a local of another thread.
    #[inline(always)]
    fn set_upvalue(&mut self, w: Word) -> bool {
        let value = self.get(w.a());
        if value.is_object() && !self.heap.retain(value) {
            return false;
        }
        let replaced = match self.heap.upvalue_cell_mut(self.closure, w.b()) {
            Some(Cell::Closed(place)) => Some(mem::replace(place, value)),
            Some(&mut Cell::Open { thread, slot }) if thread == self.thread => {
                Some(self.registers.replace_slot(position(slot), value))
            }
            _ => None,
        };
        self.settle(value, replaced)
    }

    /// Runs `METHOD`, when the method is in the object or in the tables that its `__index` leads
    /// to.
    #[inline(always)]
    fn method(&mut self, w: Word) -> bool {
        let object = self.get(w.b());
        let Value::String(key) = self.constant(w.c()) else {
            return false;
        };
        let Some((method, units)) = self.heap.quick_inherited(object, key) else {
            return false;
        };
        if !self.affords(units) || !self.heap.retain_both(object, method) {
            return false;
        }
        self.count(units);
        let held = self.registers.replace(w.a() + 1, object);
        let goes_on = self.drop(held);
        // Each of the two values that the registers held is dropped, whatever the first one does.
        self.put(w.a(), method) && goes_on
    }

    /// Runs `NEWTABLE`, which allocates, and so ends the loop after it when that makes a loop
    /// collection due.
    #[inline(always)]
    fn new_table(&mut self, w: Word) -> bool {
        let Some(table) = self.heap.quick_table(w.b(), w.c()) else {
            return false;
        };
        let goes_on = self.put(w.a(), Value::Table(table));
        self.finished |= self.heap.safe_point_due();
        goes_on && !self.finished
    }

    /// Runs `FORPREP`, unless the loop's start, stop, and step make no loop.
    #[inline(always)]
    fn prepare_loop(&mut self, w: Word) -> bool {
        let Some([start, stop, step]) = self.registers.own.get_mut(w.a()..w.a() + 3) else {
            return false;
        };
        match for_loop::prepare(*start, *stop, *step) {
            // The three were numbers, so none of them holds a reference.
            Ok(Some(state)) => {
                [*start, *stop, *step] = state;
                true
            }
            Ok(None) => self.go(self.pc, i32::from(w.unsigned_bx()) + 1),
            Err(_) => false,
        }
    }

    /// Runs `TFORCALL`, for a loop with one variable over a list or a tuple, as
    /// [`Vm::next_element`](super::Vm::next_element) does.
    #[inline(always)]
    fn next_element(&mut self, w: Word) -> bool {
        // Only code that the compiler didn't make writes a position below 0.
        let (Value::List(sequence) | Value::Tuple(sequence), Value::Integer(position @ 0..), 1) =
            (self.get(w.a()), self.get(w.a() + 1), w.c())
        else {
            return false;
        };
        match self.heap.quick_element(sequence, position) {
            Some(value) => {
                let goes_on = self.copy(w.a() + 3, value);
                if goes_on || self.finished {
                    // The position held no reference.
                    let next = Value::Integer(position.wrapping_add(1));
                    self.registers.replace(w.a() + 1, next);
                }
                goes_on
            }
            None => self.put(w.a() + 1, Value::Nil),
        }
    }

    /// Runs `TFORLOOP`, as the general code does.
    #[inline(always)]
    fn generic_loop(&mut self, w: Word) -> bool {
        let control = match self.get(w.a()) {
            Value::List(_) | Value::Tuple(_) => self.get(w.a() + 1),
            _ => self.get(w.a() + 3),
        };
        matches!(control, Value::Nil) || self.go(self.pc, -i32::from(w.unsigned_bx()))
    }

    /// Runs `FORLOOP`, for a loop over integers.
    #[inline(always)]
    fn for_loop(&mut self, w: Word) -> bool {
        let Some(
            [
                Value::Integer(passes),
                Value::Integer(step),
                Value::Integer(value),
            ],
        ) = self.registers.own.get_mut(w.a()..w.a() + 3)
        else {
            return false;
        };
        if *passes == 0 {
            return true;
        }
        let spare = self.spare - signed(w.bx());
        match self.pc.checked_sub(w.bx()) {
            Some(target) if spare >= 0 => {
                *passes = passes.wrapping_sub(1);
                *value = value.wrapping_add(*step);
                self.pc = target;
                self.spare = spare;
                true
            }
            _ => false,
        }
    }
}

/// Returns the position in the stack of the slot that an open cell names.
#[inline(always)]
fn position(slot: u32) -> usize {
    usize::try_from(slot).unwrap_or(usize::MAX)
}

impl Vm {
    /// Runs instructions of `frame` for as long as the quick loop can, and returns why it ended.
    /// The instructions it ran are counted, and `frame` is past them. An error of a reference that
    /// one of them couldn't drop is put in `dropped`, which holds none yet.
    ///
    /// It isn't inlined into [`Vm::execute`], whose frame, which it would make larger, waits on the
    /// native stack while a native function runs.
    #[inline(never)]
    pub(super) fn run_quickly(
        &mut self,
        frame: &mut Frame,
        dropped: &mut Result<(), Error>,
    ) -> Exit {
        let mut body = self.body(frame.proto);
        let (budget, units) = (self.heap.budget_left(), self.heap.work.units());
        let mut left = budget;
        let exit = loop {
            let exit = self.run_frame(frame, &body, &mut left, dropped);
            let goes_on = match exit {
                Exit::Call(word) => self.call_quickly(frame, Word(word), &mut body),
                Exit::Return(word) => self.return_quickly(frame, Word(word), &mut body),
                Exit::TailCall(word) => self.tail_call_quickly(frame, Word(word), &mut body),
                Exit::Slow(_) | Exit::Careful | Exit::Done => false,
            };
            if !goes_on {
                break exit;
            }
        };
        // What went of the budget and isn't a work unit, which the heap has counted, is
        // instructions.
        let units = self.heap.work.units().saturating_sub(units);
        let spent = (budget - left).cast_unsigned();
        self.heap.count_instructions(spent.saturating_sub(units));
        exit
    }

    /// Returns the code and the constants of the prototype `proto`, or none of either when it
    /// names no live prototype.
    fn body(&self, proto: Handle) -> Rc<Body> {
        self.heap
            .prototypes
            .find(proto)
            .map_or_else(Rc::default, |proto| Rc::clone(&proto.body))
    }

    /// Starts the call of a Lua function that the `CALL` in `w` makes, as [`Vm::invoke`] does, and
    /// returns whether it did: not when the stack or the list of frames has to grow, nor for a
    /// vararg function, whose arguments move, nor when [`Stack::clear`] can't drop an argument that
    /// the function doesn't take. Then the general code makes the call.
    ///
    /// [`Stack::clear`]: crate::stack::Stack::clear
    #[inline(always)]
    fn call_quickly(&mut self, frame: &mut Frame, w: Word, body: &mut Rc<Body>) -> bool {
        let func = frame.base + w.a();
        let Value::Function(closure) = self.stack.get(func) else {
            return false;
        };
        let Some((proto, callee)) = self.heap.callee(closure) else {
            return false;
        };
        if callee.is_vararg || self.frames.len() == self.frames.capacity() {
            return false;
        }
        let count = self.count(func + 1, w.byte_b());
        let kept = count.min(usize::from(callee.params));
        let extent = func + 1 + usize::from(callee.max_registers);
        // A function that calls itself goes on with the code at hand.
        let next = (proto != frame.proto).then(|| Rc::clone(&callee.body));
        if !self.stack.clear(func + 1 + kept, extent, &mut self.heap) {
            return false;
        }
        self.frames.push(*frame);
        *frame = Frame {
            closure,
            proto,
            pc: 0,
            func,
            base: func + 1,
            extent,
            varargs: 0,
            kind: Kind::Lua(w.byte_c().checked_sub(1)),
            tail: false,
            extra: 0,
        };
        if let Some(next) = next {
            *body = next;
        }
        true
    }

    /// Runs the return in `w`, as [`Vm::finish_return`] does, and returns whether it did: only to a
    /// Lua function that called this one and keeps at most one result, when the frame leaves no
    /// open cell and no `<close>` variable, and when [`Stack::clear`] can drop each value in its
    /// registers. Otherwise the general code returns.
    ///
    /// [`Stack::clear`]: crate::stack::Stack::clear
    #[inline(always)]
    fn return_quickly(&mut self, frame: &mut Frame, w: Word, body: &mut Rc<Body>) -> bool {
        let (first, count) = self.returned(frame, w);
        let proto = frame.proto;
        if self.closes(frame) || !self.leave_quickly(frame, first, count) {
            return false;
        }
        if frame.proto != proto {
            *body = self.body(frame.proto);
        }
        true
    }

    /// Returns whether leaving `frame` closes an open cell or a `<close>` variable.
    #[inline(always)]
    fn closes(&self, frame: &Frame) -> bool {
        self.open.last().is_some_and(|open| open.slot >= frame.base)
            || self.to_close.last().is_some_and(|&slot| slot >= frame.base)
    }

    /// Starts the call of a Lua function that the `TAILCALL` in `w` makes, as [`Vm::tail_call`]
    /// does, and returns whether it did: not for a call that gives the function more arguments than
    /// it takes, or so many that moving them counts a work unit, nor where [`Vm::call_quickly`]
    /// wouldn't start one or the frame's cells have to be closed. Then the general code makes the
    /// call.
    #[inline(always)]
    fn tail_call_quickly(&mut self, frame: &mut Frame, w: Word, body: &mut Rc<Body>) -> bool {
        let func = frame.base + w.a();
        let Value::Function(closure) = self.stack.get(func) else {
            return false;
        };
        let Some((proto, callee)) = self.heap.callee(closure) else {
            return false;
        };
        let count = self.count(func + 1, w.byte_b());
        if callee.is_vararg || count > usize::from(callee.params) || self.closes(frame) {
            return false;
        }
        let units = value_units(count);
        let extent = frame.func + 1 + usize::from(callee.max_registers);
        let next = (proto != frame.proto).then(|| Rc::clone(&callee.body));
        if units > 0
            || !self
                .stack
                .shift_down(func, count + 1, frame.func, extent, &mut self.heap)
        {
            return false;
        }
        *frame = Frame {
            closure,
            proto,
            pc: 0,
            func: frame.func,
            base: frame.func + 1,
            extent,
            varargs: 0,
            kind: frame.kind,
            tail: true,
            extra: 0,
        };
        if let Some(next) = next {
            *body = next;
        }
        true
    }

    /// Returns the slot of the first value that the return in `w` gives, and how many it gives.
    #[inline(always)]
    fn returned(&self, frame: &Frame, w: Word) -> (usize, usize) {
        let first = frame.base + w.a();
        let count = match w.opcode() {
            RETURN0 => 0,
            RETURN1 => 1,
            _ => self.count(first, w.byte_b()),
        };
        (first, count)
    }

    /// Returns from the running frame, whose cells are closed, with the `count` values from slot
    /// `first`, as [`Vm::leave`] does when no hook is set, and returns whether it did: only to a Lua
    /// function that called this one, and as [`Vm::place_quickly`] does.
    #[inline(always)]
    fn leave_quickly(&mut self, frame: &mut Frame, first: usize, count: usize) -> bool {
        let (Kind::Lua(wanted), Some(&caller)) = (frame.kind, self.frames.last()) else {
            return false;
        };
        if !self.place_quickly(frame.func, first, count, wanted, caller.extent) {
            return false;
        }
        self.frames.pop();
        *frame = caller;
        true
    }

    /// Ends a call whose function is in slot `func`, as [`Vm::place_results`] does with the `count`
    /// results from slot `first`, of which the caller keeps `wanted`, and gives the caller its
    /// registers up to slot `extent` again. Returns whether it did: only when the caller keeps at
    /// most one result, and when [`Stack::clear`] can drop each value in the slots of the call.
    ///
    /// [`Stack::clear`]: crate::stack::Stack::clear
    #[inline(always)]
    fn place_quickly(
        &mut self,
        func: usize,
        first: usize,
        count: usize,
        wanted: Option<u8>,
        extent: usize,
    ) -> bool {
        let kept = wanted.map_or(count, usize::from);
        if kept > 1 {
            return false;
        }
        let result = (kept.min(count) == 1).then(|| self.stack.take(first));
        if !self
            .stack
            .clear(func, extent.max(func + kept), &mut self.heap)
        {
            // Only a register whose value was taken is free to get it back: any other may still
            // hold a reference.
            if let Some(result) = result {
                self.stack.replace(first, result);
            }
            return false;
        }
        self.drop_natives(func);
        self.stack.replace(func, result.unwrap_or(Value::Nil));
        self.top = func + kept;
        true
    }

    /// Runs the `CALL` in `w`, which the quick loop ended at.
    #[inline]
    pub(super) fn run_call(&mut self, frame: &mut Frame, word: u32) -> Result<Flow, Error> {
        let w = Word(word);
        let func = frame.base + w.a();
        let count = self.count(func + 1, w.byte_b());
        let wanted = w.byte_c().checked_sub(1);
        match self.stack.get(func) {
            Value::Native(native) => {
                self.call_native(frame, native, func, count, wanted, Results::Placed)
            }
            _ => self.invoke(frame, func, count, Kind::Lua(wanted)),
        }
    }

    /// Runs the `TAILCALL` in `w`, which the quick loop ended at.
    #[inline]
    pub(super) fn run_tail_call(&mut self, frame: &mut Frame, word: u32) -> Result<Flow, Error> {
        let w = Word(word);
        let func = frame.base + w.a();
        let count = self.count(func + 1, w.byte_b());
        match self.stack.get(func) {
            Value::Native(native) if !self.closes(frame) => {
                self.heap.work.add(value_units(count));
                self.call_native(frame, native, func, count, None, Results::Returned)
            }
            _ => self.tail_call(frame, func, count),
        }
    }

    /// Runs the return in `w`, which the quick loop ended at.
    #[inline]
    pub(super) fn run_return(&mut self, frame: &mut Frame, word: u32) -> Result<Flow, Error> {
        let (first, count) = self.returned(frame, Word(word));
        self.finish_return(frame, first, count)
    }

    /// Calls the native function `native`, in slot `func`, with the `count` arguments after it, for
    /// the running frame `frame`, whose instruction made the call, as [`Vm::run_native`] does. The
    /// quick loop ended at that instruction, so no hook is set.
    ///
    /// It does what most calls need on its own, and leaves each of them that needs more, such as
    /// one that fails or makes a request, to the functions that `run_native` calls.
    ///
    /// Its frame is on the native stack while the function runs, as is that of [`Vm::execute`], and
    /// the function may run another loop of the interpreter. So both frames have to stay small, and
    /// what comes before and after the function is in functions of their own (ADR-0110: 200 nested
    /// calls in 1 MB of stack).
    #[inline(never)]
    fn call_native(
        &mut self,
        frame: &mut Frame,
        native: Handle,
        func: usize,
        count: usize,
        wanted: Option<u8>,
        results: Results,
    ) -> Result<Flow, Error> {
        let level = NativeLevel::new(func, native, Kind::Lua(wanted), 0);
        let Some(function) = self.start_quickly(level, func + 1 + count) else {
            return self.run_native(frame, level, count, results);
        };
        let mut call = NativeCall::new(self, native, func + 1, count, frame);
        let ran = function.run(&mut call);
        let plain = ran.is_ok() && call.request.is_none() && call.failed.is_none();
        let ended = call.end();
        drop(function);
        if plain && self.end_quickly(frame, func, func + 1 + count, wanted, results) {
            Ok(Flow::Run)
        } else {
            self.end_native(frame, level, count, results, ran, ended)
        }
    }

    /// Starts the call of the native function of `level`, whose arguments end before slot `first`,
    /// as [`Vm::start_native`] does when no hook is set, and returns the function. Returns `None`,
    /// for the general code to start the call, when the list of native calls has to grow, when
    /// [`Stack::clear`] can't drop a value past the arguments, and when there is no such function or
    /// argument.
    ///
    /// [`Stack::clear`]: crate::stack::Stack::clear
    #[inline(never)]
    fn start_quickly(&mut self, level: NativeLevel, first: usize) -> Option<Rc<Callable>> {
        if first > self.stack.len() || self.natives.len() == self.natives.capacity() {
            return None;
        }
        let function = Rc::clone(&self.heap.natives.find(level.native)?.function);
        if !self.stack.clear(first, first, &mut self.heap) {
            return None;
        }
        self.natives.push(level);
        Some(function)
    }

    /// Ends the call of the native function in slot `func`, which returned, with the values that it
    /// pushed from slot `first` on as its results, as [`Vm::end_native`] does, and returns whether
    /// it did: not when the function set a hook, and only as [`Vm::place_quickly`] does.
    #[inline(never)]
    fn end_quickly(
        &mut self,
        frame: &mut Frame,
        func: usize,
        first: usize,
        wanted: Option<u8>,
        results: Results,
    ) -> bool {
        if self.hook.mask != 0 {
            return false;
        }
        let pushed = self.stack.len().saturating_sub(first);
        match results {
            Results::Placed => self.place_quickly(func, first, pushed, wanted, frame.extent),
            Results::Returned => self.leave_quickly(frame, first, pushed),
        }
    }

    /// Runs instructions of `frame`, whose code is `body`, within the `left` units of the budget,
    /// from which it takes what they cost, until one is a call or a return, or needs more than the
    /// loop has.
    #[inline(always)]
    fn run_frame(
        &mut self,
        frame: &mut Frame,
        body: &Body,
        left: &mut i64,
        dropped: &mut Result<(), Error>,
    ) -> Exit {
        let len = signed(body.words.len());
        let spare = *left - len + signed(frame.pc);
        if !body.decodes || spare < 0 {
            return Exit::Careful;
        }
        let mut run = Run {
            words: &body.words,
            constants: &body.constants,
            registers: Registers::new(self.stack.in_use(), frame.base),
            heap: &mut self.heap,
            closure: frame.closure,
            thread: self.running,
            pc: frame.pc,
            spare,
            dropped,
            finished: false,
        };
        let exit = loop {
            let Some(&word) = run.words.get(run.pc) else {
                break Exit::Careful;
            };
            run.pc += 1;
            let w = Word(word);
            let goes_on = match w.opcode() {
                MOVE => run.copy(w.a(), run.get(w.b())),
                LOADI => run.put(w.a(), Value::Integer(i64::from(w.signed_bx()))),
                LOADF => run.put(w.a(), Value::Float(f64::from(w.signed_bx()))),
                LOADK => run.copy(w.a(), run.constant(w.bx())),
                LOADFALSE => run.put(w.a(), run.heap.booleans[0]),
                LOADTRUE => run.put(w.a(), run.heap.booleans[1]),
                LOADNIL if w.b() == 1 => run.put(w.a(), Value::Nil),
                LOADSELF => run.copy(w.a(), Value::Function(run.closure)),
                GETUPVAL => run.copy_some(w.a(), run.upvalue(w.b())),
                SETUPVAL => run.set_upvalue(w),
                GETTABUP => run.read(w.a(), run.upvalue(w.b()), run.constant(w.c())),
                GETTABLE => run.read(w.a(), Some(run.get(w.b())), run.get(w.c())),
                GETI => {
                    let index = Value::Integer(i64::from(w.signed_c()));
                    run.read(w.a(), Some(run.get(w.b())), index)
                }
                GETFIELD => run.read(w.a(), Some(run.get(w.b())), run.constant(w.c())),
                SETTABUP => run.write(run.upvalue(w.a()), run.constant(w.b()), run.get(w.c())),
                SETTABLE => run.write(Some(run.get(w.a())), run.get(w.b()), run.get(w.c())),
                SETI => {
                    let index = Value::Integer(w.signed_b());
                    run.write(Some(run.get(w.a())), index, run.get(w.c()))
                }
                SETFIELD => run.write(Some(run.get(w.a())), run.constant(w.b()), run.get(w.c())),
                METHOD => run.method(w),
                ADD => run.binary(Arithmetic::Add, w),
                SUB => run.binary(Arithmetic::Subtract, w),
                MUL => run.binary(Arithmetic::Multiply, w),
                MOD => run.binary(Arithmetic::Modulo, w),
                DIV => run.binary(Arithmetic::Divide, w),
                ADDK => run.binary_constant(Arithmetic::Add, w),
                SUBK => run.binary_constant(Arithmetic::Subtract, w),
                MULK => run.binary_constant(Arithmetic::Multiply, w),
                MODK => run.binary_constant(Arithmetic::Modulo, w),
                DIVK => run.binary_constant(Arithmetic::Divide, w),
                ADDI => run.add_integer(w),
                JMP => run.go(run.pc, w.offset()),
                LT => run.test(w, less(run.get(w.a()), run.get(w.b()))),
                LE => run.test(w, less_equal(run.get(w.a()), run.get(w.b()))),
                EQ => run.test(w, equal(run.get(w.a()), run.get(w.b()))),
                EQK => run.test(w, equal(run.get(w.a()), run.constant(w.b()))),
                EQI => run.test_integer(w, |integer, own| integer == own),
                LTI => run.test_integer(w, |integer, own| integer < own),
                LEI => run.test_integer(w, |integer, own| integer <= own),
                GTI => run.test_integer(w, |integer, own| integer > own),
                GEI => run.test_integer(w, |integer, own| integer >= own),
                TEST => run.test(w, truth(run.get(w.a()))),
                FORLOOP => run.for_loop(w),
                FORPREP => run.prepare_loop(w),
                TFORCALL => run.next_element(w),
                TFORLOOP => run.generic_loop(w),
                NEWTABLE => run.new_table(w),
                CALL => break Exit::Call(word),
                TAILCALL => break Exit::TailCall(word),
                RETURN | RETURN0 | RETURN1 => break Exit::Return(word),
                _ => false,
            };
            if !goes_on {
                break if run.finished {
                    Exit::Done
                } else {
                    Exit::Slow(word)
                };
            }
        };
        frame.pc = run.pc;
        *left = run.spare + len - signed(run.pc);
        exit
    }
}

#[cfg(test)]
mod tests {
    use std::iter;
    use std::ops::Range;

    use lunite_bytecode::{Constant, I24, Instruction, Prototype, UpvalueDesc};
    use lunite_testkit::{Config, Source};

    use super::super::debug::Hook;
    use super::*;
    use crate::table::Table;
    use crate::{Arenas, CollectorParam, Limits, NativeFunction, OnLimit, Resumed};

    // A generated function keeps a kind of value in each of its registers, so that few of its
    // instructions fail. Its parameters come first: numbers, tables, lists, and functions.

    /// The registers that hold numbers.
    const NUMBERS: Range<u8> = 0..4;
    /// The registers that hold tables.
    const TABLES: Range<u8> = 4..6;
    /// The registers that hold lists and tuples.
    const LISTS: Range<u8> = 6..8;
    /// The registers that hold functions.
    const FUNCTIONS: Range<u8> = 8..10;
    /// The registers that calls use, and that hold values of any kind.
    const OTHERS: Range<u8> = 10..16;
    /// The first register of each loop.
    const LOOP: u8 = 16;
    /// The registers of a generated function.
    const REGISTERS: u8 = 22;

    /// The registers of each upvalue's kind. The first upvalue holds the globals.
    const UPVALUES: [Range<u8>; 4] = [TABLES, NUMBERS, FUNCTIONS, LISTS];

    /// The choices that make up a generated function.
    struct Draw<'a> {
        source: &'a mut Source,
        /// The instructions so far. A jump holds the number of statements that it skips until
        /// [`Draw::finish`] gives it their instructions.
        code: Vec<Instruction>,
        /// The position of each statement's first instruction.
        starts: Vec<usize>,
        /// Whether the function has children to make closures of.
        is_main: bool,
        /// How many times it takes a register of the kind that an instruction needs for each time
        /// that it takes any register.
        tame: u8,
    }

    impl Draw<'_> {
        /// Chooses a number below `bound`.
        fn below(&mut self, bound: u8) -> u8 {
            u8::try_from(self.source.below(u64::from(bound))).unwrap()
        }

        /// Chooses one of the registers `kind`, or now and then any register.
        fn one_of(&mut self, kind: Range<u8>) -> u8 {
            let kind = if self.below(self.tame + 1) == self.tame {
                0..REGISTERS
            } else {
                kind
            };
            kind.start + self.below(kind.end - kind.start)
        }

        /// Chooses any register.
        fn any(&mut self) -> u8 {
            self.below(REGISTERS)
        }

        /// Chooses a string of [`constants`] for a field's name.
        fn name(&mut self) -> u8 {
            self.below(5)
        }

        /// Chooses a number of [`constants`].
        fn numeral(&mut self) -> u8 {
            5 + self.below(4)
        }

        /// Chooses an integer from -2 to 4.
        fn small(&mut self) -> i8 {
            i8::try_from(self.below(7)).unwrap() - 2
        }

        /// Adds an instruction that moves or loads a value.
        fn add_move(&mut self) {
            let (number, other) = (self.one_of(NUMBERS), self.one_of(OTHERS));
            let (any, value) = (self.any(), i16::from(self.small()));
            let upvalue = self.below(4);
            let [kind, src] = [(); 2].map(|()| self.one_of(UPVALUES[usize::from(upvalue)].clone()));
            let instruction = match self.below(14) {
                0 | 1 => Instruction::Move {
                    dst: other,
                    src: any,
                },
                2 => Instruction::Move {
                    dst: number,
                    src: self.one_of(NUMBERS),
                },
                3 => Instruction::Move {
                    dst: self.one_of(TABLES),
                    src: self.one_of(TABLES),
                },
                4 => Instruction::LoadI { dst: number, value },
                5 => Instruction::LoadF { dst: number, value },
                6 => Instruction::LoadK {
                    dst: other,
                    constant: u16::from(self.below(10)),
                },
                7 => Instruction::LoadFalse { dst: other },
                8 => Instruction::LoadTrue { dst: other },
                9 => Instruction::LoadNil {
                    first: other,
                    count: 1 + any % 2,
                },
                10 => Instruction::LoadSelf { dst: other },
                11 | 12 => Instruction::GetUpval { dst: kind, upvalue },
                _ => Instruction::SetUpval { src, upvalue },
            };
            self.code.push(instruction);
        }

        /// Adds an instruction that reads or writes an element or a field, or makes a table.
        fn add_access(&mut self) {
            let (table, list) = (self.one_of(TABLES), self.one_of(LISTS));
            let (number, other, any) = (self.one_of(NUMBERS), self.one_of(OTHERS), self.any());
            let (key, index) = (self.name(), self.small());
            let instruction = match self.below(20) {
                0 | 1 => Instruction::GetTable {
                    dst: other,
                    table,
                    key: number,
                },
                2 => Instruction::GetTable {
                    dst: other,
                    table,
                    key: any,
                },
                3 => Instruction::GetTable {
                    dst: other,
                    table: list,
                    key: number,
                },
                4 => Instruction::GetI {
                    dst: other,
                    table,
                    index,
                },
                5 | 6 => Instruction::GetI {
                    dst: other,
                    table: list,
                    index: index.min(2),
                },
                7 | 8 => Instruction::GetField {
                    dst: other,
                    table,
                    key,
                },
                9 => Instruction::GetTabUp {
                    dst: other,
                    upvalue: 0,
                    key,
                },
                10 => Instruction::SetTable {
                    table,
                    key: number,
                    src: any,
                },
                11 => Instruction::SetTable {
                    table,
                    key: any,
                    src: list,
                },
                12 => Instruction::SetI {
                    table,
                    index,
                    src: any,
                },
                13 => Instruction::SetI {
                    table: list,
                    index: index.min(2),
                    src: any,
                },
                14 | 15 => Instruction::SetField {
                    table,
                    key,
                    src: any,
                },
                16 => Instruction::SetTabUp {
                    upvalue: 0,
                    key,
                    src: any,
                },
                17 => Instruction::Method {
                    dst: other,
                    object: table,
                    key,
                },
                _ => Instruction::NewTable {
                    dst: table,
                    array: any % 3,
                    hash: number % 3,
                },
            };
            self.code.push(instruction);
        }

        /// Adds an operator.
        fn add_operator(&mut self) {
            let [dst, lhs, rhs] = [(); 3].map(|()| self.one_of(NUMBERS));
            let (constant, value, src) = (self.numeral(), self.small(), self.one_of(LISTS));
            let instruction = match self.below(24) {
                0..=3 => Instruction::Add { dst, lhs, rhs },
                4..=6 => Instruction::Sub { dst, lhs, rhs },
                7 | 8 => Instruction::Mul { dst, lhs, rhs },
                9 => Instruction::Mod { dst, lhs, rhs },
                10 => Instruction::Div { dst, lhs, rhs },
                11 => Instruction::IDiv { dst, lhs, rhs },
                12 | 13 => Instruction::AddK { dst, lhs, constant },
                14 => Instruction::SubK { dst, lhs, constant },
                15 => Instruction::MulK { dst, lhs, constant },
                16 => Instruction::ModK { dst, lhs, constant },
                17 => Instruction::DivK { dst, lhs, constant },
                18 | 19 => Instruction::Len { dst, src },
                _ => Instruction::AddI { dst, lhs, value },
            };
            self.code.push(instruction);
        }

        /// Adds a test, and mostly the jump that it decides, which the compiler always adds.
        fn add_test(&mut self) {
            let [lhs, rhs] = [(); 2].map(|()| self.one_of(NUMBERS));
            let (any, other, list) = (self.any(), self.any(), self.one_of(LISTS));
            let (value, constant, jump_if) = (self.small(), self.below(10), self.below(2) == 1);
            let instruction = match self.below(16) {
                0 | 1 => Instruction::Lt { lhs, rhs, jump_if },
                2 | 3 => Instruction::Le { lhs, rhs, jump_if },
                4 => Instruction::Eq {
                    lhs: any,
                    rhs: other,
                    jump_if,
                },
                5 => Instruction::EqK {
                    lhs: any,
                    constant,
                    jump_if,
                },
                6 => Instruction::EqI {
                    lhs,
                    value,
                    jump_if,
                },
                7 => Instruction::LtI {
                    lhs,
                    value,
                    jump_if,
                },
                8 => Instruction::LeI {
                    lhs,
                    value,
                    jump_if,
                },
                9 => Instruction::GtI {
                    lhs,
                    value,
                    jump_if,
                },
                10 => Instruction::GeI {
                    lhs,
                    value,
                    jump_if,
                },
                11 => Instruction::In {
                    lhs: any,
                    rhs: list,
                    jump_if,
                },
                12 => Instruction::Not {
                    dst: self.one_of(OTHERS),
                    src: any,
                },
                _ => Instruction::Test { src: any, jump_if },
            };
            self.code.push(instruction);
            if self.below(16) != 0 {
                self.add_jump();
            }
        }

        /// Adds a jump over up to 3 statements ahead, or one time in eight back.
        fn add_jump(&mut self) {
            let distance = i32::from(self.below(4));
            let back = self.below(8) == 7;
            let offset = I24::new(if back { -distance } else { distance }).unwrap();
            self.code.push(Instruction::Jmp { offset });
        }

        /// Adds a call or a tail call, with the moves of its function and up to three arguments, or
        /// an instruction that ends the function, or that makes or closes an upvalue.
        fn add_call(&mut self) {
            let func = OTHERS.start + self.below(3);
            let src = self.one_of(FUNCTIONS);
            match self.below(16) {
                0 => self.code.push(Instruction::Return0),
                1 => self.code.push(Instruction::Return1 { src }),
                2 => self.code.push(Instruction::Close { first: func }),
                3 | 4 if self.is_main => {
                    let child = u16::from(self.below(2));
                    self.code.push(Instruction::Closure { dst: src, child });
                }
                choice => {
                    let count = self.below(4);
                    self.code.push(Instruction::Move { dst: func, src });
                    for dst in func + 1..=func + count {
                        let kind = if self.below(6) == 5 { TABLES } else { NUMBERS };
                        let src = self.one_of(kind);
                        self.code.push(Instruction::Move { dst, src });
                    }
                    // One time in eight, the call takes every value up to the top of the stack.
                    let args = if self.below(8) == 7 { 0 } else { count + 1 };
                    let results = self.below(4);
                    // The main function makes few tail calls, because each ends it.
                    let tails = if self.is_main { 5 } else { 8 };
                    self.code.push(if choice <= tails {
                        Instruction::TailCall { func, args }
                    } else {
                        Instruction::Call {
                            func,
                            args,
                            results,
                        }
                    });
                }
            }
        }

        /// Adds a numeric `for` loop, or a generic one over a list or with a function, with up to
        /// five statements in it.
        fn add_loop(&mut self) {
            self.starts.push(self.code.len());
            let (base, numeric) = (LOOP, self.below(2) == 0);
            let values: [i16; 3] = if numeric {
                [
                    self.small().into(),
                    5,
                    [1, 2, -1, 1][usize::from(self.below(4))],
                ]
            } else {
                [0; 3]
            };
            for (dst, value) in (base..).zip(values) {
                self.code.push(Instruction::LoadI { dst, value });
            }
            if !numeric {
                let kind = if self.below(4) == 0 { FUNCTIONS } else { LISTS };
                let src = self.one_of(kind);
                self.code.extend([
                    Instruction::Move { dst: base, src },
                    Instruction::LoadNil {
                        first: base + 1,
                        count: 3,
                    },
                ]);
            }
            let start = self.code.len();
            self.code.push(Instruction::Return0);
            for _ in 0..self.below(6) {
                self.add_simple();
            }
            let skip = u16::try_from(self.code.len() - start - 1).unwrap();
            if numeric {
                self.code[start] = Instruction::ForPrep { base, skip };
                self.code.push(Instruction::ForLoop {
                    base,
                    back: skip + 1,
                });
            } else {
                let results = 1 + self.below(8) / 7;
                self.code[start] = Instruction::TForPrep { base, skip };
                self.code.extend([
                    Instruction::TForCall { base, results },
                    Instruction::TForLoop {
                        base,
                        back: skip + 2,
                    },
                ]);
            }
        }

        /// Adds a statement that isn't a loop.
        fn add_simple(&mut self) {
            self.starts.push(self.code.len());
            match self.below(16) {
                0..=3 => self.add_move(),
                4..=7 => self.add_access(),
                8..=10 => self.add_operator(),
                11 | 12 => self.add_test(),
                13 => self.add_jump(),
                _ => self.add_call(),
            }
        }

        /// Returns the choices of a function without instructions yet, which takes any register more
        /// often in one function of four.
        fn new(source: &mut Source, is_main: bool) -> Draw<'_> {
            let tame = if source.below(4) == 3 { 10 } else { 100 };
            Draw {
                source,
                code: Vec::new(),
                starts: Vec::new(),
                is_main,
                tame,
            }
        }

        /// Chooses the code of the main function, whose parameters get values of each kind, and which
        /// first makes closures of none, one, or both of its children, and then gives its upvalues
        /// values of their kinds, so that the children may call the first one. It returns all its
        /// registers at its end.
        fn main(source: &mut Source) -> Vec<u32> {
            let mut draw = Self::new(source, true);
            let closures = draw.below(4);
            for child in [0, 1]
                .into_iter()
                .filter(|child| closures >> child & 1 == 1)
            {
                let (dst, child) = (FUNCTIONS.start + child, u16::from(child));
                draw.code.push(Instruction::Closure { dst, child });
            }
            for (upvalue, kind) in (0..).zip(UPVALUES).skip(1) {
                let src = kind.start;
                draw.code.push(Instruction::SetUpval { src, upvalue });
            }
            draw.finish(REGISTERS + 1)
        }

        /// Chooses the code of a child of the main function, which gets `params` numbers, and whose
        /// first instructions put values of their kinds in the registers after those. It returns
        /// up to three of its registers at its end, or, where there is none, what was called last.
        ///
        /// One child in four makes its tables, so that a tail call frees them, which the quick loop
        /// leaves to the general code.
        fn child(source: &mut Source, params: u8) -> Vec<u32> {
            let mut draw = Self::new(source, false);
            let makes_tables = draw.below(4) == 3;
            for dst in params..OTHERS.start {
                let value = i16::from(dst);
                draw.code.push(match dst {
                    0..4 => Instruction::LoadI { dst, value },
                    4 | 5 if !makes_tables => Instruction::GetUpval { dst, upvalue: 0 },
                    4 | 5 => Instruction::NewTable {
                        dst,
                        array: 2,
                        hash: 1,
                    },
                    6 | 7 => Instruction::GetUpval { dst, upvalue: 3 },
                    8 => Instruction::LoadSelf { dst },
                    _ => Instruction::GetUpval { dst, upvalue: 2 },
                });
            }
            let values = draw.below(4);
            draw.finish(values)
        }

        /// Adds statements until a choice ends them, and the return of the first `values` - 1
        /// registers, and returns the code.
        fn finish(mut self, values: u8) -> Vec<u32> {
            let draw = &mut self;
            while draw.below(32) != 0 {
                match draw.below(8) {
                    7 => draw.add_loop(),
                    _ => draw.add_simple(),
                }
            }
            draw.starts.push(draw.code.len());
            draw.code.push(Instruction::Return { first: 0, values });
            let last = i32::try_from(self.starts.len()).unwrap() - 1;
            let position = |at: usize| i32::try_from(at).unwrap();
            (1..)
                .zip(self.code)
                .map(|(next, instruction)| match instruction {
                    Instruction::Jmp { offset } => {
                        let statement = self.starts.partition_point(|&start| start < next);
                        let target = (position(statement) + offset.get()).clamp(0, last);
                        let target = self.starts[usize::try_from(target).unwrap()];
                        Instruction::Jmp {
                            offset: I24::new(position(target) - position(next)).unwrap(),
                        }
                    }
                    other => other,
                })
                .map(Instruction::encode)
                .collect()
        }
    }

    /// Returns the constants of every generated function: five strings, four numbers, and `nil`.
    fn constants() -> Vec<Constant> {
        let text = |text: &str| Constant::String(Box::from(text.as_bytes()));
        vec![
            text("a"),
            text("b"),
            text("call"),
            text("missing"),
            text("a string of more than the 40 bytes of a short one"),
            Constant::Integer(1),
            Constant::Integer(3),
            Constant::Float(0.5),
            Constant::Float(-3.0),
            Constant::Nil,
        ]
    }

    /// Returns a function with `code`, whose upvalues as a child are the globals, and a number, a
    /// function, and a list of its parent.
    fn prototype(code: &[u32], params: u8, is_vararg: bool, children: Vec<Prototype>) -> Prototype {
        let mut function = Prototype::default();
        function.code = code.to_vec();
        function.constants = constants();
        function.params = params;
        function.is_vararg = is_vararg;
        function.max_registers = REGISTERS;
        function.upvalues = vec![
            UpvalueDesc::Upvalue(0),
            UpvalueDesc::Register(1),
            UpvalueDesc::Register(9),
            UpvalueDesc::Register(6),
        ];
        function.children = children;
        function
    }

    /// The script whose results are the values that a program starts with: numbers, tables, lists and
    /// tuples, functions, and the rest.
    const SCRIPT: &[u8] = b"
        local userdata, set, thread, closed, partly, setmeta, echo, pair, nothing, fail, protect,
            cycle, plain, step = ...
        local base = {10, 20, 30, a = 1, b = 'two', call = plain}
        local heir = setmeta({b = 4}, {__index = base})
        local distant = setmeta({}, {__index = setmeta({}, {__index = heir})})
        local methods = {a = echo, b = 5, call = function(self) return self end}
        setmeta(userdata, {__index = methods})
        setmeta('', {__index = methods})
        local computed = setmeta({a = base}, {
            __index = function(t, k) return k end, __newindex = function(t, k, v) base.a = v end,
            __add = function(a, b) return 7 end, __eq = function(a, b) return true end,
            __sub = pair, __mul = echo, __div = echo, __mod = pair, __idiv = pair,
            __lt = function(a, b) return a end, __le = pair, __call = echo, __len = nothing,
            __bool = function(t) return false end, __contains = function(t, v) return v end,
        })
        local weak = setmeta({[base] = 1, a = heir, b = {}}, {__mode = 'kv'})
        local finalized = setmeta({}, {__gc = function(t) base.b = t end})
        local counter = 0
        local function count() nonlocal counter counter = counter + 1 return counter end
        local function vary(...) return ... end
        local function store(v, t) t.a = v return v end
        local function capture(v) return function() nonlocal v v = [v] return v end end
        local odd
        local function even(n) if n < 1 then return n end return odd(n - 1) end
        odd = function(n) if n < 1 then return n end return even(n - 1) end
        closed[0], closed[1], closed[2] = 10, 20, 30
        closed.a, closed.b, closed.call = 1, 'two', plain
        partly[0], partly.a, partly.b, partly.call = 10, 1, 'two', plain
        return 0, 1, 3, -1, 9223372036854775807, 0.5, 2.0, -0.0, 1e308 * 10, 2,
            base, heir, distant, {}, computed, weak, finalized, {1, 2, a = {}}, closed, partly,
            [1, 'two', base], [3, 4, 5], [base, heir, weak], (1, 'two', computed),
            count, vary, store, capture, capture(base), even, echo, pair, nothing, cycle, plain,
            step, setmeta, fail, protect, nil, false, true, thread, 'call', userdata, set, '', [],
            'a string of more than the 40 bytes of a short one'";

    /// The positions of each kind of value in the list that [`values`] returns.
    const KINDS: [Range<usize>; 4] = [0..10, 10..20, 20..24, 24..39];

    /// The number of values in that list.
    const VALUES: usize = 49;

    /// Returns the values of [`SCRIPT`], of each of which the caller has a reference. No script may
    /// change its table `closed`, but for the `b`, or the `a` and the `call` of its table `partly`.
    fn values(vm: &mut Vm) -> Vec<Value> {
        let natives: [NativeFunction; 9] = [
            set_metatable,
            echo,
            pair,
            nothing,
            fail,
            protect,
            cycle,
            plain,
            step,
        ];
        let heap = &mut vm.heap;
        let natives = natives.map(|native| heap.create_native(native).unwrap());
        let userdata = heap.create_userdata(Rc::new(()), 1).unwrap();
        let set = heap.sets.insert(Table::default(), &mut heap.meter).unwrap();
        heap.set_add(set, Value::Integer(3)).unwrap();
        let thread = heap.create_thread(natives[1]).unwrap();
        let [closed, partly] = [3, 1].map(|elements| heap.new_table(elements, 3).unwrap());
        let tables = [closed, partly].map(Value::Table);
        let arguments: Vec<Value> = [userdata, Value::Set(set), thread]
            .into_iter()
            .chain(tables)
            .chain(natives)
            .collect();
        let script = vm.load_text(SCRIPT, b"=values", None).unwrap();
        let values = vm.call(script, &arguments).unwrap();
        let heap = &mut vm.heap;
        for value in arguments.into_iter().chain([script]) {
            heap.release(value).unwrap();
        }
        heap.make_read_only(closed, "closed", &["b"]).unwrap();
        for name in [&b"a"[..], b"call"] {
            let name = heap.create_string(name).unwrap();
            heap.make_entry_read_only(partly, name, "partly").unwrap();
            heap.release(name).unwrap();
        }
        values
    }

    /// Gives its first argument its second, a table, as its metatable, and returns the first.
    fn set_metatable(call: &mut NativeCall<'_>) -> Result<(), Error> {
        match *call.arguments() {
            [object, Value::Table(metatable), ..] => call
                .heap()
                .set_metatable(object, Some(metatable))
                .and_then(|()| call.heap().increment(object))
                .and_then(|()| call.push(object)),
            _ => Err(Error::InvalidCode),
        }
    }

    /// Returns its arguments.
    fn echo(call: &mut NativeCall<'_>) -> Result<(), Error> {
        let arguments = call.arguments().to_vec();
        arguments.into_iter().try_for_each(|value| {
            let counted = call.heap().increment(value);
            counted.and_then(|()| call.push(value))
        })
    }

    /// Calls its first argument, and drops the error that the call raises.
    fn catch(call: &mut NativeCall<'_>) -> Result<(), Error> {
        let function = call.arguments().first().copied().unwrap_or(Value::Nil);
        call.call(function, &[]).map(drop).or(Ok(()))
    }

    /// Returns two integers.
    fn pair(call: &mut NativeCall<'_>) -> Result<(), Error> {
        call.push(Value::Integer(8))
            .and_then(|()| call.push(Value::Integer(9)))
    }

    /// Returns nothing.
    fn nothing(_: &mut NativeCall<'_>) -> Result<(), Error> {
        Ok(())
    }

    /// Raises its first argument, or `nil`, as an error.
    fn fail(call: &mut NativeCall<'_>) -> Result<(), Error> {
        let value = call.arguments().first().copied().unwrap_or(Value::Nil);
        call.heap().increment(value).and(Err(Error::Value(value)))
    }

    /// Calls its first argument with the others in a protected call, as `pcall` does.
    fn protect(call: &mut NativeCall<'_>) -> Result<(), Error> {
        call.protected_call_of_arguments(None)
    }

    /// Returns a new table that holds itself, so that only a loop collection frees it.
    fn cycle(call: &mut NativeCall<'_>) -> Result<(), Error> {
        call.heap().new_table(0, 0).and_then(|table| {
            let itself = Value::Table(table);
            let held = call.heap().table_set(table, Value::Integer(5), itself);
            held.and_then(|()| call.push(itself))
        })
    }

    /// Calls its first argument with the others in a plain call, and returns the results.
    fn plain(call: &mut NativeCall<'_>) -> Result<(), Error> {
        let arguments = call.arguments().to_vec();
        let (&function, arguments) = arguments.split_first().unwrap_or((&Value::Nil, &[]));
        call.call(function, arguments)
            .and_then(|results| results.into_iter().try_for_each(|value| call.push(value)))
    }

    /// Returns the integer after its second argument, up to 3, and then `nil`: an iterator.
    fn step(call: &mut NativeCall<'_>) -> Result<(), Error> {
        let next = call
            .arguments()
            .get(1)
            .copied()
            .map_or(0, |control| match control {
                Value::Integer(control) => control.wrapping_add(1),
                _ => 0,
            });
        call.push(if next > 3 {
            Value::Nil
        } else {
            Value::Integer(next)
        })
    }

    /// How a test runs a function, and the limits of its call.
    #[derive(Clone, Copy, Debug)]
    struct Terms {
        /// The instructions and work units that the call may take, or each resume of it.
        instructions: u64,
        /// The bytes that the state may take on top of those it takes when the call starts.
        memory: u64,
        /// Whether the function runs as a task, which pauses where its instructions run out.
        task: bool,
    }

    impl Terms {
        /// Sets the limits of the call in `heap`.
        fn limit(&self, heap: &mut Heap) {
            let limits = Limits::none().instructions(self.instructions);
            heap.set_limits(limits.memory(heap.bytes() + self.memory));
        }

        /// Calls `function` in `vm` with `hook`, and returns the result of the call and the text of
        /// the whole state after it. The references to the function and its arguments go with the
        /// call.
        fn run(&self, mut vm: Vm, function: Value, arguments: &[Value], hook: Hook) -> String {
            let ran = if self.task {
                self.resume(&mut vm, function, arguments, hook)
            } else {
                self.limit(&mut vm.heap);
                vm.heap.start_budget();
                for &value in iter::once(&function).chain(arguments) {
                    vm.stack.push(value, &mut vm.heap).unwrap();
                }
                vm.hook = hook;
                let ran = vm
                    .run(0, arguments.len(), Kind::Host)
                    .or_else(|error| vm.unwind(0, 0).and(Err(error)));
                vm.hook = Hook::default();
                format!("{ran:?}")
            };
            format!("{ran}, {vm:?}")
        }

        /// Runs `function` as a coroutine with `hook` that is resumed up to five times, and returns
        /// the text of what each resume gave, and of the whole state after each.
        fn resume(&self, vm: &mut Vm, function: Value, arguments: &[Value], hook: Hook) -> String {
            let coroutine = vm.heap.create_thread(function).unwrap();
            self.limit(&mut vm.heap);
            let mut text = String::new();
            let mut arguments = arguments;
            let mut resumes = 0;
            while let (Value::Thread(thread), 0..5) = (coroutine, resumes) {
                vm.heap.threads.get_mut(thread).unwrap().state.hook = hook;
                let ran = vm.resume_coroutine(thread, arguments, OnLimit::Pause);
                vm.heap.threads.get_mut(thread).unwrap().state.hook = Hook::default();
                text.push_str(&format!("{ran:?}, {vm:?}, "));
                if !matches!(ran, Ok(Resumed::Paused)) {
                    break;
                }
                arguments = &[];
                resumes += 1;
            }
            text
        }
    }

    /// A program of a function and its two children, with what it runs on.
    #[derive(Clone, Debug)]
    struct Program {
        main: Vec<u32>,
        /// The parameters of each child, whether it is a vararg function, and its code.
        children: [(u8, bool, Vec<u32>); 2],
        /// The positions in the list that [`values`] returns of what the parameters get.
        arguments: Vec<usize>,
        /// How the program runs.
        terms: Terms,
        /// The percent of its bytes that a state allocates before it runs a loop collection.
        pause: u32,
        /// Whether only the program refers to the values it starts with.
        owned: bool,
        /// Whether values of every type have metamethods for most operators, so that few fail.
        lenient: bool,
    }

    impl Program {
        /// Chooses a program.
        fn choose(source: &mut Source) -> Self {
            // One time in 16, a parameter gets a value of any kind.
            let arguments = [0, 0, 0, 0, 1, 1, 2, 2, 3, 3].map(|kind: usize| {
                let kind = if source.below(16) == 15 {
                    0..VALUES
                } else {
                    KINDS[kind].clone()
                };
                let choices = u64::try_from(kind.len()).unwrap();
                kind.start + usize::try_from(source.below(choices)).unwrap()
            });
            Self {
                main: Draw::main(source),
                children: [(); 2].map(|()| {
                    let params = u8::try_from(source.below(5)).unwrap();
                    (params, source.below(4) == 3, Draw::child(source, params))
                }),
                arguments: arguments.to_vec(),
                terms: Terms {
                    instructions: 1_000 - source.below(1_000),
                    memory: 1 << (20 - source.below(13)),
                    task: source.below(4) == 3,
                },
                pause: [200, 5, 1][usize::try_from(source.below(3)).unwrap()],
                owned: source.below(2) == 1,
                lenient: source.below(4) == 3,
            }
        }

        /// Returns a new state, the program's main function, and the arguments of its call, each
        /// with a reference of the caller's.
        fn load(&self) -> (Vm, Value, Vec<Value>) {
            let mut vm = Vm::with_seed(0).unwrap();
            let values = values(&mut vm);
            let children = self.children.iter().map(|(params, is_vararg, code)| {
                // A child's code has no closures to make.
                prototype(code, *params, *is_vararg, Vec::new())
            });
            let main = prototype(&self.main, OTHERS.start, false, children.collect());
            let main = vm.load(main).unwrap();
            let heap = &mut vm.heap;
            if self.lenient {
                let metamethods = heap.metatable(values[KINDS[1].start + 4]).unwrap();
                let function = values[KINDS[3].start];
                for value in [
                    Value::Nil,
                    Value::Boolean(true),
                    Value::Integer(0),
                    function,
                ] {
                    heap.set_metatable(value, metamethods).unwrap();
                }
            }
            let arguments: Vec<Value> = self.arguments.iter().map(|&at| values[at]).collect();
            for &value in &arguments {
                heap.increment(value).unwrap();
            }
            if self.owned {
                for value in values {
                    heap.release(value).unwrap();
                }
            }
            heap.restart_schedule();
            heap.set_collector_param(CollectorParam::Pause, self.pause);
            heap.record_collections();
            (vm, main, arguments)
        }

        /// Runs the program in a new state with `hook`, and returns the result of its call and the
        /// text of the whole state after it.
        fn run(&self, hook: Hook) -> String {
            let (vm, main, arguments) = self.load();
            self.terms.run(vm, main, &arguments, hook)
        }
    }

    /// The hook of no events that the main thread's hook leaves a coroutine when it has each event.
    /// It never runs, and the general code runs every instruction while it is set.
    const NEVER: Hook = Hook::inherited(u8::MAX, i64::MAX);

    #[test]
    fn a_word_has_the_operands_of_the_instruction_that_it_encodes() {
        let word = |instruction: Instruction| Word(instruction.encode());
        let add = word(Instruction::Add {
            dst: 1,
            lhs: 200,
            rhs: 255,
        });
        assert_eq!(add.opcode(), ADD);
        assert_eq!((add.a(), add.b(), add.c()), (1, 200, 255));
        assert_eq!((add.byte_b(), add.byte_c()), (200, 255));
        let store = word(Instruction::SetI {
            table: 2,
            index: -7,
            src: 3,
        });
        assert_eq!((store.a(), store.signed_b(), store.c()), (2, -7, 3));
        let read = word(Instruction::GetI {
            dst: 4,
            table: 5,
            index: -128,
        });
        assert_eq!((read.a(), read.b(), read.signed_c()), (4, 5, -128));
        for jump_if in [false, true] {
            let test = word(Instruction::EqI {
                lhs: 6,
                value: 127,
                jump_if,
            });
            let operands = (test.a(), test.signed_b(), test.jump_if());
            assert_eq!(operands, (6, 127, jump_if));
        }
        let constant = word(Instruction::LoadK {
            dst: 7,
            constant: 65_534,
        });
        assert_eq!((constant.a(), constant.bx()), (7, 65_534));
        assert_eq!(constant.unsigned_bx(), 65_534);
        let integer = word(Instruction::LoadI {
            dst: 8,
            value: -32_768,
        });
        assert_eq!((integer.a(), integer.signed_bx()), (8, -32_768));
        for offset in [-8_388_608, -1, 0, 8_388_607] {
            let jump = word(Instruction::Jmp {
                offset: I24::new(offset).unwrap(),
            });
            assert_eq!(jump.offset(), offset);
        }
    }

    #[test]
    fn a_program_runs_in_the_quick_loop_as_it_does_in_the_general_code() {
        Config::default()
            .with_cases(600)
            .assert(Program::choose, |program| {
                let quick = program.run(Hook::default());
                let general = program.run(NEVER);
                let mut parts = quick.split(", ").zip(general.split(", "));
                assert_eq!(parts.find(|(quick, general)| quick != general), None);
                quick == general
            });
    }

    #[test]
    fn a_script_runs_in_the_quick_loop_as_it_does_in_the_general_code() {
        for (source, expected) in [
            // A function that returns to itself goes on with the code at hand.
            (
                "local function fib(n)
                     if n < 2 then return n end
                     return fib(n - 1) + fib(n - 2)
                 end
                 return fib(10)",
                55,
            ),
            // The loop's register holds the last reference to each object, so the next element drops
            // it, and its finalizer has to run before the next instruction.
            (
                "local setmeta = ...
                 local runs, position = 0, 0
                 local meta = {__gc = function() nonlocal runs runs = runs + 1 end}
                 local list = [setmeta({}, meta), setmeta({}, meta), 3]
                 for object in list do
                     list[position] = nil
                     position = position + 1
                 end
                 return runs * 10 + position",
                23,
            ),
            // The registers of a method's call hold the last reference to an object, first that of
            // the function and then that of its argument, and its finalizer runs before the call.
            (
                "local setmeta = ...
                 local log = setmeta({}, {}).nothing or 0
                 local function note(digit) nonlocal log log = log * 10 + digit end
                 local meta = {__gc = function() note(1) end}
                 local object = {note = function() note(2) end}
                 if setmeta({}, meta) == nil then note(3) end
                 object:note()
                 if object.note == setmeta({}, meta) then note(3) end
                 object:note()
                 return log",
                1212,
            ),
            // A loop over a list gives its second variable `nil`, where its register held a number.
            (
                "local sum = 0
                 do local a, b, c, d, e, f = 1, 2, 3, 4, 5, 6 end
                 for value, other in [10, 20] do
                     if other == nil then sum = sum + value end
                 end
                 return sum",
                30,
            ),
            // A parameter without an argument is `nil`, whatever the register after the last
            // argument held.
            (
                "local function show(a) if a == nil then return 5 end return a end
                 local function call(...) do local a, b, c = 1, 2, 3 end local x = show(...) return x end
                 local function tail(...) do local a, b, c = 1, 2, 3 end return show(...) end
                 local function none() do local a, b, c = 1, 2, 3 end return show() end
                 return call() + tail() + none() + call(6) + tail(7)",
                28,
            ),
            // A tail call closes the cell of a local whose register it takes over. The general code
            // makes the first, which records the functions as candidates of the loop collector.
            (
                "local function run(f) return f() end
                 local function make(n) return run(function() return n end) end
                 local sum = 0
                 for i = 0, 4 do sum = sum + make(i) end
                 return sum",
                6,
            ),
            // A return closes a variable in the first register of its function.
            (
                "local setmeta = ...
                 local closed = 0
                 local function close() nonlocal closed closed = closed + 1 end
                 local object = setmeta({}, {__close = close})
                 local function open() local value <close> = object return 3 end
                 return open() + closed * 10",
                13,
            ),
            // The functions that an error left are gone once a native function has dropped it.
            (
                "local _, catch = ...
                 local function fail() local x = nil + 1 end
                 local function outer() fail() return 1 end
                 local function call() catch(outer) return 5 end
                 local function tail() return catch(outer) end
                 tail()
                 return call() + 1",
                6,
            ),
        ] {
            let states = [Hook::default(), NEVER].map(|hook| {
                let mut vm = Vm::with_seed(0).unwrap();
                let setmeta = vm.heap.create_native(set_metatable).unwrap();
                let catch = vm.heap.create_native(catch).unwrap();
                let chunk = vm.load_text(source.as_bytes(), b"=script", None).unwrap();
                vm.hook = hook;
                assert_eq!(
                    vm.call(chunk, &[setmeta, catch]),
                    Ok(vec![Value::Integer(expected)])
                );
                vm.hook = Hook::default();
                format!("{vm:?}")
            });
            assert_eq!(states[0], states[1], "{source}");
        }
    }

    #[test]
    fn a_script_stops_in_the_quick_loop_where_it_does_in_the_general_code_under_any_limit() {
        // Each script comes with its result and the work units that it counts.
        for (source, expected, work) in [
            // A field or a method that a table inherits counts a unit for each `__index` on the way,
            // and one for each link that the lookups follow.
            (
                "local setmeta = ...
                 local object = {x = 1, get = function(self) return self.x end}
                 for i = 0, 5 do object = setmeta({}, {__index = object}) end
                 local function get() return object:get() end
                 return object.x + get() + get()",
                3,
                29,
            ),
            // A store counts twice the links that it follows to a field, or to the end of a chain
            // without it. The names here share a place under this hash seed, and the second store
            // adds `y` in that of `a`.
            (
                "local object = {a = 0, m = 0, n = 0, v = 0, x = 0}
                 local function store(value) object.m = value end
                 local function add(value) object.y = value end
                 store(1)
                 object.a = nil
                 add(2)
                 return object.m + object.y",
                3,
                37,
            ),
            // A tail call counts a unit for each four arguments, which it moves. The function may
            // take all of them, fewer, or any number, and may run longer than its caller would.
            (
                "local function first(a, b, c, d) return a end
                 local function pass(a, b, c, d) return first(b, c, d, a) end
                 local function one(a) if a > 1 then return 2 end return a end
                 local function over(a) return one(a, {}) end
                 local function rest(a, ...) local b = a + 1 local c = b + 1 return c - 2 end
                 local function up(a) return rest(a) end
                 local function down(n) if n < 1 then return n end return down(n - 1) end
                 local sum = 0
                 while sum < 12 do
                     sum = sum + first(1, 2, 3, 4) + pass(1, 2, 3, 4) + over(1) + up(1) + down(1)
                 end
                 return sum",
                15,
                3,
            ),
            // Only `{0}` allocates in the loop here, and only a loop collection frees it. The two
            // objects of `visit` have finalizers, which count a unit each, and run once it returns.
            (
                "local setmeta = ...
                 local runs = 0
                 local meta = {__gc = function() nonlocal runs runs = runs + 1 end}
                 local function visit()
                     for value in [setmeta({}, meta), setmeta({}, meta)] do local last = value end
                 end
                 for i = 0, 3 do
                     local itself = {0}
                     itself[0] = itself
                 end
                 visit()
                 return runs",
                2,
                2,
            ),
            // Each table takes the register that held the last reference to a short string. The
            // string leaves the table of short strings then, which counts a unit for each link to
            // it, as making the string does.
            (
                "local count = 0
                 for i = 0, 30 do
                     do local text = f'{i}x' end
                     local taken = {}
                     count = count + 1
                 end
                 return count",
                30,
                50,
            ),
        ] {
            let start = || {
                let mut vm = Vm::with_seed(0).unwrap();
                let setmeta = vm.heap.create_native(set_metatable).unwrap();
                let chunk = vm.load_text(source.as_bytes(), b"=script", None).unwrap();
                (vm, chunk, setmeta)
            };
            let (mut vm, chunk, setmeta) = start();
            let used = |heap: &Heap| {
                let allocated = heap.meter.allocated();
                [heap.instructions(), heap.work_units(), allocated]
            };
            let before = used(&vm.heap);
            assert_eq!(
                vm.call(chunk, &[setmeta]),
                Ok(vec![Value::Integer(expected)])
            );
            let [count, units, bytes] = [0, 1, 2].map(|n| used(&vm.heap)[n] - before[n]);
            assert_eq!(units, work, "{source}");
            let units = count + units;
            let run = |terms: Terms, hook| {
                let (vm, chunk, setmeta) = start();
                terms.run(vm, chunk, &[setmeta], hook)
            };
            let enough = Terms {
                instructions: units,
                memory: bytes,
                task: false,
            };
            assert!(run(enough, NEVER).starts_with("Ok("), "{source}");
            let budgets = (0..=units).flat_map(|instructions| {
                [false, true].map(|task| Terms {
                    instructions,
                    task,
                    ..enough
                })
            });
            // The stack takes some room for the function and its argument before the call starts.
            let memories = (256..=bytes)
                .step_by(16)
                .map(|memory| Terms { memory, ..enough });
            for terms in budgets.chain(memories) {
                let quick = run(terms, Hook::default());
                assert!(quick == run(terms, NEVER), "{terms:?}: {source}");
                let stops = terms.instructions < units && !terms.task;
                assert!(!stops || quick.starts_with("Err("), "{terms:?}: {source}");
            }
        }
    }
}
