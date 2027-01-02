//! The context of runtime errors: the chunk and line an instruction raised an error at, the span
//! of the expression at fault, and the variable or metamethod its message names, such as
//! `(global 'x')`, found as PUC-Rio Lua 5.5.1's `ldebug.c` finds them, by a symbolic execution of
//! the function's bytecode. It is a module of its own because it reads code as data, apart from
//! running it, and only when an error is raised.
//!
//! PUC-Rio's `getobjname` finds the instruction that last set a register before the running one,
//! skipping any set inside a jump that may not have run, and names the register by that
//! instruction: a local the debug information names, an upvalue, a string constant, or a field,
//! a global, or a method read with a constant key. Lunite's instructions follow PUC-Rio Lua
//! 5.5.1's closely enough that the same rules give the same names; the instructions Lunite
//! adds, such as `UNASSIGN` and `NEWLIST`, set registers as PUC-Rio's of the same form do.
//!
//! A name may be as long as a source, so finding one gives where it is, a [`Name`], and copies
//! nothing. Its text is copied once, when the memory limit has room for it (ADR-0109).

use lunite_bytecode::Instruction;

use super::interpreter::extra_operand;
use super::metamethods::is_number;
use super::{Frame, Kind, Vm};
use crate::error::{Lossy, Position, RuntimeError, Variable, VariableKind};
use crate::function::Proto;
use crate::meta::Event;
use crate::meter;
use crate::number;
use crate::work::{byte_units, code_units};
use crate::{Error, Handle, Heap, Value};

/// The name of the upvalue or local that holds a chunk's globals.
const ENV: &[u8] = b"_ENV";

/// Where the bytes of a name are: in the prototype that a handle names, or in the VM's own code.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Place {
    /// The name of the local variable with this index in the prototype's debug information.
    Local(Handle, usize),
    /// The name of the prototype's upvalue with this index.
    Upvalue(Handle, usize),
    /// The name of the prototype's running closure.
    Running(Handle),
    /// The prototype's constant with this index.
    Constant(Handle, usize),
    /// A name that the VM gives.
    Own(&'static [u8]),
}

/// A variable or a metamethod that a message or a traceback names: what it is, and where its name
/// is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Name {
    /// What the name is.
    pub(super) kind: VariableKind,
    place: Place,
}

impl Name {
    /// Returns a name of kind `kind` that the VM gives, `name`.
    pub(super) const fn own(kind: VariableKind, name: &'static [u8]) -> Self {
        Self {
            kind,
            place: Place::Own(name),
        }
    }

    /// Returns the name of the local variable with the index `index` in the debug information of
    /// the prototype `proto`.
    pub(super) const fn local(proto: Handle, index: usize) -> Self {
        Self {
            kind: VariableKind::Local,
            place: Place::Local(proto, index),
        }
    }

    /// Returns the name of upvalue `index` of the prototype `proto`.
    pub(super) const fn upvalue(proto: Handle, index: usize) -> Self {
        Self {
            kind: VariableKind::Upvalue,
            place: Place::Upvalue(proto, index),
        }
    }

    /// Returns the string constant `index` of the prototype `proto` as a name.
    pub(super) const fn constant(proto: Handle, index: usize) -> Self {
        Self {
            kind: VariableKind::Constant,
            place: Place::Constant(proto, index),
        }
    }

    /// Returns the name's bytes, or `?` when the debug information has none, or for a constant that
    /// isn't a string.
    pub(super) fn bytes(self, heap: &Heap) -> &[u8] {
        let proto = |handle| heap.prototypes.get(handle).ok();
        let bytes = match self.place {
            Place::Local(handle, index) => proto(handle)
                .and_then(|proto| proto.debug.locals.get(index))
                .map(|local| local.name.as_bytes()),
            Place::Upvalue(handle, index) => proto(handle)
                .and_then(|proto| proto.debug.upvalue_names.get(index))
                .map(|name| name.as_bytes()),
            Place::Running(handle) => proto(handle)
                .and_then(|proto| proto.debug.running_name.as_ref())
                .map(|name| name.as_bytes()),
            Place::Constant(handle, index) => proto(handle)
                .and_then(|proto| proto.body.constants.get(index))
                .and_then(|&constant| heap.bytes_of(constant)),
            Place::Own(name) => Some(name),
        };
        bytes.unwrap_or(b"?")
    }
}

