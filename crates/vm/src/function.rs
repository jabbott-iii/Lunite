//! Functions: the prototypes that hold a state's compiled code, the Lua closures and native
//! functions that scripts call, and the cells that hold the locals closures capture. It is a module
//! of its own because these four kinds of object refer to each other, and the heap and the
//! interpreter both build on them.
//!
//! A closure shares its prototype with every other closure of the same function, so the
//! prototype is an object of its own, counted like any other: each closure and each enclosing
//! prototype holds a reference to it. A captured local lives in a cell. While the local's frame
//! runs, the cell is *open* and names the local's stack slot; when the frame returns, or a `CLOSE`
//! leaves the local's block, the cell is *closed* and holds the value itself, so closures made in
//! one call share the local and keep it after the call returns. An open cell names the thread
//! whose stack holds the local, so a closure reads a suspended coroutine's locals too.
//!
//! A native function may hold upvalues of its own, Lua values that it keeps between calls, as a C
//! closure of PUC-Rio Lua 5.5.1 does: `string.gmatch`'s iterator keeps its subject, its pattern,
//! and where its next search starts in them (ADR-0060).

use std::cell::Cell as Place;
use std::fmt;
use std::iter;
use std::num::NonZeroU32;
use std::rc::Rc;
use std::slice;
use std::sync::Arc;

use lunite_bytecode::{
    ByteRange, Constant, DebugInfo, Instruction, LocalVar, Prototype, UpvalueDesc,
};

use crate::meter::charge;
use crate::string::{ENTRY_CHARGE, string_charge};
use crate::vm::NativeCall;
use crate::{Arenas, Error, Handle, Heap, Object, Value};

/// The bytes each word of a prototype's code counts.
const WORD_CHARGE: u64 = 4;

/// The bytes each constant of a prototype counts: a [`Value`].
const CONSTANT_CHARGE: u64 = 16;

/// The bytes each child of a prototype counts: a [`Handle`].
const CHILD_CHARGE: u64 = 8;

/// The bytes each upvalue description of a prototype counts.
const UPVALUE_CHARGE: u64 = 2;

/// The bytes each line of a prototype's debug information counts.
const LINE_CHARGE: u64 = 4;

/// The bytes each span of a prototype's debug information counts.
const SPAN_CHARGE: u64 = 8;

/// The bytes each local variable of a prototype's debug information counts, on top of its name's.
const LOCAL_CHARGE: u64 = 32;

/// The bytes each upvalue name of a prototype's debug information counts, on top of its bytes.
const NAME_CHARGE: u64 = 16;

/// The bytes each cell of a closure counts: a [`Handle`].
const CELL_CHARGE: u64 = 8;

/// The bytes each upvalue of a native function counts: a [`Value`].
const NATIVE_UPVALUE_CHARGE: u64 = 16;

/// Whom a chunk's functions belong to: a number the host chooses, such as the number of a script
/// crate in the graph that `require` follows. [`Heap::set_owner`] gives it to a chunk's functions,
/// and [`NativeCall::caller_owner`] returns the one of the code that called a native function.
///
/// The VM gives the number no meaning. No script reads or changes it, and no precompiled chunk
/// holds it. It isn't 0, so that a function without an owner needs no more room than one with one.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Owner(pub NonZeroU32);

/// A function's compiled code in a state: a [`Prototype`] whose constants are values in the heap
/// and whose children are prototypes in the heap.
#[derive(Debug)]
pub(crate) struct Proto {
    /// The instructions and the constants, which the interpreter shares while it runs them.
    pub(crate) body: Rc<Body>,
    /// The prototypes of the functions defined in this one, each a counted reference.
    pub(crate) children: Box<[Handle]>,
    /// Where each upvalue of a closure of this prototype comes from.
    pub(crate) upvalues: Box<[UpvalueDesc]>,
    /// The number of fixed parameters.
    pub(crate) params: u8,
    /// Whether the function takes extra arguments with `...`.
    pub(crate) is_vararg: bool,
    /// The number of registers the function's frame needs.
    pub(crate) max_registers: u8,
    /// The names, lines, and spans of the code.
    pub(crate) debug: ProtoDebug,
    /// Whom the function belongs to, if the host said.
    pub(crate) owner: Option<Owner>,
}

/// The debug information of a [`Proto`]: that of a [`DebugInfo`], with the chunk's name in an
/// object of its own, which counts it once for all the prototypes that share it. A loaded prototype
/// never grows, so its lists record no capacity.
#[derive(Debug)]
pub(crate) struct ProtoDebug {
    /// The chunk's name.
    pub(crate) name: Rc<ChunkName>,
    /// The source line of each word of code.
    pub(crate) lines: Box<[u32]>,
    /// The bytes of the source that each word of code comes from.
    pub(crate) spans: Box<[ByteRange]>,
    /// The function's local variables.
    pub(crate) locals: Box<[LocalVar]>,
    /// The name of each upvalue.
    pub(crate) upvalue_names: Box<[Box<str>]>,
    /// The line the function starts on, or 0 for a main chunk.
    pub(crate) line_defined: u32,
    /// The line of the function's `end`, or 0 for a main chunk.
    pub(crate) last_line_defined: u32,
    /// The name of the running closure that `SELF` loads, if the code has a `SELF`.
    pub(crate) running_name: Option<Box<str>>,
}