/// One function's code and the heap its constants are in, read to name a register. Each search
/// through the code or its locals counts its work, since a script can catch errors in a loop
/// (ADR-0107).
pub(super) struct Code<'a> {
    heap: &'a Heap,
    handle: Handle,
    pub(super) proto: &'a Proto,
}

impl<'a> Code<'a> {
    /// Returns the code of the prototype `handle` in `heap`, or `None` when it names no live one.
    fn new(heap: &'a Heap, handle: Handle) -> Option<Self> {
        heap.prototypes.get(handle).ok().map(|proto| Self {
            heap,
            handle,
            proto,
        })
    }

    /// Returns the instruction at `pc`, or `None` past the code or for a word that decodes to none.
    pub(super) fn at(&self, pc: usize) -> Option<Instruction> {
        self.proto
            .body
            .words
            .get(pc)
            .and_then(|&word| Instruction::decode(word).ok())
    }

    /// Returns the name of the local variable that `register` holds at `pc`, as PUC-Rio's
    /// `luaF_getlocalname` finds it.
    fn local(&self, register: usize, pc: usize) -> Option<Name> {
        let pc = u32::try_from(pc).unwrap_or(u32::MAX);
        let locals = &self.proto.debug.locals;
        self.heap.work.add(code_units(locals.len()));
        locals
            .iter()
            .position(|local| {
                usize::from(local.register) == register && local.start <= pc && pc < local.end
            })
            .map(|index| Name::local(self.handle, index))
    }

    /// Returns the name of the upvalue `index`.
    fn upvalue(&self, index: u8) -> Name {
        Name::upvalue(self.handle, usize::from(index))
    }

    /// Returns the constant `index` as a name when it is a string, as PUC-Rio's `kname` does.
    fn constant(&self, index: usize) -> Option<Name> {
        self.proto
            .body
            .constants
            .get(index)
            .filter(|constant| matches!(constant, Value::String(_)))
            .map(|_| Name::constant(self.handle, index))
    }

    /// Returns the name of kind `kind` that a key that is the constant `index` gives: its string,
    /// or `?`.
    fn key(&self, kind: VariableKind, index: u8) -> Name {
        Name {
            kind,
            ..Name::constant(self.handle, usize::from(index))
        }
    }

    /// Returns whether `name` is `_ENV`, the name of what holds a chunk's globals.
    fn is_env(&self, name: Name) -> bool {
        name.bytes(self.heap) == ENV
    }

    /// Returns the index of the last instruction before `last` that sets `register`, as PUC-Rio's
    /// `findsetreg` finds it, or `None` when none does or when the one that does is inside a jump
    /// that may not have run.
    fn setter(&self, last: usize, register: u8) -> Option<usize> {
        self.heap.work.add(code_units(last));
        let mut found = None;
        let mut target = 0;
        for pc in 0..last {
            let changes = self.at(pc).is_some_and(|instruction| match instruction {
                Instruction::Jmp { offset } => {
                    let destination = isize::try_from(offset.get())
                        .ok()
                        .and_then(|offset| (pc + 1).checked_add_signed(offset))
                        .filter(|&destination| destination <= last);
                    target = target.max(destination.unwrap_or(0));
                    false
                }
                instruction => changes(instruction, register),
            });
            if changes {
                found = (pc >= target).then_some(pc);
            }
        }
        found
    }

    /// Returns whether no instruction after `from` and before `to` may set `register`, so that it
    /// holds at `to` what it held after `from`.
    pub(super) fn kept(&self, from: usize, to: usize, register: u8) -> bool {
        self.heap.work.add(code_units(to.saturating_sub(from)));
        !(from + 1..to).any(|pc| {
            self.at(pc)
                .is_some_and(|instruction| changes(instruction, register))
        })
    }

    /// Names `register` at `pc` as PUC-Rio's `basicgetobjname` does: a local, or what the
    /// instruction that set it read, following moves down to lower registers. Returns the name, if
    /// any; the index of the instruction that set the register last, which [`Code::object`] reads
    /// when no name was found; and the index of the first it met, whose span an error about the
    /// register's value takes, or `None` for a local that `pc` reads in place (ADR-0056).
    fn basic(&self, pc: usize, register: u8) -> Found {
        let (mut pc, mut register, mut first) = (pc, register, None);
        loop {
            if let Some(name) = self.local(usize::from(register), pc) {
                return (Some(name), None, first);
            }
            let Some(setter) = self.setter(pc, register) else {
                return (None, None, first);
            };
            first = first.or(Some(setter));
            let named = match self.at(setter) {
                Some(Instruction::Move { dst, src }) if src < dst => {
                    (pc, register) = (setter, src);
                    continue;
                }
                Some(Instruction::GetUpval { upvalue, .. }) => Some(self.upvalue(upvalue)),
                // The running closure is the upvalue PUC-Rio's local function has for its name.
                Some(Instruction::LoadSelf { .. }) => {
                    self.proto.debug.running_name.as_ref().map(|_| Name {
                        kind: VariableKind::Upvalue,
                        place: Place::Running(self.handle),
                    })
                }
                Some(Instruction::LoadK { constant, .. }) => self.constant(usize::from(constant)),
                Some(Instruction::LoadKx { .. }) => self
                    .at(setter + 1)
                    .and_then(extra_operand)
                    .and_then(|index| self.constant(index)),
                _ => None,
            };
            return (named, Some(setter), first);
        }
    }

    /// Returns the index of the table access that [`Code::object`] names `register` at `last` by,
    /// if it names it by one.
    pub(super) fn access(&self, last: usize, register: u8) -> Option<usize> {
        let (named, setter, _) = self.basic(last, register);
        setter.filter(|_| named.is_none())
    }

    /// Names `register` at the instruction `last` as PUC-Rio's `getobjname` does: as
    /// [`Code::basic`] names it, or by the table access that set it. With the name comes the index
    /// of the instruction whose span an error about the register's value takes, as
    /// [`Code::basic`] finds it.
    fn object(&self, last: usize, register: u8) -> (Option<Name>, Option<usize>) {
        let (named, setter, first) = self.basic(last, register);
        if named.is_some() {
            return (named, first);
        }
        let named = setter.and_then(|setter| self.read(setter));
        (named, first)
    }

    /// Names the value that the table access at `setter` read, if it is one.
    fn read(&self, setter: usize) -> Option<Name> {
        self.at(setter).and_then(|instruction| match instruction {
            Instruction::GetTabUp { upvalue, key, .. } => {
                let kind = if self.is_env(self.upvalue(upvalue)) {
                    VariableKind::Global
                } else {
                    VariableKind::Field
                };
                Some(self.key(kind, key))
            }
            Instruction::GetTable { table, key, .. } => {
                let key = self.basic(setter, key).0;
                let kind = self.environment(setter, table);
                Some(
                    key.filter(|key| key.kind == VariableKind::Constant)
                        .map_or(Name::own(kind, b"?"), |key| Name { kind, ..key }),
                )
            }
            Instruction::GetI { .. } => Some(Name::own(VariableKind::Field, b"integer index")),
            Instruction::GetField { table, key, .. } => {
                Some(self.key(self.environment(setter, table), key))
            }
            Instruction::Method { key, .. } => Some(self.key(VariableKind::Method, key)),
            _ => None,
        })
    }

    /// Returns whether a table read at `pc` from `register` reads a global, because the register
    /// holds the local or the upvalue `_ENV`, or a field, as PUC-Rio's `isEnv` decides.
    fn environment(&self, pc: usize, register: u8) -> VariableKind {
        match self.basic(pc, register).0 {
            Some(
                name @ Name {
                    kind: VariableKind::Local | VariableKind::Upvalue,
                    ..
                },
            ) if self.is_env(name) => VariableKind::Global,
            _ => VariableKind::Field,
        }
    }
}

/// Returns the metamethod of `event` as a message names it: by the event without `__`, such as
/// `(metamethod 'index')`.
fn metamethod(event: Event) -> Name {
    Name::own(VariableKind::Metamethod, &event.key()[2..])
}

/// Returns whether `instruction` may set `register`: one of the registers that `LOADNIL`,
/// `UNASSIGN`, a call, or `TFORCALL` sets, or the one [`sets`] gives for any other.
fn changes(instruction: Instruction, register: u8) -> bool {
    match instruction {
        Instruction::LoadNil { first, count } | Instruction::Unassign { first, count } => {
            first <= register && u16::from(register) < u16::from(first) + u16::from(count)
        }
        Instruction::TForCall { base, .. } => u16::from(register) >= u16::from(base) + 2,
        Instruction::Call { func, .. } | Instruction::TailCall { func, .. } => register >= func,
        instruction => sets(instruction) == Some(register),
    }
}