impl ProtoDebug {
    /// Returns what `debug` holds, with `name` in place of its own copy of the chunk's name.
    fn new(debug: DebugInfo, name: Rc<ChunkName>) -> Self {
        Self {
            name,
            lines: debug.lines.into_boxed_slice(),
            spans: debug.spans.into_boxed_slice(),
            locals: debug.locals.into_boxed_slice(),
            upvalue_names: debug.upvalue_names.into_boxed_slice(),
            line_defined: debug.line_defined,
            last_line_defined: debug.last_line_defined,
            running_name: debug.running_name,
        }
    }

    /// Returns a copy for a prototype outside the heap, which shares the chunk's name.
    pub(crate) fn to_info(&self) -> DebugInfo {
        let mut debug = DebugInfo::default();
        debug.source = Arc::clone(&self.name.bytes);
        debug.lines = self.lines.to_vec();
        debug.spans = self.spans.to_vec();
        debug.locals = self.locals.to_vec();
        debug.upvalue_names = self.upvalue_names.to_vec();
        debug.line_defined = self.line_defined;
        debug.last_line_defined = self.last_line_defined;
        debug.running_name.clone_from(&self.running_name);
        debug
    }
}

/// The name of a chunk, which the chunk's prototypes share. The heap counts its bytes once, from
/// when it holds the first prototype that has the name until it frees the last (ADR-0112: a chunk's
/// name counts once). Each of them may be the last, because a closure keeps its own prototype alive
/// and not the one that its function is defined in.
#[derive(Debug)]
pub(crate) struct ChunkName {
    /// The name, as `load` was given it, such as `@main.lit`. Errors and a host's prototypes share
    /// these bytes too, so how many share them doesn't say how many prototypes have the name.
    pub(crate) bytes: Arc<[u8]>,
    /// The number of prototypes in the heap that have the name, at most `u32::MAX`, as many as an
    /// arena holds.
    holders: Place<u32>,
}

impl ChunkName {
    /// Returns the name `bytes`, which no prototype in the heap has yet.
    fn new(bytes: Arc<[u8]>) -> Rc<Self> {
        Rc::new(Self {
            bytes,
            holders: Place::new(0),
        })
    }

    /// Returns the bytes that the name counts for the next prototype in the heap that has it: 1 for
    /// each of its bytes when that is the first, and else 0.
    fn charge(&self) -> u64 {
        match self.holders.get() {
            0 => charge(self.bytes.len(), 1),
            _ => 0,
        }
    }

    /// Notes that the heap holds one more prototype that has the name.
    fn join(&self) {
        self.holders.set(self.holders.get().saturating_add(1));
    }

    /// Notes that the heap freed a prototype that had the name, and returns the bytes that the name
    /// doesn't count any more: 1 for each of its bytes when that was the last, and else 0.
    pub(crate) fn leave(&self) -> u64 {
        self.holders.set(self.holders.get().saturating_sub(1));
        self.charge()
    }
}

/// What the interpreter reads of a prototype at each instruction: the words of its code, and its
/// constants.
///
/// The interpreter holds the body of the function it runs through an `Rc`, so that it reads the
/// next word without finding the prototype in its arena first, and while it changes the heap. A
/// running function's closure is in a slot of the stack, and holds the prototype, so the constants
/// stay alive for as long as the function runs.
#[derive(Debug, Default)]
pub(crate) struct Body {
    /// The instructions, one word each.
    pub(crate) words: Box<[u32]>,
    /// The constants, each a counted reference that the prototype holds.
    pub(crate) constants: Box<[Value]>,
    /// Whether every word is an instruction. The VM runs a host's code without verifying it, and
    /// reads the operands of a word that may not be one only after decoding it.
    pub(crate) decodes: bool,
}

impl Body {
    /// Returns the body of a prototype with the instructions `words` and the constants `constants`.
    fn new(words: Vec<u32>, constants: Vec<Value>) -> Self {
        Self {
            decodes: words.iter().all(|&word| Instruction::decode(word).is_ok()),
            words: words.into_boxed_slice(),
            constants: constants.into_boxed_slice(),
        }
    }
}

impl Object for Proto {
    /// The slot that holds a prototype, the box of its [`Body`], and the box of its [`ChunkName`]
    /// take 256 bytes together on a 64-bit target, and fewer on a 32-bit one. Its code, constants,
    /// children, upvalue descriptions, and debug information count on top of this.
    const CHARGE: u64 = 256;
}