/// Returns the register an instruction sets, for the instructions that PUC-Rio Lua 5.5.1's
/// `opmodes` mark as setting `A`, and Lunite's own of the same form. `LOADNIL`, `UNASSIGN`,
/// the calls, and `TFORCALL`, which set several, are [`Code::setter`]'s.
const fn sets(instruction: Instruction) -> Option<u8> {
    match instruction {
        Instruction::Move { dst, .. }
        | Instruction::LoadI { dst, .. }
        | Instruction::LoadF { dst, .. }
        | Instruction::LoadK { dst, .. }
        | Instruction::LoadKx { dst }
        | Instruction::LoadFalse { dst }
        | Instruction::LFalseSkip { dst }
        | Instruction::LoadTrue { dst }
        | Instruction::GetUpval { dst, .. }
        | Instruction::LoadSelf { dst }
        | Instruction::GetTabUp { dst, .. }
        | Instruction::GetTable { dst, .. }
        | Instruction::GetI { dst, .. }
        | Instruction::GetField { dst, .. }
        | Instruction::Method { dst, .. }
        | Instruction::NewTable { dst, .. }
        | Instruction::NewList { dst, .. }
        | Instruction::Add { dst, .. }
        | Instruction::Sub { dst, .. }
        | Instruction::Mul { dst, .. }
        | Instruction::Mod { dst, .. }
        | Instruction::Pow { dst, .. }
        | Instruction::Div { dst, .. }
        | Instruction::IDiv { dst, .. }
        | Instruction::BAnd { dst, .. }
        | Instruction::BOr { dst, .. }
        | Instruction::BXor { dst, .. }
        | Instruction::Shl { dst, .. }
        | Instruction::Shr { dst, .. }
        | Instruction::AddK { dst, .. }
        | Instruction::SubK { dst, .. }
        | Instruction::MulK { dst, .. }
        | Instruction::ModK { dst, .. }
        | Instruction::PowK { dst, .. }
        | Instruction::DivK { dst, .. }
        | Instruction::IDivK { dst, .. }
        | Instruction::BAndK { dst, .. }
        | Instruction::BOrK { dst, .. }
        | Instruction::BXorK { dst, .. }
        | Instruction::ShlK { dst, .. }
        | Instruction::ShrK { dst, .. }
        | Instruction::AddI { dst, .. }
        | Instruction::Unm { dst, .. }
        | Instruction::Plus { dst, .. }
        | Instruction::BNot { dst, .. }
        | Instruction::Not { dst, .. }
        | Instruction::Len { dst, .. }
        | Instruction::Repr { dst, .. }
        | Instruction::Format { dst, .. }
        | Instruction::TestSet { dst, .. }
        | Instruction::Vararg { dst, .. }
        | Instruction::VarargTab { dst, .. }
        | Instruction::VarargPack { dst }
        | Instruction::Closure { dst, .. } => Some(dst),
        Instruction::Tuple { list: dst }
        | Instruction::Join { first: dst, .. }
        | Instruction::ForPrep { base: dst, .. }
        | Instruction::ForLoop { base: dst, .. }
        | Instruction::TForLoop { base: dst, .. } => Some(dst),
        Instruction::LoadNil { .. }
        | Instruction::Unassign { .. }
        | Instruction::CheckAssigned { .. }
        | Instruction::CheckGlobal { .. }
        | Instruction::SetUpval { .. }
        | Instruction::SetTabUp { .. }
        | Instruction::SetTable { .. }
        | Instruction::SetI { .. }
        | Instruction::SetField { .. }
        | Instruction::SetList { .. }
        | Instruction::Append { .. }
        | Instruction::Jmp { .. }
        | Instruction::Eq { .. }
        | Instruction::Lt { .. }
        | Instruction::Le { .. }
        | Instruction::EqK { .. }
        | Instruction::EqI { .. }
        | Instruction::LtI { .. }
        | Instruction::LeI { .. }
        | Instruction::GtI { .. }
        | Instruction::GeI { .. }
        | Instruction::In { .. }
        | Instruction::Is { .. }
        | Instruction::Test { .. }
        | Instruction::Call { .. }
        | Instruction::TailCall { .. }
        | Instruction::Return { .. }
        | Instruction::Return0
        | Instruction::Return1 { .. }
        | Instruction::TForPrep { .. }
        | Instruction::TForCall { .. }
        | Instruction::Close { .. }
        | Instruction::Tbc { .. }
        | Instruction::Extra { .. } => None,
    }
}

/// Returns the event of the metamethod an instruction calls, without `__`, as PUC-Rio Lua 5.5.1's
/// `funcnamefromcode` names it in a call error, and Lunite's `contains` for `in` and `bool` for
/// the tests of truth. A comparison of collections that calls an element's metamethod is named by
/// its instruction's event too.
const fn event(instruction: Instruction) -> Option<Event> {
    match instruction {
        Instruction::Method { .. }
        | Instruction::GetTabUp { .. }
        | Instruction::GetTable { .. }
        | Instruction::GetI { .. }
        | Instruction::GetField { .. } => Some(Event::Index),
        Instruction::SetTabUp { .. }
        | Instruction::SetTable { .. }
        | Instruction::SetI { .. }
        | Instruction::SetField { .. } => Some(Event::NewIndex),
        Instruction::Add { .. } | Instruction::AddK { .. } | Instruction::AddI { .. } => {
            Some(Event::Add)
        }
        Instruction::Sub { .. } | Instruction::SubK { .. } => Some(Event::Sub),
        Instruction::Mul { .. } | Instruction::MulK { .. } => Some(Event::Mul),
        Instruction::Mod { .. } | Instruction::ModK { .. } => Some(Event::Mod),
        Instruction::Pow { .. } | Instruction::PowK { .. } => Some(Event::Pow),
        Instruction::Div { .. } | Instruction::DivK { .. } => Some(Event::Div),
        Instruction::IDiv { .. } | Instruction::IDivK { .. } => Some(Event::IDiv),
        Instruction::BAnd { .. } | Instruction::BAndK { .. } => Some(Event::BAnd),
        Instruction::BOr { .. } | Instruction::BOrK { .. } => Some(Event::BOr),
        Instruction::BXor { .. } | Instruction::BXorK { .. } => Some(Event::BXor),
        Instruction::Shl { .. } | Instruction::ShlK { .. } => Some(Event::Shl),
        Instruction::Shr { .. } | Instruction::ShrK { .. } => Some(Event::Shr),
        Instruction::Unm { .. } => Some(Event::Unm),
        Instruction::BNot { .. } => Some(Event::BNot),
        Instruction::Len { .. } => Some(Event::Len),
        Instruction::Eq { .. } => Some(Event::Eq),
        Instruction::Lt { .. } | Instruction::LtI { .. } | Instruction::GtI { .. } => {
            Some(Event::Lt)
        }
        Instruction::Le { .. } | Instruction::LeI { .. } | Instruction::GeI { .. } => {
            Some(Event::Le)
        }
        Instruction::Close { .. }
        | Instruction::Return { .. }
        | Instruction::Return0
        | Instruction::Return1 { .. } => Some(Event::Close),
        Instruction::In { .. } => Some(Event::Contains),
        Instruction::Not { .. } | Instruction::Test { .. } | Instruction::TestSet { .. } => {
            Some(Event::Bool)
        }
        _ => None,
    }
}

/// The iterator that a generic `for` calls.
const FOR_ITERATOR: Name = Name::own(VariableKind::ForIterator, b"for iterator");

/// The registers of a binary operator's operands, `None` for a constant or an immediate, and their
/// values.
type Operands = ([Option<u8>; 2], [Value; 2]);

/// The variable or metamethod a runtime error's message names, if any; the register of the value
/// at fault, if the instruction read it from one; and the instruction whose span the error takes,
/// if another instruction set that register.
type Named = (Option<Name>, Option<u8>, Option<usize>);

/// What [`Code::basic`] finds for a register: its name, the instruction that set it last, and the
/// one that set it first.
type Found = (Option<Name>, Option<usize>, Option<usize>);

impl Vm {
    /// Returns the name that the instruction `frame` runs, a Lua function's, gives the function it
    /// calls, as PUC-Rio Lua 5.5.1's `funcnamefromcode` finds it: the variable a call or a tail
    /// call reads the function from, `for iterator` for `TFORCALL`, or a metamethod's event for an
    /// instruction that calls one. A frame of no function gives none. It counts the work of the
    /// name's bytes, since a script's names may be of any length.
    pub(super) fn called_as(&self, frame: &Frame) -> Option<Name> {
        let pc = frame.pc.saturating_sub(1);
        Code::new(&self.heap, frame.proto)
            .and_then(|code| {
                code.at(pc).and_then(|instruction| match instruction {
                    Instruction::Call { func, .. } | Instruction::TailCall { func, .. } => {
                        code.object(pc, func).0
                    }
                    Instruction::TForCall { .. } => Some(FOR_ITERATOR),
                    other => event(other).map(metamethod),
                })
            })
            .inspect(|name| {
                self.heap
                    .work
                    .add(byte_units(Lossy(name.bytes(&self.heap)).len()));
            })
    }