impl Proto {
    /// Returns the bytes the prototype's parts count, by their lengths: 4 for each word of code, 16
    /// for each constant, 8 for each child, 2 for each upvalue description, and for its debug
    /// information 4 for each line, 8 for each span, 32 and its name's bytes for each local, 16 and
    /// its bytes for each upvalue name, and the bytes of the name of the running closure, whose box
    /// the object holds. The chunk's name counts apart, in [`ChunkName`], because other prototypes
    /// share it.
    pub(crate) fn parts_charge(&self) -> u64 {
        let debug = &self.debug;
        let locals = debug.locals.iter().fold(0, |bytes: u64, local| {
            bytes
                .saturating_add(LOCAL_CHARGE)
                .saturating_add(charge(local.name.len(), 1))
        });
        let names = debug.upvalue_names.iter().fold(0, |bytes: u64, name| {
            bytes
                .saturating_add(NAME_CHARGE)
                .saturating_add(charge(name.len(), 1))
        });
        [
            charge(self.body.words.len(), WORD_CHARGE),
            charge(self.body.constants.len(), CONSTANT_CHARGE),
            charge(self.children.len(), CHILD_CHARGE),
            charge(self.upvalues.len(), UPVALUE_CHARGE),
            charge(debug.lines.len(), LINE_CHARGE),
            charge(debug.spans.len(), SPAN_CHARGE),
            locals,
            names,
            debug
                .running_name
                .as_ref()
                .map_or(0, |name| charge(name.len(), 1)),
        ]
        .into_iter()
        .fold(0, u64::saturating_add)
    }
}

/// A Lua function: a prototype, and a cell for each of its upvalues.
#[derive(Debug)]
pub(crate) struct Closure {
    /// The prototype, a counted reference.
    pub(crate) proto: Handle,
    /// The cells of the upvalues, in the order of the prototype's upvalue descriptions, each a
    /// counted reference.
    pub(crate) cells: Vec<Handle>,
}

impl Object for Closure {
    /// The slot that holds a closure takes 48 bytes on a 64-bit target, and fewer on a 32-bit one.
    /// Its cells count 8 bytes each on top of this.
    const CHARGE: u64 = 48;
}

impl Closure {
    /// Returns the bytes the closure's cells count: 8 for each.
    pub(crate) fn parts_charge(&self) -> u64 {
        charge(self.cells.len(), CELL_CHARGE)
    }
}

/// A Rust function that scripts call as they call a Lua function.
///
/// It gets a [`NativeCall`], which holds the call's arguments and the heap, and returns its
/// results by pushing them with [`NativeCall::push`]. An error it returns is raised where the
/// script called it.
///
/// It can call a function and go on with its results, with [`NativeCall::call`], as `lua_call`
/// does (ADR-0053). It can also end its call with a protected call of a function, as `pcall` does,
/// with [`NativeCall::protected_call`], whose outcome becomes its results (ADR-0051), or with a
/// coroutine's [`NativeCall::resume`], [`NativeCall::yield_values`], or
/// [`NativeCall::close_thread`].
pub type NativeFunction = fn(&mut NativeCall<'_>) -> Result<(), Error>;

/// A Rust closure that scripts call as they call a Lua function: a [`NativeFunction`] with values
/// of its own, such as the host's Rust function that the embedding API wraps in one.
///
/// The VM can't see what a closure holds, so a Lua value it keeps a counted reference to lives
/// until the closure is dropped, even in a loop that no script can reach.
pub type NativeClosure = dyn Fn(&mut NativeCall<'_>) -> Result<(), Error>;

/// A native function in the heap.
#[derive(Debug)]
pub(crate) struct Native {
    /// What the call runs, shared so that a call can hold it while the function runs, even if its
    /// object is freed meanwhile. One thin pointer keeps the slot at 24 bytes, so a native function
    /// counts what it counted before closures joined.
    pub(crate) function: Rc<Callable>,
}

/// What a native function runs: a Rust function, a Rust closure, or a Rust function with upvalues.
pub(crate) enum Callable {
    /// A Rust function.
    Function(NativeFunction),
    /// A Rust closure.
    Closure(Box<NativeClosure>),
    /// A Rust function and its upvalues, a number fixed when it was made, each a counted reference
    /// that the native function's object holds. Each sits in a [`Place`], so that the function can
    /// change one while its call holds the callable.
    Upvalues(NativeFunction, Box<[Place<Value>]>),
}

impl Callable {
    /// Runs the function or the closure for `call`.
    pub(crate) fn run(&self, call: &mut NativeCall<'_>) -> Result<(), Error> {
        match self {
            Self::Function(function) | Self::Upvalues(function, _) => function(call),
            Self::Closure(closure) => closure(call),
        }
    }
}

impl fmt::Debug for Callable {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Function(_) => "Function",
            Self::Closure(_) => "Closure",
            Self::Upvalues(..) => "Upvalues",
        })
    }
}