    /// Returns the variable that `name` names, with a copy of its name.
    ///
    /// # Errors
    ///
    /// Returns [`Error::MemoryLimit`] or [`Error::OutOfMemory`] when there is no room for the copy
    /// of a long name.
    pub(super) fn variable(&mut self, name: Name) -> Result<Variable, Error> {
        self.name_text(name).map(|text| Variable {
            kind: name.kind,
            name: text,
        })
    }

    /// Returns a copy of the text of `name`.
    ///
    /// # Errors
    ///
    /// Returns [`Error::MemoryLimit`] or [`Error::OutOfMemory`] when there is no room for the copy
    /// of a long name.
    pub(super) fn name_text(&mut self, name: Name) -> Result<Box<str>, Error> {
        let len = Lossy(name.bytes(&self.heap)).len();
        self.heap
            .make_room_in_parts(meter::charge(len, 1))
            .map(|()| Lossy(name.bytes(&self.heap)).copy())
    }

    /// Returns the name of the local variable that `register` holds at the running instruction of
    /// `frame`, or `?` when the debug information names none, as PUC-Rio's `luaG_findlocal` does.
    pub(super) fn local_name(&self, frame: &Frame, register: usize) -> Name {
        Code::new(&self.heap, frame.proto)
            .and_then(|code| code.local(register, frame.pc.saturating_sub(1)))
            .unwrap_or(Name::own(VariableKind::Local, b"?"))
    }

    /// Returns `error` with the context PUC-Rio Lua 5.5.1's message gives it, when the running
    /// instruction of `frame`, a Lua function's, raised it: wrapped in [`Error::Runtime`] with the
    /// chunk, line, and span of the instruction and the variable or metamethod its message names
    /// (ADR-0051). An error a native function returned, an error value, an error with its context
    /// already, `Error::OutOfMemory`, and an internal error stay as they are, as does any error
    /// when no Lua function runs.
    ///
    /// The span is the span of the instruction that set the register the message names, when one
    /// did, and else the running instruction's (ADR-0056). An error that leaves the script, which
    /// no protected call catches and no coroutine or finalizer runs, also gets its hint, if one
    /// applies, read from the frame while it still holds every value.
    ///
    /// When there is no room for a copy of a long name, the error of that takes its place.
    pub(super) fn describe(&mut self, frame: &Frame, error: Error) -> Error {
        if frame.kind == Kind::Base || !error.is_bare() {
            return error;
        }
        // The running instruction is the one before the next.
        let pc = frame.pc.saturating_sub(1);
        let (name, register, at) = Code::new(&self.heap, frame.proto)
            .and_then(|code| {
                code.at(pc)
                    .map(|instruction| self.named(frame, &code, pc, instruction, &error))
            })
            .unwrap_or_default();
        let variable = match name.map(|name| self.variable(name)).transpose() {
            Ok(variable) => variable,
            Err(refused) => return refused,
        };
        // An error that names no value, or a local read in place, points at the running
        // instruction.
        let at = at.filter(|_| variable.is_some()).unwrap_or(pc);
        let leaves = self.error_leaves_script();
        let (position, hint) = Code::new(&self.heap, frame.proto).map_or((None, None), |code| {
            let debug = &code.proto.debug;
            // The chunk's name, which may be its whole source, counts its work (ADR-0107).
            let chunk = &debug.name.bytes;
            self.heap.work.add(byte_units(chunk.len()));
            let position = Position::shared(chunk, debug.lines.get(pc).copied())
                .with_span(debug.spans.get(at).copied());
            let hint = leaves
                .then(|| self.hint(frame, &code, pc, register, &error, variable.as_ref()))
                .flatten();
            (Some(position), hint)
        });
        let mut runtime = RuntimeError::new(error, position, variable);
        runtime.hint = hint;
        Error::Runtime(Box::new(runtime))
    }