impl Object for Native {
    /// The slot that holds a native function takes 24 bytes on a 64-bit target, and fewer on a
    /// 32-bit one. What a closure holds isn't counted, as the host owns it; a function's upvalues
    /// count on top of this.
    const CHARGE: u64 = 24;
}

impl Native {
    /// Returns the places of the native function's upvalues: none for a function or a closure made
    /// without them.
    pub(crate) fn upvalues(&self) -> &[Place<Value>] {
        match &*self.function {
            Callable::Upvalues(_, upvalues) => upvalues,
            Callable::Function(_) | Callable::Closure(_) => &[],
        }
    }

    /// Returns the bytes the native function's upvalues count: 16 for each.
    pub(crate) fn parts_charge(&self) -> u64 {
        charge(self.upvalues().len(), NATIVE_UPVALUE_CHARGE)
    }

    /// Returns every value the native function holds a counted reference to: its upvalues, in
    /// order.
    pub(crate) fn references(&self) -> impl Iterator<Item = Value> + '_ {
        self.upvalues().iter().map(Place::get)
    }

    /// Takes the counted references of the native function's upvalues out, one at a time, leaving
    /// `nil` in their places, for the function's object being freed: a call that still runs it
    /// reads `nil` from then on.
    pub(crate) fn take_references(&self) -> impl Iterator<Item = Value> + '_ {
        self.upvalues()
            .iter()
            .map(|place| place.replace(Value::Nil))
    }
}

/// A cell that holds a local variable a closure captured.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Cell {
    /// The local's frame still runs, and the local is in slot `slot` of the register stack of the
    /// coroutine `thread`, or of the main thread for `None`. The stack holds the local's counted
    /// reference, and the cell holds one to the coroutine, so that the coroutine lives while a
    /// closure can read its locals (ADR-0053).
    Open {
        /// The coroutine whose stack holds the local, or `None` for the main thread.
        thread: Option<Handle>,
        /// The local's slot: a stack has no more than 1,000,200 slots, so it fits 32 bits, and the
        /// cell fits its charge.
        slot: u32,
    },
    /// The local's frame returned, or its block ended, and the cell holds its value, a counted
    /// reference.
    Closed(Value),
}

impl Object for Cell {
    /// The slot that holds a cell takes 40 bytes on a 64-bit target, and fewer on a 32-bit one.
    const CHARGE: u64 = 40;
}

/// A prototype waiting for its children to load, with the handles of those loaded so far, and the
/// chunk's name that it will have.
struct Pending {
    prototype: Prototype,
    children: std::vec::IntoIter<Prototype>,
    loaded: Vec<Handle>,
    name: Rc<ChunkName>,
}

impl Pending {
    /// Returns `prototype`, with its children taken out to load first. It has `outer`, the name of
    /// the prototype that it is a child of, when its debug information shares that name's bytes.
    fn new(mut prototype: Prototype, outer: Option<&Rc<ChunkName>>) -> Self {
        let children = std::mem::take(&mut prototype.children).into_iter();
        let bytes = &prototype.debug.source;
        Self {
            name: outer
                .filter(|outer| Arc::ptr_eq(&outer.bytes, bytes))
                .map_or_else(|| ChunkName::new(Arc::clone(bytes)), Rc::clone),
            prototype,
            loaded: Vec::with_capacity(children.len()),
            children,
        }
    }
}

/// Returns the bytes that [`Heap::load`] takes for `root` and every prototype nested in it besides
/// the lists it takes over from them: what their slots, their constants, and their children count,
/// and their strings.
pub(crate) fn load_room(root: &Prototype) -> u64 {
    let mut room: u64 = 0;
    // Each entry is the children of a prototype that are still to be counted, so the list is no
    // longer than the prototypes nest deep.
    let mut pending = vec![slice::from_ref(root)];
    while let Some(prototypes) = pending.last_mut() {
        let Some((prototype, rest)) = prototypes.split_first() else {
            pending.pop();
            continue;
        };
        *prototypes = rest;
        let strings = prototype.constants.iter().map(|constant| match constant {
            Constant::String(bytes) => string_charge(bytes.len()).saturating_add(ENTRY_CHARGE),
            Constant::Nil | Constant::Boolean(_) | Constant::Integer(_) | Constant::Float(_) => 0,
        });
        room = strings
            .chain([
                Proto::CHARGE,
                charge(prototype.constants.len(), CONSTANT_CHARGE),
                charge(prototype.children.len(), CHILD_CHARGE),
            ])
            .fold(room, u64::saturating_add);
        pending.push(&prototype.children);
    }
    room
}

/// Returns the bytes that a closure's `cells` cells count, on top of its object's charge.
pub(crate) fn cells_charge(cells: usize) -> u64 {
    charge(cells, CELL_CHARGE)
}