    /// Returns whether an error raised now would leave the script, so that only the host sees it:
    /// no protected call, finalizer, or coroutine of the script catches it, as on the main thread,
    /// or in a task's coroutine, whose error the host gets (ADR-0056).
    pub(super) fn error_leaves_script(&self) -> bool {
        self.running.is_none_or(|thread| self.is_task(thread))
            && self.protections.is_empty()
            && !self.heap.finalizing
    }

    /// Returns the variable or metamethod that the message of `error`, which `instruction` at
    /// `pc` raised, names, as PUC-Rio's `varinfo` and `luaG_callerror` find it: the value at
    /// fault, when it is in a register or an upvalue, or the function a call couldn't call. With
    /// it comes the register of the value at fault, when the instruction read it from one.
    fn named(
        &self,
        frame: &Frame,
        code: &Code<'_>,
        pc: usize,
        instruction: Instruction,
        error: &Error,
    ) -> Named {
        // The event is looked up for every error, though only a call error names it.
        let event = event(instruction);
        match (error, instruction) {
            (
                Error::NotCallable(_),
                Instruction::Call { func, .. } | Instruction::TailCall { func, .. },
            ) => {
                let (named, at) = code.object(pc, func);
                (named, Some(func), at)
            }
            (Error::NotCallable(_), Instruction::TForCall { .. }) => {
                (Some(FOR_ITERATOR), None, None)
            }
            (Error::NotCallable(_), _) => (event.map(metamethod), None, None),
            (
                Error::NotIndexable(_),
                Instruction::GetTabUp { upvalue, .. } | Instruction::SetTabUp { upvalue, .. },
            ) => (
                self.operand_fault.then(|| code.upvalue(upvalue)),
                None,
                None,
            ),
            (
                Error::NotIndexable(_),
                Instruction::GetTable { table, .. }
                | Instruction::GetI { table, .. }
                | Instruction::GetField { table, .. }
                | Instruction::Method { object: table, .. }
                | Instruction::SetTable { table, .. }
                | Instruction::SetI { table, .. }
                | Instruction::SetField { table, .. },
            ) => {
                let (named, at) = if self.operand_fault {
                    code.object(pc, table)
                } else {
                    (None, None)
                };
                (named, Some(table), at)
            }
            // A message about a list's index names no variable, but its hint reads the list.
            (
                Error::IndexOutOfRange(_),
                Instruction::GetTable { table, .. }
                | Instruction::GetI { table, .. }
                | Instruction::SetTable { table, .. }
                | Instruction::SetI { table, .. },
            ) => (None, Some(table), None),
            (Error::Length(_), Instruction::Len { src, .. }) => {
                let (named, at) = code.object(pc, src);
                (named, Some(src), at)
            }
            (Error::Membership(_), Instruction::In { rhs, .. }) => {
                let (named, at) = code.object(pc, rhs);
                (named, Some(rhs), at)
            }
            (Error::Format(_), Instruction::Format { value, .. }) => {
                let (named, at) = code.object(pc, value);
                (named, Some(value), at)
            }
            (
                Error::Arithmetic(_)
                | Error::Bitwise(_)
                | Error::NoIntegerRepresentation
                | Error::BitwiseOnFloat,
                instruction,
            ) => {
                let register = self
                    .operands(frame, instruction)
                    .and_then(|(registers, values)| culprit(error, registers, values));
                let (named, at) =
                    register.map_or((None, None), |register| code.object(pc, register));
                (named, register, at)
            }
            _ => (None, None, None),
        }
    }