impl Heap {
    /// Puts `root` and every prototype nested in it in the heap, children first, and returns the
    /// root's handle, a counted reference that the caller owns. Each string constant becomes a
    /// string in the heap. It works from a list of its own instead of recursing, so a prototype
    /// nested to any depth takes the same stack.
    ///
    /// The lists of a prototype's constants and children can't say that the system refused them, so
    /// the caller asks it for [`load_room`] first.
    ///
    /// # Errors
    ///
    /// Returns [`Error::MemoryLimit`] when what the prototypes count would pass the memory limit
    /// after a loop collection, and [`Error::OutOfMemory`] when the system refuses an allocation.
    /// Nothing of `root` stays in the heap then.
    pub(crate) fn load(&mut self, root: Prototype) -> Result<Handle, Error> {
        let mut parents: Vec<Pending> = Vec::new();
        let mut current = Pending::new(root, None);
        loop {
            if let Some(child) = current.children.next() {
                let child = Pending::new(child, Some(&current.name));
                parents.push(std::mem::replace(&mut current, child));
                continue;
            }
            match (
                self.insert_proto(current.prototype, current.loaded, &current.name),
                parents.pop(),
            ) {
                (Ok(child), Some(parent)) => {
                    current = parent;
                    current.loaded.push(child);
                }
                (Ok(root), None) => return Ok(root),
                (Err(error), parent) => {
                    let loaded = parents
                        .into_iter()
                        .chain(parent)
                        .flat_map(|parent| parent.loaded);
                    return self.let_go_of_code(iter::empty(), loaded).and(Err(error));
                }
            }
        }
    }

    /// Puts `prototype`, whose children are already in the heap as `children`, in the heap, with
    /// `name` as its chunk's name. When it can't, it lets go of the children and of the constants
    /// that it made.
    fn insert_proto(
        &mut self,
        prototype: Prototype,
        children: Vec<Handle>,
        name: &Rc<ChunkName>,
    ) -> Result<Handle, Error> {
        let Prototype {
            code,
            constants,
            upvalues,
            params,
            is_vararg,
            max_registers,
            debug,
            ..
        } = prototype;
        // Collecting the constants could reuse their buffer, whose elements are larger.
        let mut values = Vec::with_capacity(constants.len());
        let filled = constants
            .into_iter()
            .try_for_each(|constant| self.constant(constant).map(|value| values.push(value)));
        let proto = Proto {
            body: Rc::new(Body::new(code, values)),
            children: children.into_boxed_slice(),
            upvalues: upvalues.into_boxed_slice(),
            params,
            is_vararg,
            max_registers,
            debug: ProtoDebug::new(debug, Rc::clone(name)),
            owner: None,
        };
        // A collection that makes room frees no prototype with the same name: the load holds them.
        let charge = proto.parts_charge().saturating_add(name.charge());
        match filled.and_then(|()| self.make_room_for(|heap| &heap.prototypes, charge)) {
            Ok(()) => self.prototypes.insert(proto, &mut self.meter).inspect(|_| {
                self.meter.charge(charge);
                name.join();
            }),
            Err(error) => self
                .let_go_of_code(
                    proto.body.constants.iter().copied(),
                    proto.children.into_iter(),
                )
                .and(Err(error)),
        }
    }

    /// Releases the counted references to `constants` and to `prototypes`, which a chunk that
    /// couldn't load leaves, and frees what no other reference holds.
    pub(crate) fn let_go_of_code(
        &mut self,
        constants: impl Iterator<Item = Value>,
        prototypes: impl Iterator<Item = Handle>,
    ) -> Result<(), Error> {
        let mut released = Ok(());
        for value in constants {
            released = released.and(self.decrement_value(value, true));
        }
        for proto in prototypes {
            released = released.and(self.prototypes.decrement(proto));
        }
        released.and(self.free_pending())
    }

    /// Returns `constant` as a value, a counted reference that the caller owns.
    fn constant(&mut self, constant: Constant) -> Result<Value, Error> {
        match constant {
            Constant::Nil => Ok(Value::Nil),
            Constant::Boolean(value) => Ok(Value::Boolean(value)),
            Constant::Integer(value) => Ok(Value::Integer(value)),
            Constant::Float(value) => Ok(Value::Float(value)),
            Constant::String(bytes) => self.create_string(&bytes),
        }
    }