    /// Returns the operands of an arithmetic or bitwise instruction, or of a unary one, which
    /// passes its operand twice, as PUC-Rio does.
    fn operands(&self, frame: &Frame, instruction: Instruction) -> Option<Operands> {
        let register = |register: u8| (Some(register), self.register(frame, register));
        let constant = |index: u8| (None, self.constant(frame, usize::from(index)));
        let ((a, x), (b, y)) = match instruction {
            Instruction::Add { lhs, rhs, .. }
            | Instruction::Sub { lhs, rhs, .. }
            | Instruction::Mul { lhs, rhs, .. }
            | Instruction::Mod { lhs, rhs, .. }
            | Instruction::Pow { lhs, rhs, .. }
            | Instruction::Div { lhs, rhs, .. }
            | Instruction::IDiv { lhs, rhs, .. }
            | Instruction::BAnd { lhs, rhs, .. }
            | Instruction::BOr { lhs, rhs, .. }
            | Instruction::BXor { lhs, rhs, .. }
            | Instruction::Shl { lhs, rhs, .. }
            | Instruction::Shr { lhs, rhs, .. } => (register(lhs), register(rhs)),
            Instruction::AddK {
                lhs, constant: k, ..
            }
            | Instruction::SubK {
                lhs, constant: k, ..
            }
            | Instruction::MulK {
                lhs, constant: k, ..
            }
            | Instruction::ModK {
                lhs, constant: k, ..
            }
            | Instruction::PowK {
                lhs, constant: k, ..
            }
            | Instruction::DivK {
                lhs, constant: k, ..
            }
            | Instruction::IDivK {
                lhs, constant: k, ..
            }
            | Instruction::BAndK {
                lhs, constant: k, ..
            }
            | Instruction::BOrK {
                lhs, constant: k, ..
            }
            | Instruction::BXorK {
                lhs, constant: k, ..
            }
            | Instruction::ShlK {
                lhs, constant: k, ..
            }
            | Instruction::ShrK {
                lhs, constant: k, ..
            } => (register(lhs), constant(k)),
            Instruction::AddI { lhs, value, .. } => {
                (register(lhs), (None, Value::Integer(value.into())))
            }
            Instruction::Unm { src, .. }
            | Instruction::Plus { src, .. }
            | Instruction::BNot { src, .. } => (register(src), register(src)),
            _ => return None,
        };
        Some(([a, b], [x, y]))
    }
}

/// Returns the register of the operand that `error`'s message names among `values`: the first
/// that isn't a number, for an arithmetic or bitwise error, as PUC-Rio's `luaG_opinterror` picks
/// it; the first float with no integer equal to it, as `luaG_tointerror` picks it; and for
/// Lunite's error of a bitwise operator on a float with an integer value, the first float.
/// `None` when that operand is a constant or an immediate.
fn culprit(error: &Error, registers: [Option<u8>; 2], values: [Value; 2]) -> Option<u8> {
    let [first, _] = values;
    let first_at_fault = match error {
        Error::NoIntegerRepresentation => number::lacks_integer(first),
        Error::BitwiseOnFloat => matches!(first, Value::Float(_)),
        _ => !is_number(first),
    };
    let [a, b] = registers;
    if first_at_fault { a } else { b }
}

#[cfg(test)]
mod tests {
    use lunite_bytecode::{Instruction, LocalVar, Prototype};

    use super::*;

    #[test]
    fn a_search_through_code_or_locals_counts_a_unit_for_each_16_of_them() {
        let mut heap = Heap::new();
        let mut prototype = Prototype::default();
        // 64 instructions that set register 1, and 32 locals that no instruction is in the scope
        // of.
        prototype.code = vec![Instruction::LoadI { dst: 1, value: 7 }.encode(); 64];
        prototype.debug.locals = vec![
            LocalVar {
                name: "x".into(),
                register: 0,
                start: 0,
                end: 0,
            };
            32
        ];
        let handle = heap.load(prototype).unwrap();
        let code = Code::new(&heap, handle).unwrap();
        let start = heap.work_units();
        assert_eq!(code.local(0, 63), None);
        assert_eq!(heap.work_units() - start, 2);
        assert_eq!(code.setter(64, 0), None);
        assert_eq!(heap.work_units() - start, 2 + 4);
        assert!(code.kept(8, 56, 0));
        assert_eq!(heap.work_units() - start, 2 + 4 + 3);
    }

    #[test]
    fn a_register_is_kept_only_while_no_instruction_may_set_it() {
        let mut heap = Heap::new();
        let mut prototype = Prototype::default();
        prototype.code = [
            Instruction::GetField {
                dst: 1,
                table: 0,
                key: 0,
            },
            Instruction::LoadI { dst: 2, value: 7 },
            Instruction::Move { dst: 0, src: 2 },
            Instruction::Call {
                func: 1,
                args: 2,
                results: 1,
            },
        ]
        .map(Instruction::encode)
        .to_vec();
        let handle = heap.load(prototype).unwrap();
        let code = Code::new(&heap, handle).unwrap();
        // `LOADI` sets register 2 alone, and `MOVE` register 0.
        assert!(code.kept(0, 2, 0));
        assert!(!code.kept(0, 3, 0));
        assert!(code.kept(0, 3, 1));
        // A call sets every register from its function's on.
        assert!(!code.kept(0, 4, 1));
    }
}