    /// Makes `function`, a function of a chunk just loaded, and every function defined in it,
    /// belong to `owner`, or to no one for `None`, as a chunk's functions do until this says
    /// otherwise. Every closure of the same functions belongs to `owner` with them. A value that
    /// isn't a Lua function belongs to no one, and nothing changes.
    ///
    /// # Errors
    ///
    /// Returns [`Error::StaleHandle`] when `function` refers to no live object.
    ///
    /// # Example
    ///
    /// ```
    /// use std::num::NonZeroU32;
    ///
    /// use lunite_vm::{Error, NativeCall, Owner, Value, Vm};
    ///
    /// /// Returns the number of its caller's owner, or `nil` when it has none.
    /// fn whose(call: &mut NativeCall<'_>) -> Result<(), Error> {
    ///     let owner = call.caller_owner();
    ///     call.push(owner.map_or(Value::Nil, |owner| Value::Integer(owner.0.get().into())))
    /// }
    ///
    /// # fn main() -> Result<(), Error> {
    /// let mut vm = Vm::with_seed(1)?;
    /// let whose = vm.heap_mut().create_native(whose)?;
    /// let chunk = vm.load_text(b"local whose = ... return whose()", b"=game", None)?;
    /// assert_eq!(vm.call(chunk, &[whose])?, [Value::Nil]);
    ///
    /// vm.heap_mut().set_owner(chunk, NonZeroU32::new(7).map(Owner))?;
    /// assert_eq!(vm.call(chunk, &[whose])?, [Value::Integer(7)]);
    /// # Ok(())
    /// # }
    /// ```
    pub fn set_owner(&mut self, function: Value, owner: Option<Owner>) -> Result<(), Error> {
        let Value::Function(handle) = function else {
            return Ok(());
        };
        let main = self.closures.get(handle).map(|closure| closure.proto)?;
        // It works from a list of its own instead of recursing, as loading a prototype does. Each
        // entry is a prototype and how many of its children are done, so the list is no longer than
        // the prototypes nest deep.
        let mut pending: Vec<(Handle, usize)> = vec![(main, 0)];
        while let Some((handle, done)) = pending.last_mut() {
            // Each prototype lives as long as the closure or the prototype that refers to it.
            let child = self.prototypes.get_mut(*handle).ok().and_then(|proto| {
                proto.owner = owner;
                proto.children.get(*done).copied()
            });
            *done += 1;
            match child {
                Some(child) => pending.push((child, 0)),
                None => {
                    pending.pop();
                }
            }
        }
        Ok(())
    }

    /// Returns a new closure of the prototype `proto` with `cells`, taking over the counted
    /// references to both, as a counted reference that the caller owns. A closure counts 48 bytes
    /// and 8 for each cell, for which the caller makes room first, since the references would stay
    /// counted if the closure were refused.
    pub(crate) fn create_closure(
        &mut self,
        proto: Handle,
        cells: Vec<Handle>,
    ) -> Result<Handle, Error> {
        let closure = Closure { proto, cells };
        let charge = closure.parts_charge();
        self.closures
            .insert(closure, &mut self.meter)
            .inspect(|_| self.meter.charge(charge))
    }

    /// Returns a new cell holding `cell`, as a counted reference that the caller owns. A cell
    /// counts 40 bytes.
    pub(crate) fn create_cell(&mut self, cell: Cell) -> Result<Handle, Error> {
        self.cells.insert(cell, &mut self.meter)
    }

    /// Closes the open cell `cell` over `value`, the value of its slot, which it then holds a
    /// counted reference to, and drops its reference to its coroutine. A cell that no closure holds
    /// any more was freed, and closing it does nothing.
    pub(crate) fn close_cell(&mut self, cell: Handle, value: Value) -> Result<(), Error> {
        let Ok(&Cell::Open { thread, .. }) = self.cells.get(cell) else {
            return Ok(());
        };
        self.increment(value)
            .and_then(|()| {
                self.cells
                    .get_mut(cell)
                    .map(|place| *place = Cell::Closed(value))
            })
            .and_then(|()| thread.map_or(Ok(()), |thread| self.release(Value::Thread(thread))))
    }

    /// Returns a new native function that calls `function`, as a counted reference that the
    /// caller owns. A native function counts 24 bytes.
    ///
    /// # Errors
    ///
    /// Returns [`Error::OutOfMemory`] when the system refuses an allocation, or the arena of native
    /// functions already holds `u32::MAX` of them.
    pub fn create_native(&mut self, function: NativeFunction) -> Result<Value, Error> {
        self.new_native(Callable::Function(function))
    }

    /// Returns a new native function that calls `closure`, as a counted reference that the caller
    /// owns. It counts 24 bytes, as any native function does; what the closure holds isn't
    /// counted.
    ///
    /// # Errors
    ///
    /// Returns [`Error::OutOfMemory`] when the system refuses an allocation, or the arena of native
    /// functions already holds `u32::MAX` of them.
    ///
    /// # Example
    ///
    /// ```
    /// use std::cell::Cell;
    /// use std::rc::Rc;
    ///
    /// use lunite_vm::{Error, NativeCall, Value, Vm};
    ///
    /// # fn main() -> Result<(), Error> {
    /// let mut vm = Vm::with_seed(1)?;
    /// let calls = Rc::new(Cell::new(0));
    /// let counted = Rc::clone(&calls);
    /// let count = vm.heap_mut().create_native_closure(move |call: &mut NativeCall<'_>| {
    ///     counted.set(counted.get() + 1);
    ///     call.push(Value::Integer(counted.get()))
    /// })?;
    /// assert_eq!(vm.call(count, &[])?, [Value::Integer(1)]);
    /// assert_eq!(vm.call(count, &[])?, [Value::Integer(2)]);
    /// assert_eq!(calls.get(), 2);
    /// # Ok(())
    /// # }
    /// ```
    pub fn create_native_closure(
        &mut self,
        closure: impl Fn(&mut NativeCall<'_>) -> Result<(), Error> + 'static,
    ) -> Result<Value, Error> {
        self.new_native(Callable::Closure(Box::new(closure)))
    }

    /// Returns a new native function that calls `function`, with `upvalues` as its upvalues, as a
    /// counted reference that the caller owns, as PUC-Rio Lua 5.5.1's `lua_pushcclosure` makes a C
    /// closure of the values on its stack. The function reads and changes them in its calls with
    /// [`NativeCall::upvalue`] and [`NativeCall::set_upvalue`], and the host with
    /// [`Heap::native_upvalue`] and [`Heap::set_native_upvalue`] (ADR-0060).
    ///
    /// The values are borrowed: the native function counts a reference of its own to each, releases
    /// them when it is freed, and the loop collector follows them, so a native function and a table
    /// that hold each other are freed as any loop is. It counts 24 bytes, and 16 for each upvalue.
    ///
    /// # Errors
    ///
    /// Returns [`Error::StaleHandle`] when a value names no live object, [`Error::MemoryLimit`] when
    /// the function would take the bytes the heap counts past its memory limit after a loop
    /// collection, and [`Error::OutOfMemory`] when the system refuses an allocation, or the arena of
    /// native functions already holds `u32::MAX` of them. Each leaves the values' counts as they
    /// were.
    ///
    /// # Example
    ///
    /// ```
    /// use lunite_vm::{Error, NativeCall, Value, Vm};
    ///
    /// /// Returns its upvalue 0, an integer, plus one, and keeps the sum there.
    /// fn counter(call: &mut NativeCall<'_>) -> Result<(), Error> {
    ///     let next = match call.upvalue(0) {
    ///         Some(Value::Integer(n)) => n + 1,
    ///         _ => 0,
    ///     };
    ///     call.set_upvalue(0, Value::Integer(next))?;
    ///     call.push(Value::Integer(next))
    /// }
    ///
    /// # fn main() -> Result<(), Error> {
    /// let mut vm = Vm::with_seed(1)?;
    /// let before = vm.heap().bytes();
    /// let counter = vm
    ///     .heap_mut()
    ///     .create_native_with_upvalues(counter, &[Value::Integer(41)])?;
    /// assert_eq!(vm.heap().bytes(), before + 24 + 16);
    /// assert_eq!(vm.call(counter, &[])?, [Value::Integer(42)]);
    /// assert_eq!(vm.call(counter, &[])?, [Value::Integer(43)]);
    /// # Ok(())
    /// # }
    /// ```
    pub fn create_native_with_upvalues(
        &mut self,
        function: NativeFunction,
        upvalues: &[Value],
    ) -> Result<Value, Error> {
        let len = upvalues.len();
        let mut places = Vec::new();
        self.make_room_for(|heap| &heap.natives, charge(len, NATIVE_UPVALUE_CHARGE))
            .and_then(|()| places.try_reserve_exact(len).map_err(Error::from))
            .and_then(|()| {
                places.resize_with(len, || Place::new(Value::Nil));
                let native = Native {
                    function: Rc::new(Callable::Upvalues(function, places.into_boxed_slice())),
                };
                let charge = native.parts_charge();
                self.natives
                    .insert(native, &mut self.meter)
                    .inspect(|_| self.meter.charge(charge))
            })
            .and_then(|handle| {
                // Each upvalue is set in turn, so freeing the function after a stale value releases
                // exactly the values set before it.
                let set = upvalues.iter().enumerate().try_for_each(|(n, &value)| {
                    self.set_native_upvalue(handle, n, value).map(|_| ())
                });
                let native = Value::Native(handle);
                match set {
                    Ok(()) => Ok(native),
                    Err(error) => self.release(native).and(Err(error)),
                }
            })
    }

    /// Returns upvalue `n`, counted from 0, of the native function `handle` names, without a
    /// counted reference of its own, or `None` when the function has no upvalue `n`.
    ///
    /// # Errors
    ///
    /// Returns [`Error::StaleHandle`] when `handle` names no live native function.
    pub fn native_upvalue(&self, handle: Handle, n: usize) -> Result<Option<Value>, Error> {
        self.natives
            .get(handle)
            .map(|native| native.upvalues().get(n).map(Place::get))
    }

    /// Sets upvalue `n`, counted from 0, of the native function `handle` names to `value`, which
    /// the function then holds a counted reference to, and returns `true`; or returns `false` and
    /// changes nothing when the function has no upvalue `n`, as [`Heap::set_user_value`] does for a
    /// userdata.
    ///
    /// # Errors
    ///
    /// Returns [`Error::StaleHandle`] when `handle` names no live native function, or `value`
    /// names no live object.
    pub fn set_native_upvalue(
        &mut self,
        handle: Handle,
        n: usize,
        value: Value,
    ) -> Result<bool, Error> {
        self.natives
            .get(handle)
            .map(|native| n < native.upvalues().len())
            .and_then(|has| {
                if !has {
                    return Ok(false);
                }
                self.increment(value).and_then(|()| {
                    // The function was just found live, with an upvalue `n`.
                    let old = self.natives.get(handle).map(|native| {
                        native
                            .upvalues()
                            .get(n)
                            .map_or(Value::Nil, |place| place.replace(value))
                    });
                    old.and_then(|old| self.release(old)).map(|()| true)
                })
            })
    }

    /// Returns a new native function that runs `callable`, as a counted reference that the caller
    /// owns.
    fn new_native(&mut self, callable: Callable) -> Result<Value, Error> {
        self.make_room_for(|heap| &heap.natives, 0)
            .and_then(|()| {
                self.natives.insert(
                    Native {
                        function: Rc::new(callable),
                    },
                    &mut self.meter,
                )
            })
            .map(Value::Native)
    }
}

#[cfg(test)]
mod tests {
    use std::mem::size_of;

    use super::*;

    // `Arena::new` checks each object's charge against its slot when it compiles, so these check
    // the elements of the buffers the objects hold.
    #[test]
    fn the_charges_cover_the_types_they_stand_for() {
        assert!(size_of::<u32>() as u64 <= WORD_CHARGE);
        assert!(size_of::<Value>() as u64 <= CONSTANT_CHARGE);
        assert!(size_of::<Handle>() as u64 <= CHILD_CHARGE);
        assert!(size_of::<Handle>() as u64 <= CELL_CHARGE);
        assert!(size_of::<UpvalueDesc>() as u64 <= UPVALUE_CHARGE);
        assert!(size_of::<u32>() as u64 <= LINE_CHARGE);
        assert!(size_of::<ByteRange>() as u64 <= SPAN_CHARGE);
        assert!(size_of::<LocalVar>() as u64 <= LOCAL_CHARGE);
        assert!(size_of::<Box<str>>() as u64 <= NAME_CHARGE);
        assert!(size_of::<Place<Value>>() as u64 <= NATIVE_UPVALUE_CHARGE);
    }

    #[test]
    #[cfg(target_pointer_width = "64")]
    fn a_prototype_s_charge_covers_its_slot_and_the_boxes_of_its_body_and_its_chunk_s_name() {
        // A slot holds four numbers of 4 bytes beside its object, and a box that `Rc` shares two
        // counts of 8.
        let slot = 4 * 4 + size_of::<Option<Proto>>();
        let body = 2 * 8 + size_of::<Body>();
        let name = 2 * 8 + size_of::<ChunkName>();
        assert_eq!((slot, body, name), (160, 56, 40));
        assert_eq!(Proto::CHARGE, 160 + 56 + 40);
    }

    #[test]
    fn a_body_says_whether_every_word_is_an_instruction() {
        let word = Instruction::Return0.encode();
        // No instruction reads the operands of this one, so a word that sets one isn't one.
        let wrong = word | 1 << 31;
        for (words, decodes) in [
            (vec![], true),
            (vec![word, word], true),
            (vec![word, wrong], false),
            (vec![u32::MAX, word], false),
        ] {
            assert_eq!(Body::new(words, Vec::new()).decodes, decodes);
        }
    }

    #[test]
    fn a_prototype_counts_each_of_its_parts() {
        let mut debug = DebugInfo::default();
        debug.lines = vec![1, 1];
        debug.spans = vec![ByteRange::default()];
        debug.locals = vec![LocalVar {
            name: Box::from("x"),
            register: 0,
            start: 0,
            end: 2,
        }];
        debug.upvalue_names = vec![Box::from("_ENV")];
        let proto = Proto {
            body: Rc::new(Body::new(vec![0, 0], vec![Value::Nil; 3])),
            children: Box::default(),
            upvalues: Box::new([UpvalueDesc::Register(0)]),
            params: 0,
            is_vararg: false,
            max_registers: 1,
            debug: ProtoDebug::new(debug, ChunkName::new(Arc::from(&b"=test"[..]))),
            owner: None,
        };
        // 2 words, 3 constants, 1 upvalue description, then 2 lines, 1 span, a local of 1 byte, and
        // an upvalue name of 4. The chunk's name counts apart.
        assert_eq!(
            proto.parts_charge(),
            2 * 4 + 3 * 16 + 2 + 2 * 4 + 8 + (32 + 1) + (16 + 4)
        );
    }

    #[test]
    fn a_chunk_s_name_counts_while_a_prototype_has_it() {
        let name = ChunkName::new(Arc::from(&b"=test"[..]));
        assert_eq!(name.charge(), 5, "for the first prototype");
        name.join();
        assert_eq!(name.charge(), 0, "for the second");
        name.join();
        assert_eq!(name.leave(), 0, "while one is left");
        assert_eq!(name.leave(), 5, "after the last");
        assert_eq!(name.charge(), 5, "for the next one");
    }
}
