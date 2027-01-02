//! Native functions' calls: [`NativeCall`], what a native function gets, with the plain calls it
//! makes and the requests that end its call: a protected call, or a coroutine's resume, yield, or
//! close. It is a module of its own because a native function's call reaches into the whole state:
//! its stack for the arguments and the results, its frames for positions, and its loop for plain
//! calls (ADR-0051, ADR-0053).

use std::ops::ControlFlow;

use lunite_bytecode::Detail;

use super::compare::Question;
use super::metamethods::MAX_NESTED;
use super::{
    FRAME_CHARGE, Frame, HookSpec, Info, Kind, StackLevels, ThreadStatus, TraceFrame, Vm,
    position_at_level,
};
use crate::error::{Hint, Position, RuntimeError, Variable};
use crate::meter;
use crate::stack::MAX_SLOTS;
use crate::work::value_units;
use crate::{Arenas, Clock, Error, Handle, Heap, Owner, Value};

/// The work units that the load of a source or a precompiled chunk counts besides one for each of
/// its bytes, for what an empty one takes, so that a script that loads short ones over and over
/// takes no longer for each unit than other scripts do (ADR-0107).
const LOAD_UNITS: usize = 16;

/// What a native function gets when a script or the host calls it: its arguments, the heap, the
/// place for its results, the positions of the Lua functions that called it, and the state's loop,
/// for the plain calls it makes and the requests that end its call.
///
/// The arguments are borrowed: the call holds their counted references, so a native function that
/// keeps one copies it with [`Heap::increment`]. A result pushed with [`NativeCall::push`] is a
/// counted reference that the call takes over.
///
/// # Example
///
/// ```
/// use lunite_vm::{Error, NativeCall, Value, Vm};
///
/// /// Returns its arguments in the opposite order.
/// fn reverse(call: &mut NativeCall<'_>) -> Result<(), Error> {
///     let arguments = call.arguments().to_vec();
///     for &argument in arguments.iter().rev() {
///         call.heap().increment(argument)?;
///         call.push(argument)?;
///     }
///     Ok(())
/// }
///
/// # fn main() -> Result<(), Error> {
/// let mut vm = Vm::with_seed(1)?;
/// let function = vm.heap_mut().create_native(reverse)?;
/// let results = vm.call(function, &[Value::Integer(1), Value::Boolean(true)])?;
/// assert_eq!(results, [Value::Boolean(true), Value::Integer(1)]);
/// # Ok(())
/// # }
/// ```
#[derive(Debug)]
pub struct NativeCall<'a> {
    vm: &'a mut Vm,
    /// The native function that the call runs.
    native: Handle,
    /// The stack slot of the first argument.
    first: usize,
    /// The number of arguments.
    count: usize,
    /// The frame of the Lua function that called the native function, or a frame of no function
    /// when the host or the VM did.
    caller: &'a Frame,
    /// The request the native function made, if any.
    pub(super) request: Option<Request>,
    /// The slot and the length of the list of frames where a plain call that an error stopped
    /// began: its frames stay until the native function returns, so that the protected call that
    /// catches the error closes their `<close>` variables.
    pub(super) failed: Option<(usize, usize)>,
    /// The frames that the native function gave the error it returns, if any.
    pub(super) traceback: Vec<TraceFrame>,
}

/// What a native function leaves in its call when it returns.
#[derive(Debug)]
pub(super) struct Ended {
    /// The request it made, if any.
    pub(super) request: Option<Request>,
    /// Where a plain call that an error stopped began, as in [`NativeCall`].
    pub(super) failed: Option<(usize, usize)>,
    /// The frames it gave the error it returned, if any.
    pub(super) traceback: Vec<TraceFrame>,
}

/// What a native function's call ends with, once the native function returns.
#[derive(Clone, Copy, Debug)]
pub(super) enum Request {
    /// A protected call of what `called` says, with the message handler, a counted reference, if
    /// any.
    Protected {
        handler: Option<Value>,
        called: Called,
    },
    /// A resume of the coroutine with the values it pushed.
    Resume(Handle),
    /// A resume of the coroutine with the values it pushed, as a function of `coroutine.wrap`
    /// makes it.
    Wrap(Handle),
    /// A yield of the running coroutine with the values it pushed.
    Yield,
    /// A close of the coroutine.
    Close(Handle),
}

/// What a protected call that a native function asked for calls.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Called {
    /// The first value the native function pushed, with the others as arguments.
    Pushed,
    /// The native function's first argument, where it lies, with the other arguments and then the
    /// values it pushed as arguments (ADR-0069).
    Arguments,
}

/// Returns the error with which a write stops when `flow`, the output sink's answer, stops the
/// script.
const fn sent(flow: ControlFlow<()>) -> Result<(), Error> {
    match flow {
        ControlFlow::Continue(()) => Ok(()),
        ControlFlow::Break(()) => Err(Error::Stopped),
    }
}

impl<'a> NativeCall<'a> {
    /// Returns the call of the native function `native`, whose `count` arguments start at slot
    /// `first` of `vm`'s stack, which the frame `caller` made.
    pub(super) const fn new(
        vm: &'a mut Vm,
        native: Handle,
        first: usize,
        count: usize,
        caller: &'a Frame,
    ) -> Self {
        Self {
            vm,
            native,
            first,
            count,
            caller,
            request: None,
            failed: None,
            traceback: Vec::new(),
        }
    }

    /// Ends the call, and returns what the native function left in it.
    pub(super) fn end(self) -> Ended {
        Ended {
            request: self.request,
            failed: self.failed,
            traceback: self.traceback,
        }
    }
}

impl NativeCall<'_> {
    /// Returns the heap, to make values, read them, and count their references.
    pub const fn heap(&mut self) -> &mut Heap {
        &mut self.vm.heap
    }

    /// Returns the call's arguments, in order. The call holds their counted references.
    #[must_use]
    pub fn arguments(&self) -> &[Value] {
        self.vm.stack.slice(self.first, self.count)
    }

    /// Counts `units` work units for work that the native function is about to do, or refuses it
    /// when they would pass the instruction limit, as [`Heap::spend`] does. A task that pauses at
    /// its instruction budget ([`OnLimit::Pause`]) is not refused, unless something other than its
    /// own code called the native function: the units count, the work goes on, and the task pauses
    /// once the function returns (ADR-0107). A function that has already gone more than a whole
    /// budget past its own is refused there too, so that a loop in it ends.
    ///
    /// It is for work that grows only as fast as the data it is done on, such as writing a string.
    /// Work that makes more than it is given, such as repeating a string, counts with
    /// [`Heap::spend`] or [`Heap::spend_units`], which refuse it in a task too.
    ///
    /// # Example
    ///
    /// ```
    /// use lunite_vm::{Error, Limits, NativeCall, Value, Vm};
    ///
    /// /// Writes its first argument, a string, to the output.
    /// fn write(call: &mut NativeCall<'_>) -> Result<(), Error> {
    ///     let text = match call.arguments() {
    ///         &[Value::String(text), ..] => call.heap().string_bytes(text)?.to_vec(),
    ///         _ => return Ok(()),
    ///     };
    ///     call.spend(text.len())?;
    ///     call.write_output(&text)
    /// }
    ///
    /// # fn main() -> Result<(), Error> {
    /// let mut vm = Vm::with_seed(1)?;
    /// let mut limits = Limits::default();
    /// limits.instructions = Some(4);
    /// vm.heap_mut().set_limits(limits);
    /// let write = vm.heap_mut().create_native(write)?;
    /// let text = vm.heap_mut().create_string(b"hello")?;
    /// assert_eq!(vm.call(write, &[text]), Err(Error::InstructionLimit { limit: 4 }));
    /// # Ok(())
    /// # }
    /// ```
    ///
    /// # Errors
    ///
    /// Returns [`Error::InstructionLimit`], and counts nothing.
    ///
    /// [`OnLimit::Pause`]: crate::OnLimit::Pause
    pub fn spend(&mut self, units: usize) -> Result<(), Error> {
        self.vm.spend(units)
    }

    /// Counts `units` work units as [`NativeCall::spend`] does, for a number that a script chooses,
    /// as [`Heap::spend_units`] is for. The length `#t` of a table is one: a few keys far apart can
    /// put it past what a `usize` of 32 bits holds. A task goes on past its budget here too, so
    /// something else has to bound such work, as the memory limit bounds a list of the elements.
    ///
    /// # Errors
    ///
    /// Returns [`Error::InstructionLimit`], and counts nothing.
    ///
    /// # Example
    ///
    /// ```
    /// use lunite_vm::{Error, Limits, NativeCall, Value, Vm};
    ///
    /// /// Counts the elements of its first argument, a table, before it would read them.
    /// fn read_all(call: &mut NativeCall<'_>) -> Result<(), Error> {
    ///     let length = match call.arguments() {
    ///         &[Value::Table(table), ..] => call.heap().table_length(table)?,
    ///         _ => 0,
    ///     };
    ///     call.spend_units(length.unsigned_abs())
    /// }
    ///
    /// # fn main() -> Result<(), Error> {
    /// let mut vm = Vm::with_seed(1)?;
    /// let table = vm.heap_mut().create_table(0, 0)?;
    /// if let Value::Table(table) = table {
    ///     for key in [0, 1, 2] {
    ///         vm.heap_mut().table_set(table, Value::Integer(key), Value::Integer(key))?;
    ///     }
    /// }
    /// vm.heap_mut().set_limits(Limits::default().instructions(2));
    /// let read_all = vm.heap_mut().create_native(read_all)?;
    /// assert_eq!(vm.call(read_all, &[table]), Err(Error::InstructionLimit { limit: 2 }));
    /// # Ok(())
    /// # }
    /// ```
    pub fn spend_units(&mut self, units: u64) -> Result<(), Error> {
        self.vm.spend_units(units)
    }

    /// Runs `operation` while the `len` elements of `each` bytes of a buffer that the native
    /// function holds are set aside, so that what `operation` allocates, such as what a function
    /// that it calls makes, fits beside the buffer under the memory limit (ADR-0109).
    /// [`Heap::bytes`] doesn't count them. As in [`Heap::reserve`], which made room for the buffer,
    /// `each` is 1 for a byte and 16 for a [`Value`], and a buffer of at most 1,024 bytes needs no
    /// room.
    ///
    /// What `operation` itself sets aside, with [`Heap::set_aside`], is given back as it ends.
    ///
    /// # Errors
    ///
    /// Returns [`Error::MemoryLimit`] when the buffer would pass the limit after a loop collection,
    /// and the errors of `operation`.
    ///
    /// # Example
    ///
    /// ```
    /// use lunite_vm::{Error, Limits, NativeCall, Value, Vm};
    ///
    /// /// Makes a string of 3,000 bytes while it holds a buffer of as many.
    /// fn twice(call: &mut NativeCall<'_>) -> Result<(), Error> {
    ///     let mut text = Vec::new();
    ///     call.heap().reserve_exact(&mut text, 3000, 1)?;
    ///     text.resize(3000, b'a');
    ///     let string = call.holding(text.len(), 1, |call| call.heap().create_string(&text))?;
    ///     call.push(string)
    /// }
    ///
    /// # fn main() -> Result<(), Error> {
    /// let mut vm = Vm::with_seed(1)?;
    /// let twice = vm.heap_mut().create_native(twice)?;
    /// vm.heap_mut().set_limits(Limits::default().memory(5000));
    /// assert_eq!(vm.call(twice, &[]), Err(Error::MemoryLimit { limit: 5000 }));
    /// vm.heap_mut().set_limits(Limits::default().memory(10_000));
    /// assert_eq!(vm.call(twice, &[])?.len(), 1);
    /// # Ok(())
    /// # }
    /// ```
    #[inline]
    pub fn holding<T>(
        &mut self,
        len: usize,
        each: u64,
        operation: impl FnOnce(&mut Self) -> Result<T, Error>,
    ) -> Result<T, Error> {
        let before = self.vm.heap.meter.aside();
        // A buffer that gets no room sets nothing aside.
        self.vm.heap.hold_buffer(len, each)?;
        let done = operation(self);
        self.vm.heap.meter.give_back(before);
        done
    }

    /// Returns whether `a` and `b` are equal without metamethods, as [`Heap::raw_equal`] finds it,
    /// after counting the bytes of two strings that it compares, a work unit for each 64, as `is`
    /// does (ADR-0107).
    ///
    /// # Errors
    ///
    /// Returns [`Error::StaleHandle`] when a string names no live object, and
    /// [`Error::InstructionLimit`] when the work units would pass the instruction limit.
    pub fn raw_equal(&mut self, a: Value, b: Value) -> Result<bool, Error> {
        self.vm.raw_equal(a, b)
    }

    /// Returns the clock the host gave the state, as [`Vm::clock`] does, or `None` when it gave
    /// none, as on `wasm32-unknown-unknown` without a clock of the host's (ADR-0028).
    #[must_use]
    pub fn clock(&self) -> Option<&dyn Clock> {
        self.vm.clock()
    }

    /// Returns whether the state's scripts may load and dump precompiled chunks, as
    /// [`Vm::set_binary_chunks`] set it (ADR-0073).
    #[must_use]
    pub const fn binary_chunks(&self) -> bool {
        self.vm.binary_chunks()
    }

    /// Leaves the frames of a plain call that failed, whose error the native function dropped,
    /// without calling the `__close` metamethods of their `<close>` variables, so that the values
    /// it pushes next follow those it pushed before.
    fn settle(&mut self) -> Result<(), Error> {
        self.failed
            .take()
            .map_or(Ok(()), |failed| self.vm.leave_failed(failed))
    }

    /// Adds `value`, a counted reference that the call takes over, to the call's results, after
    /// those pushed before it.
    ///
    /// # Errors
    ///
    /// Returns [`Error::StackOverflow`] when the register stack already holds 1,000,000 slots,
    /// [`Error::MemoryLimit`] when its growth would pass the memory limit, and
    /// [`Error::OutOfMemory`] when the system refuses it. The call releases `value` then.
    pub fn push(&mut self, value: Value) -> Result<(), Error> {
        let settled = if self.failed.is_some() {
            self.settle()
        } else {
            Ok(())
        };
        let pushed = self.vm.stack.push(value, &mut self.vm.heap);
        settled.and(pushed)
    }

    /// Returns the native function that this call runs, without a counted reference of its own.
    #[must_use]
    pub fn callee(&self) -> Value {
        self.vm.stack.get(self.first - 1)
    }

    /// Returns upvalue `n`, counted from 0, of the native function this call runs, without a
    /// counted reference of its own, or `None` when it has no upvalue `n`, as
    /// [`Heap::native_upvalue`] gives it. A function made by [`Heap::create_native`] or
    /// [`Heap::create_native_closure`] has none.
    #[must_use]
    pub fn upvalue(&self, n: usize) -> Option<Value> {
        self.vm.heap.native_upvalue(self.native, n).unwrap_or(None)
    }

    /// Sets upvalue `n`, counted from 0, of the native function this call runs to `value`, which
    /// the function then holds a counted reference to, and returns `true`; or returns `false` and
    /// changes nothing when it has no upvalue `n`, as [`Heap::set_native_upvalue`] does.
    ///
    /// # Errors
    ///
    /// Returns [`Error::StaleHandle`] when `value` names no live object.
    pub fn set_upvalue(&mut self, n: usize, value: Value) -> Result<bool, Error> {
        self.vm.heap.set_native_upvalue(self.native, n, value)
    }

    /// Returns the name that the Lua function that called this native function gave it, as
    /// PUC-Rio Lua 5.5.1's `getfuncname` finds it for `luaL_argerror`: the variable a call read
    /// it from, such as `(global 'select')` or `(method 'rep')`, `for iterator` for a generic
    /// `for`'s iterator, or the event without `__` for a metamethod, such as `index`. Returns
    /// `None` when the host, the VM, or a native function called it. Finding the name counts work
    /// units for the code it reads and for the name's length (ADR-0107).
    ///
    /// # Errors
    ///
    /// Returns [`Error::MemoryLimit`] or [`Error::OutOfMemory`] when there is no room for the copy
    /// of a name of more than 1,024 bytes (ADR-0109).
    pub fn called_as(&mut self) -> Result<Option<Variable>, Error> {
        self.vm
            .called_as(self.caller)
            .map(|name| self.vm.variable(name))
            .transpose()
    }

    /// Writes `bytes` to the state's output sink, which `print` writes to, or drops them when the
    /// host set none ([`Vm::set_output_sink`]).
    ///
    /// # Errors
    ///
    /// Returns [`Error::Stopped`] when the sink stops the script, which the native function
    /// returns, so that the script stops (ADR-0079).
    pub fn write_output(&mut self, bytes: &[u8]) -> Result<(), Error> {
        sent(self.vm.output.send(bytes))
    }

    /// Writes the bytes of the string `string` to the state's output sink, as
    /// [`NativeCall::write_output`] does, from where the heap holds them, so that writing a long
    /// string takes no memory for a copy (ADR-0109).
    ///
    /// # Errors
    ///
    /// Returns [`Error::StaleHandle`] when `string` names no live object, and [`Error::Stopped`]
    /// when the sink stops the script.
    ///
    /// # Example
    ///
    /// ```
    /// use lunite_vm::{Error, NativeCall, Value, Vm};
    ///
    /// /// Writes its first argument, a string.
    /// fn write(call: &mut NativeCall<'_>) -> Result<(), Error> {
    ///     match call.arguments() {
    ///         &[Value::String(text), ..] => call.write_output_string(text),
    ///         _ => Ok(()),
    ///     }
    /// }
    ///
    /// # fn main() -> Result<(), Error> {
    /// use std::{cell::RefCell, rc::Rc};
    ///
    /// let mut vm = Vm::with_seed(1)?;
    /// let written = Rc::new(RefCell::new(Vec::new()));
    /// let sink = Rc::clone(&written);
    /// vm.set_output_sink(move |bytes| sink.borrow_mut().extend_from_slice(bytes));
    /// let write = vm.heap_mut().create_native(write)?;
    /// let text = vm.heap_mut().create_string(b"hello")?;
    /// vm.call(write, &[text])?;
    /// assert_eq!(*written.borrow(), b"hello");
    /// # Ok(())
    /// # }
    /// ```
    pub fn write_output_string(&mut self, string: Handle) -> Result<(), Error> {
        self.vm
            .heap
            .string_bytes(string)
            .and_then(|bytes| sent(self.vm.output.send(bytes)))
    }

    /// Writes `bytes` to the state's error sink, which `io.stderr` writes to, or drops them when the
    /// host set none ([`Vm::set_error_sink`]).
    pub fn write_error(&mut self, bytes: &[u8]) {
        self.vm.errors.send(bytes);
    }

    /// Writes the bytes of the string `string` to the state's error sink, as
    /// [`NativeCall::write_error`] does, from where the heap holds them.
    ///
    /// # Errors
    ///
    /// Returns [`Error::StaleHandle`] when `string` names no live object.
    pub fn write_error_string(&mut self, string: Handle) -> Result<(), Error> {
        self.vm
            .heap
            .string_bytes(string)
            .map(|bytes| self.vm.errors.send(bytes))
    }

    /// Reads into `buffer` from the state's input source, which `io.stdin` reads, as
    /// [`Read::read`](std::io::Read::read) does, and returns how many bytes it read: none at the end
    /// of the input, and none at once when the host set no source ([`Vm::set_input_source`]).
    ///
    /// # Errors
    ///
    /// Returns the source's error.
    pub fn read_input(&mut self, buffer: &mut [u8]) -> std::io::Result<usize> {
        self.vm.input.read(buffer)
    }

    /// Sends `message`, one whole warning, to the state's warning sink, or drops it when the host
    /// set none ([`Vm::set_warning_sink`]), as `warn` does. A control message such as `@on` goes
    /// to the sink too, which decides what it means, as PUC-Rio's warning function does.
    pub fn warn(&mut self, message: &[u8]) {
        self.vm.warn(message);
    }

    /// Returns the state's registry, as [`Vm::registry`] does.
    ///
    /// # Errors
    ///
    /// Returns [`Error::OutOfMemory`] when the system refuses the table's allocation.
    pub fn registry(&mut self) -> Result<Value, Error> {
        self.vm.registry()
    }

    /// Compiles `source`, a chunk of source text named `chunk`, and returns a Lua function of it,
    /// with `env` as its `_ENV`, or the table of globals for `None`, as [`Vm::load_text`] does. The
    /// chunk's functions belong to [`NativeCall::caller_owner`], as the code that loads them does,
    /// unless [`Heap::set_owner`] says otherwise. The source counts 16 work units and one for each of
    /// its bytes before it is read, as [`NativeCall::spend`] counts them (ADR-0107).
    ///
    /// # Errors
    ///
    /// Returns the errors of [`Vm::load_text`], [`Error::Syntax`] among them, and
    /// [`Error::InstructionLimit`] when the work units would pass the instruction limit.
    pub fn load_text(
        &mut self,
        source: &[u8],
        chunk: &[u8],
        env: Option<Value>,
    ) -> Result<Value, Error> {
        self.spend(LOAD_UNITS + source.len())
            .and_then(|()| self.vm.load_text(source, chunk, env))
            .and_then(|function| self.inherit(function))
    }

    /// Reads `chunk`, a precompiled chunk named `name`, and returns a Lua function of it, with `env`
    /// as its `_ENV`, or the table of globals for `None`, as [`Vm::load_binary`] does, whatever
    /// [`NativeCall::binary_chunks`] says. The chunk's functions belong to the owner that
    /// [`NativeCall::load_text`] gives a chunk's, never to one of the chunk's own choice, and it
    /// counts as a source does.
    ///
    /// # Errors
    ///
    /// Returns the errors of [`Vm::load_binary`], [`Error::Syntax`] among them, and
    /// [`Error::InstructionLimit`] when the work units would pass the instruction limit.
    pub fn load_binary(
        &mut self,
        chunk: &[u8],
        name: &[u8],
        env: Option<Value>,
    ) -> Result<Value, Error> {
        self.spend(LOAD_UNITS + chunk.len())
            .and_then(|()| self.vm.load_binary(chunk, name, env))
            .and_then(|function| self.inherit(function))
    }

    /// Returns `function`, a chunk that this call just loaded, after making it belong to the owner
    /// of the code that called this native function, if it has one.
    fn inherit(&mut self, function: Value) -> Result<Value, Error> {
        self.caller_owner()
            .map_or(Ok(()), |owner| self.heap().set_owner(function, Some(owner)))
            .map(|()| function)
    }

    /// Returns `function` as a precompiled chunk with the debug information `detail` asks for, or
    /// `None` for any value but a Lua function, as [`Vm::dump`] does, whatever
    /// [`NativeCall::binary_chunks`] says.
    ///
    /// # Errors
    ///
    /// Returns the errors of [`Vm::dump`].
    pub fn dump(&mut self, function: Value, detail: Detail) -> Result<Option<Vec<u8>>, Error> {
        self.vm.dump(function, detail)
    }

    /// Returns the Lua value of `error`, a counted reference that the native function owns, as a
    /// protected call catches it: an error value's own value, or the string of any other error's
    /// message. An internal error, [`Error::StaleHandle`] or [`Error::InvalidCode`], or a limit's,
    /// [`Error::MemoryLimit`] or [`Error::InstructionLimit`], is returned as an error instead, since
    /// no protected call catches one ([`Error::is_uncatchable`]).
    ///
    /// # Errors
    ///
    /// Returns `error` itself when it is an internal error or a limit's, [`Error::MemoryLimit`]
    /// when the string would pass the memory limit, and [`Error::OutOfMemory`] when the system
    /// refuses a message of more than 1,024 bytes.
    pub fn error_value(&mut self, error: Error) -> Result<Value, Error> {
        if error.is_uncatchable() {
            Err(error)
        } else {
            self.vm.error_value(error)
        }
    }

    /// Runs `run` with the state and the frame that called this native function, for an operation
    /// that may make a plain call: as [`NativeCall::call`] does, it leaves the frames of a plain
    /// call that failed before, and keeps those of one that fails now until the native returns.
    fn calling<R>(
        &mut self,
        run: impl FnOnce(&mut Vm, &Frame) -> Result<R, Error>,
    ) -> Result<R, Error> {
        let settled = self.settle();
        let (at, frames) = (self.vm.stack.len(), self.vm.frames.len());
        let ran = settled.and_then(|()| run(self.vm, self.caller));
        if ran.is_err() {
            self.failed = Some((at, frames));
        }
        ran
    }

    /// Returns what `tostring` gives for `value`, as PUC-Rio Lua 5.5.1's `luaL_tolstring` does, as
    /// a counted reference that the native function owns: the first result of `value`'s
    /// `__tostring`, called by a plain call, which must be a string or a number; a string itself;
    /// or a new string of its text: `nil`, `true`, `false`, a number's, for a table, a function,
    /// or a thread, its metatable's `__name` or its type, then `: #` and its object ID, such as
    /// `table: #1` (ADR-0019, ADR-0054), and for a list, a tuple, or a set, its elements as an
    /// f-string's `!r` writes them, as in `[1, "a"]`, `(1,)`, or `set([1, 2])` (ADR-0063).
    ///
    /// # Errors
    ///
    /// Returns the error of `__tostring`'s call, [`Error::TostringNotString`], with the position
    /// of the Lua function that called this native function, as PUC-Rio's `luaL_error` gives it,
    /// when it returns another value. A collection's text raises [`Error::CStackOverflow`] past 200
    /// levels, counting the plain calls around it, and [`Error::InstructionLimit`] or
    /// [`Error::MemoryLimit`] when its bytes would pass a limit.
    pub fn tostring(&mut self, value: Value) -> Result<Value, Error> {
        self.calling(|vm, caller| vm.tostring(caller, value))
            .map_err(|error| self.at_caller(error))
    }

    /// Returns the error of a `__tostring` that returned another value than a string or a number,
    /// or of a write to the standard library, with the position of the Lua function that called
    /// this native function, as PUC-Rio's `luaL_error` gives it, and any other error as it is.
    #[cold]
    #[inline(never)]
    fn at_caller(&self, error: Error) -> Error {
        match error {
            kind @ (Error::TostringNotString | Error::ReadOnly(_)) => {
                Error::Runtime(Box::new(RuntimeError::new(kind, self.position(1), None)))
            }
            other => other,
        }
    }

    /// Returns what `format(value, spec)` gives, as a counted reference that the native function
    /// owns, which is what an f-string field with that spec writes (ADR-0026, ADR-0061). With no
    /// spec, as for a field with none, it is what [`NativeCall::tostring`] gives. With a spec, even
    /// an empty one, it is the first result of `value`'s `__format`, called by a plain call with
    /// `value` and the spec, which must be a string; for a number or a string, its text by Python's
    /// format specification mini-language, of which each byte counts as a work unit before it is
    /// written, as each byte of the spec does before it is read; and for an empty spec on any other
    /// value, what [`NativeCall::tostring`] gives.
    ///
    /// # Errors
    ///
    /// Returns the error of `__format`'s call, and with the position of the Lua function that
    /// called this native function, as PUC-Rio's `luaL_error` gives it, [`Error::FormatNotString`]
    /// when it returns another value, [`Error::FormatSpec`] for a spec the mini-language refuses,
    /// [`Error::Format`] for a spec on a value that isn't a number or a string, and the errors of
    /// [`NativeCall::tostring`]. A text too long for the limits gives
    /// [`Error::InstructionLimit`] or [`Error::MemoryLimit`], and one too long for memory,
    /// [`Error::OutOfMemory`].
    pub fn format(&mut self, value: Value, spec: Option<Handle>) -> Result<Value, Error> {
        let position = self.position(1);
        self.calling(|vm, caller| vm.format(caller, value, spec))
            .map_err(|error| match error {
                Error::Format(_)
                | Error::FormatNotString
                | Error::FormatSpec(_)
                | Error::TostringNotString => {
                    Error::Runtime(Box::new(RuntimeError::new(error, position, None)))
                }
                other => other,
            })
    }

    /// Returns `object[key]`, as a counted reference that the native function owns, as PUC-Rio
    /// Lua 5.5.1's `lua_gettable` and `lua_geti` read it: a table's own value, or else its
    /// metatable's `__index`, which is called by a plain call when it is a function and indexed in
    /// turn when it is any other value.
    ///
    /// # Errors
    ///
    /// Returns [`Error::NotIndexable`] for a value along the way that isn't a table and has no
    /// `__index`, [`Error::IndexChain`] after 2,000 `__index` values that aren't functions, the
    /// error of an `__index` function's call, and for a list or a tuple indexed by a number,
    /// [`Error::IndexOutOfRange`] or [`Error::NoIntegerRepresentation`].
    pub fn index(&mut self, object: Value, key: Value) -> Result<Value, Error> {
        self.calling(|vm, caller| vm.index_plain(caller, object, key))
    }

    /// Returns the truth of `value`, as an `if` tests it (ADR-0025): what [`Heap::truth`] gives, or
    /// the result of a table's `__bool`, called by a plain call.
    ///
    /// # Errors
    ///
    /// Returns the error of `__bool`'s call, and [`Error::BoolNotBoolean`] when it returns a value
    /// that isn't a boolean.
    pub fn truth(&mut self, value: Value) -> Result<bool, Error> {
        self.calling(|vm, caller| vm.truth_plain(caller, value))
    }

    /// Sets `object[key]` to `value`, as PUC-Rio Lua 5.5.1's `lua_settable` and `lua_seti` set it:
    /// a table's own entry when it has the key or no `__newindex`, and otherwise its metatable's
    /// `__newindex`, which is called by a plain call when it is a function and assigned to in turn
    /// when it is any other value. A list indexed by a number stores its element.
    ///
    /// # Errors
    ///
    /// Returns [`Error::NotIndexable`] for a value along the way that isn't a table and has no
    /// `__newindex`, [`Error::NewIndexChain`] after 2,000 `__newindex` values that aren't
    /// functions, the error of a `__newindex` function's call, the errors of [`Heap::table_set`],
    /// [`Error::IndexIsNil`] among them, [`Error::ReadOnly`] for an entry of the standard library,
    /// with the position of the Lua function that called this native function, and for a list
    /// indexed by a number, [`Error::IndexOutOfRange`] or [`Error::NoIntegerRepresentation`].
    pub fn set_index(&mut self, object: Value, key: Value, value: Value) -> Result<(), Error> {
        self.calling(|vm, caller| vm.set_plain(caller, object, key, value))
            .map_err(|error| self.at_caller(error))
    }

    /// Sets the value of `key` in the table `table` names to `value` without metamethods, as
    /// `rawset` does for a script: as [`Heap::table_set`] does, unless the entry is part of the
    /// standard library, which no script changes ([`Heap::make_read_only`]).
    ///
    /// # Errors
    ///
    /// Returns [`Error::ReadOnly`] for such an entry, with the position of the Lua function that
    /// called this native function, and the errors of [`Heap::table_set`].
    pub fn raw_set(&mut self, table: Handle, key: Value, value: Value) -> Result<(), Error> {
        self.heap()
            .script_set(table, key, value)
            .map_err(|error| self.at_caller(error))
    }

    /// Gives the table `table` names the metatable `metatable`, or none, as `setmetatable` does for
    /// a script: as [`Heap::set_metatable`] does, unless that would change the standard library
    /// ([`Heap::make_read_only`]). A library's table keeps the metatable it has, and a table that
    /// holds the library in some of its entries, such as the table of globals, never gets one whose
    /// `__mode` makes its values weak, which would free each function that nothing else holds.
    ///
    /// # Errors
    ///
    /// Returns [`Error::ReadOnly`] in those two cases, with the position of the Lua function that
    /// called this native function, and the errors of [`Heap::set_metatable`].
    pub fn set_metatable(&mut self, table: Handle, metatable: Option<Handle>) -> Result<(), Error> {
        self.heap()
            .script_set_metatable(table, metatable)
            .map_err(|error| self.at_caller(error))
    }

    /// Returns `#value`, as a counted reference that the native function owns, as PUC-Rio Lua
    /// 5.5.1's `lua_len` finds it: the first result of the value's `__len`, called by a plain call,
    /// whatever its type; and without one, a string's length in bytes, a list's, a tuple's, or a
    /// set's length, or a table's border. A string, a list, a tuple, or a set never calls `__len`.
    ///
    /// # Errors
    ///
    /// Returns [`Error::Length`] for a value of any other type that has no `__len`, and the error
    /// of `__len`'s call.
    pub fn length(&mut self, value: Value) -> Result<Value, Error> {
        self.calling(|vm, caller| vm.length_plain(caller, value))
    }

    /// Returns whether `a < b`, as the `<` operator finds it and PUC-Rio Lua 5.5.1's `lua_compare`
    /// with `LUA_OPLT` does: two numbers by value, two strings by their bytes, two lists or two
    /// tuples by the first pair of elements that isn't equal, or by their lengths, two sets as a
    /// subset of the other, and any other pair by the truth of the first result of the `__lt`
    /// metamethod of the first that has one (ADR-0050, ADR-0062). Each metamethod, `__eq` and
    /// `__lt` for elements included, is called by a plain call, and each pair of elements counts a
    /// work unit.
    ///
    /// # Errors
    ///
    /// Returns [`Error::Compare`] for a pair with no order and no `__lt`,
    /// [`Error::CStackOverflow`] for lists or tuples nested more than 200 deep, the errors of the
    /// metamethods' calls, and [`Error::BoolNotBoolean`] when a `__bool` of a result returns a
    /// value that isn't a boolean.
    pub fn less_than(&mut self, a: Value, b: Value) -> Result<bool, Error> {
        self.calling(|vm, caller| vm.compare_plain(caller, Question::Order(a, b, false)))
    }

    /// Returns whether `a == b`, as the `==` operator finds it and PUC-Rio Lua 5.5.1's
    /// `lua_compare` with `LUA_OPEQ` does: two tables, or two userdata, that aren't the same object
    /// by the truth of the first result of the `__eq` metamethod of the first that has one, two
    /// lists or two tuples by their lengths and each pair of elements, two sets by their members,
    /// and every other pair without metamethods. Each metamethod is called by a plain call, and
    /// each pair of elements counts a work unit.
    ///
    /// # Errors
    ///
    /// Returns [`Error::CStackOverflow`] for lists or tuples nested more than 200 deep, the errors
    /// of the metamethods' calls, and [`Error::BoolNotBoolean`] when a `__bool` of a result returns
    /// a value that isn't a boolean.
    pub fn equal(&mut self, a: Value, b: Value) -> Result<bool, Error> {
        self.calling(|vm, caller| vm.compare_plain(caller, Question::Equal(a, b)))
    }

    /// Returns whether the stack has room for `count` more values, so that the call can push them
    /// as results, as PUC-Rio Lua 5.5.1's `lua_checkstack` tells a C function: the stack holds at
    /// most 1,000,000 slots, its arguments and every running function's registers included.
    #[must_use]
    pub fn can_push(&self, count: usize) -> bool {
        self.vm.stack.len().saturating_add(count) <= MAX_SLOTS
    }

    /// Calls `function` with `arguments`, and returns its results, as counted references that the
    /// native function owns, as `lua_call` does (ADR-0053). The arguments are borrowed: the call
    /// counts its own references to them.
    ///
    /// The call runs in a loop of the interpreter inside this native function's call, so it counts
    /// as a nested call, and the 201st nested at once raises [`Error::CStackOverflow`]. A coroutine
    /// can't yield inside it: a yield raises [`Error::YieldAcrossBoundary`], as a yield inside
    /// `table.sort`'s comparator does in PUC-Rio Lua 5.5.1. The Lua function that called this native
    /// function stays a level of [`NativeCall::position`] inside it. No instruction makes the call,
    /// so it counts a work unit against the instruction limit, and one more for each four arguments
    /// (ADR-0107).
    ///
    /// # Example
    ///
    /// ```
    /// use lunite_vm::{Arenas, Error, NativeCall, Value, Vm};
    ///
    /// /// Calls its first argument with its second, twice, and returns the second result.
    /// fn twice(call: &mut NativeCall<'_>) -> Result<(), Error> {
    ///     let (function, argument) = (call.arguments()[0], call.arguments()[1]);
    ///     let once = call.call(function, &[argument])?;
    ///     let again = call.call(function, &once)?;
    ///     for value in once {
    ///         call.heap().release(value)?;
    ///     }
    ///     for value in again {
    ///         call.push(value)?;
    ///     }
    ///     Ok(())
    /// }
    ///
    /// /// Returns its argument plus one.
    /// fn next(call: &mut NativeCall<'_>) -> Result<(), Error> {
    ///     match call.arguments() {
    ///         [Value::Integer(n)] => call.push(Value::Integer(n + 1)),
    ///         _ => Ok(()),
    ///     }
    /// }
    ///
    /// # fn main() -> Result<(), Error> {
    /// let mut vm = Vm::with_seed(1)?;
    /// let twice = vm.heap_mut().create_native(twice)?;
    /// let next = vm.heap_mut().create_native(next)?;
    /// assert_eq!(vm.call(twice, &[next, Value::Integer(40)])?, [Value::Integer(42)]);
    /// # Ok(())
    /// # }
    /// ```
    ///
    /// # Errors
    ///
    /// Returns the error that stopped the call, which no protected call inside it caught. The
    /// frames it stopped stay on the stack until the native function returns, so that a protected
    /// call around the native's call that catches the error closes their `<close>` variables with
    /// it; a native function returns the error, as PUC-Rio's `lua_call` raises it. A native function
    /// that drops the error instead has those frames left without their `__close` calls, the next
    /// time it pushes, calls, or makes a request, or when it returns.
    pub fn call(&mut self, function: Value, arguments: &[Value]) -> Result<Vec<Value>, Error> {
        self.calling(|vm, caller| vm.plain_call(caller, function, arguments))
    }

    /// Makes `request` the one the call ends with, replacing the earlier one, whose message handler,
    /// if any, it releases.
    fn ask(&mut self, request: Request) -> Result<(), Error> {
        let settled = self.settle();
        let released = match self.request.replace(request) {
            Some(Request::Protected {
                handler: Some(handler),
                ..
            }) => self.vm.heap.release(handler),
            _ => Ok(()),
        };
        settled.and(released)
    }

    /// Ends the call with a protected call, as `pcall` and `xpcall` do (ADR-0051): once the native
    /// function returns `Ok`, the VM calls the first value it pushed with the others as arguments,
    /// and the call's results are then `true` and that call's results, or `false` and the error's
    /// value when it raised an error that a protected call catches, which every error but
    /// [`Error::StaleHandle`] and [`Error::InvalidCode`] is. Pushing no value calls `nil`.
    ///
    /// With `handler`, a counted reference that the call takes over, an error's value goes to it
    /// first, as to `xpcall`'s message handler: it is called where the error was raised, before any
    /// frame is left, and its first result is the error's new value. An error in the handler calls
    /// it again with that error's value, until 220 calls are nested, when the value becomes
    /// `error in error handling`, as in PUC-Rio Lua 5.5.1.
    ///
    /// A runtime error's value is its message string, with its position and variable, as PUC-Rio
    /// Lua 5.5.1's is, and an error value's is its own value, with `nil` replaced by
    /// `<no error object>` after the handler. When the system refuses the memory of the message,
    /// the value is `not enough memory` instead, or `nil` when it refuses even that string's. The
    /// callee runs as a frame of the interpreter's loop, and a protected call counts as a nested
    /// call: the 201st nested at once ends with `false` and `C stack overflow`. A coroutine can
    /// yield inside the callee, but not inside the handler.
    ///
    /// Asking again, or making another request, replaces the earlier request, releasing its
    /// handler. An error the native function returns cancels the request.
    ///
    /// The callee and its arguments are pushed copies, so they need room on the stack beside the
    /// native's own arguments; [`NativeCall::protected_call_of_arguments`] calls the arguments
    /// where they lie instead, as `pcall` and `xpcall` do (ADR-0069).
    ///
    /// # Example
    ///
    /// ```
    /// use lunite_vm::{Error, NativeCall, Value, Vm};
    ///
    /// /// Calls its first argument with the others in a protected call, as `pcall` does.
    /// fn pcall(call: &mut NativeCall<'_>) -> Result<(), Error> {
    ///     let arguments = call.arguments().to_vec();
    ///     for argument in arguments {
    ///         call.heap().increment(argument)?;
    ///         call.push(argument)?;
    ///     }
    ///     call.protected_call(None)
    /// }
    ///
    /// /// Raises its argument as an error.
    /// fn raise(call: &mut NativeCall<'_>) -> Result<(), Error> {
    ///     let value = call.arguments().first().copied().unwrap_or(Value::Nil);
    ///     call.heap().increment(value)?;
    ///     Err(Error::Value(value))
    /// }
    ///
    /// # fn main() -> Result<(), Error> {
    /// let mut vm = Vm::with_seed(1)?;
    /// let pcall = vm.heap_mut().create_native(pcall)?;
    /// let raise = vm.heap_mut().create_native(raise)?;
    /// let results = vm.call(pcall, &[raise, Value::Integer(42)])?;
    /// assert_eq!(results, [Value::Boolean(false), Value::Integer(42)]);
    /// # Ok(())
    /// # }
    /// ```
    ///
    /// # Errors
    ///
    /// Returns the error of releasing an earlier request's handler, which only a stale handle
    /// gives, and [`Error::StackOverflow`] or [`Error::OutOfMemory`] when the native pushed nothing
    /// and the stack can't hold the `nil` to call.
    pub fn protected_call(&mut self, handler: Option<Value>) -> Result<(), Error> {
        // With nothing pushed, the function called is `nil`, in a slot of its own.
        self.ask(Request::Protected {
            handler,
            called: Called::Pushed,
        })
        .and_then(|()| {
            if self.vm.stack.len() > self.first + self.count {
                Ok(())
            } else {
                self.push(Value::Nil)
            }
        })
    }

    /// Ends the call with a protected call of its own arguments, where they lie on the stack, as
    /// PUC-Rio Lua 5.5.1's `pcall` and `xpcall` make one (ADR-0069): once the native function
    /// returns `Ok`, the VM calls the first argument with the others, and then the values the
    /// native pushed, as arguments. Nothing is copied, so a protected call takes as many arguments
    /// as the stack has room for, where [`NativeCall::protected_call`] needs room for a copy of
    /// each. The results, the errors the call catches, and the rules of its message handler are
    /// those of [`NativeCall::protected_call`]. Without an argument or a value pushed, it calls
    /// `nil`.
    ///
    /// With `handler`, the index of an argument, counted from 0, that argument is the message
    /// handler: the call takes it out of the arguments at once, with its counted reference, and the
    /// values after it move down one slot, as PUC-Rio's `xpcall` moves them, so
    /// [`NativeCall::arguments`] no longer gives it. An index past the last argument gives no
    /// handler.
    ///
    /// Asking again, or making another request, replaces the earlier request, releasing its
    /// handler. An error the native function returns cancels the request.
    ///
    /// # Example
    ///
    /// ```
    /// use lunite_vm::{Error, NativeCall, Value, Vm};
    ///
    /// /// Calls its first argument with the arguments after its second, in a protected call whose
    /// /// message handler is its second, as `xpcall` does.
    /// fn xpcall(call: &mut NativeCall<'_>) -> Result<(), Error> {
    ///     call.protected_call_of_arguments(Some(1))
    /// }
    ///
    /// /// Raises its argument as an error.
    /// fn raise(call: &mut NativeCall<'_>) -> Result<(), Error> {
    ///     let value = call.arguments().first().copied().unwrap_or(Value::Nil);
    ///     call.heap().increment(value)?;
    ///     Err(Error::Value(value))
    /// }
    ///
    /// /// Returns its argument plus one.
    /// fn next(call: &mut NativeCall<'_>) -> Result<(), Error> {
    ///     match call.arguments() {
    ///         [Value::Integer(n)] => call.push(Value::Integer(n + 1)),
    ///         _ => Ok(()),
    ///     }
    /// }
    ///
    /// # fn main() -> Result<(), Error> {
    /// let mut vm = Vm::with_seed(1)?;
    /// let xpcall = vm.heap_mut().create_native(xpcall)?;
    /// let raise = vm.heap_mut().create_native(raise)?;
    /// let next = vm.heap_mut().create_native(next)?;
    /// let results = vm.call(xpcall, &[raise, next, Value::Integer(41)])?;
    /// assert_eq!(results, [Value::Boolean(false), Value::Integer(42)]);
    /// # Ok(())
    /// # }
    /// ```
    ///
    /// # Errors
    ///
    /// Returns the error of releasing an earlier request's handler, which only a stale handle
    /// gives, and [`Error::StackOverflow`] or [`Error::OutOfMemory`] when the call has no argument
    /// left and pushed nothing, and the stack can't hold the `nil` to call.
    pub fn protected_call_of_arguments(&mut self, handler: Option<usize>) -> Result<(), Error> {
        // The frames of a failed plain call lie above the values pushed, so they go before any
        // value moves.
        let settled = self.settle();
        let handler = handler
            .filter(|&index| index < self.count)
            .and_then(|index| self.vm.stack.remove(self.first + index))
            .inspect(|_| self.count -= 1);
        settled
            .and(self.ask(Request::Protected {
                handler,
                called: Called::Arguments,
            }))
            .and_then(|()| {
                if self.vm.stack.len() > self.first {
                    Ok(())
                } else {
                    self.push(Value::Nil)
                }
            })
    }

    /// Ends the call with a resume of the coroutine `thread`, as `coroutine.resume` does
    /// (ADR-0053): once the native function returns `Ok`, the coroutine runs with the values the
    /// native pushed, and the call's results are then `true` and the values the coroutine yields or
    /// returns, or `false` and the error's value when an error that no protected call in it caught
    /// ended it, or when it can't be resumed: `cannot resume non-suspended coroutine` for one that
    /// is running or that resumed the one running, `cannot resume dead coroutine`,
    /// `C stack overflow` once 200 calls are nested, `too many arguments to resume`, and
    /// `too many results to resume`, as PUC-Rio Lua 5.5.1 gives them. An internal error passes
    /// through to the host, and leaves the coroutine dead.
    ///
    /// # Example
    ///
    /// ```
    /// use lunite_vm::{Arenas, Error, NativeCall, Value, Vm};
    ///
    /// /// Resumes its first argument, a coroutine, with the others.
    /// fn resume(call: &mut NativeCall<'_>) -> Result<(), Error> {
    ///     let arguments = call.arguments().to_vec();
    ///     for &argument in &arguments[1..] {
    ///         call.heap().increment(argument)?;
    ///         call.push(argument)?;
    ///     }
    ///     match arguments[0] {
    ///         Value::Thread(thread) => call.resume(thread),
    ///         _ => Ok(()),
    ///     }
    /// }
    ///
    /// /// Yields its arguments.
    /// fn yield_values(call: &mut NativeCall<'_>) -> Result<(), Error> {
    ///     let arguments = call.arguments().to_vec();
    ///     for argument in arguments {
    ///         call.heap().increment(argument)?;
    ///         call.push(argument)?;
    ///     }
    ///     call.yield_values()
    /// }
    ///
    /// # fn main() -> Result<(), Error> {
    /// let mut vm = Vm::with_seed(1)?;
    /// let resume = vm.heap_mut().create_native(resume)?;
    /// let body = vm.heap_mut().create_native(yield_values)?;
    /// let coroutine = vm.heap_mut().create_thread(body)?;
    /// // The coroutine's function yields what the first resume passes, and returns what the next
    /// // one passes.
    /// let first = vm.call(resume, &[coroutine, Value::Integer(1)])?;
    /// assert_eq!(first, [Value::Boolean(true), Value::Integer(1)]);
    /// let second = vm.call(resume, &[coroutine, Value::Integer(2)])?;
    /// assert_eq!(second, [Value::Boolean(true), Value::Integer(2)]);
    /// vm.heap_mut().release(coroutine)?;
    /// # Ok(())
    /// # }
    /// ```
    ///
    /// # Errors
    ///
    /// Returns the error of releasing an earlier request's handler, which only a stale handle
    /// gives.
    pub fn resume(&mut self, thread: Handle) -> Result<(), Error> {
        self.ask(Request::Resume(thread))
    }

    /// Ends the call with a resume of the coroutine `thread`, as a function that `coroutine.wrap`
    /// made does, PUC-Rio Lua 5.5.1's `auxwrap` (ADR-0065): once the native function returns `Ok`,
    /// the coroutine runs with the values the native pushed, and the call's results are then the
    /// values the coroutine yields or returns, without the `true` that [`NativeCall::resume`] gives
    /// before them.
    ///
    /// Where [`NativeCall::resume`] would give `false` and an error, the call raises the error
    /// instead. A coroutine that an error ended, now or before, is closed first, as
    /// [`NativeCall::close_thread`] closes it: its pending `<close>` variables get the error, and
    /// the close's error, which an error in a `__close` replaces, is the one raised. An error that
    /// is a string gets the chunk and line of the Lua function that called this native function
    /// and `: ` before it, as `luaL_where(L, 1)` writes them, unless it is a memory error
    /// ([`Error::OutOfMemory`]) that no `__close` replaced; an error of any other type is raised as
    /// it is. So a coroutine that raises `"oops"` at line 2 of `main.lit`, wrapped and called at
    /// line 5, raises `main.lit:5: main.lit:2: oops`, and one called again once it is dead raises
    /// `main.lit:5: cannot resume dead coroutine`.
    ///
    /// # Errors
    ///
    /// Returns the error of releasing an earlier request's handler, which only a stale handle
    /// gives.
    pub fn resume_wrapped(&mut self, thread: Handle) -> Result<(), Error> {
        self.ask(Request::Wrap(thread))
    }

    /// Ends the call with a yield of the running coroutine, as `coroutine.yield` does (ADR-0053):
    /// once the native function returns `Ok`, the coroutine is suspended, the native function that
    /// resumed it returns `true` and the values this one pushed, and this call's results are the
    /// values of the next resume. The yield raises [`Error::YieldOutsideCoroutine`] on the main
    /// thread, and [`Error::YieldAcrossBoundary`] while a plain call, a finalizer, a message
    /// handler, or the `__close` calls of an error or a close run in the coroutine, as PUC-Rio Lua
    /// 5.5.1's does.
    ///
    /// # Errors
    ///
    /// Returns the error of releasing an earlier request's handler, which only a stale handle
    /// gives.
    pub fn yield_values(&mut self) -> Result<(), Error> {
        self.ask(Request::Yield)
    }

    /// Ends the call with a close of the coroutine `thread`, as `coroutine.close` does (ADR-0053):
    /// once the native function returns `Ok`, the coroutine's pending `<close>` variables close,
    /// the last opened first, each `__close` getting the error that ended the coroutine, or `nil`,
    /// and the call's results are `true`, or `false` and the error, which an error in a `__close`
    /// replaces. The coroutine is then dead. Closing the running coroutine ends it, and the native
    /// function that resumed it gets the results. Closing a coroutine that resumed the running one
    /// raises [`Error::CloseNormal`], as PUC-Rio Lua 5.5.1's does, and closing the main thread's
    /// object raises [`Error::CloseMain`] on the main thread, and [`Error::CloseNormal`] inside a
    /// coroutine (ADR-0065).
    ///
    /// # Errors
    ///
    /// Returns the error of releasing an earlier request's handler, which only a stale handle
    /// gives.
    pub fn close_thread(&mut self, thread: Handle) -> Result<(), Error> {
        self.ask(Request::Close(thread))
    }

    /// Returns where the coroutine `thread` is in its life, as [`Vm::thread_status`] does.
    ///
    /// # Errors
    ///
    /// Returns [`Error::StaleHandle`] when `thread` names no live thread.
    pub fn thread_status(&self, thread: Handle) -> Result<ThreadStatus, Error> {
        self.vm.thread_status(thread)
    }

    /// Returns whether the thread `thread` could yield, as [`Vm::is_yieldable`] does.
    ///
    /// # Errors
    ///
    /// Returns [`Error::StaleHandle`] when `thread` names no live thread.
    pub fn is_yieldable(&self, thread: Handle) -> Result<bool, Error> {
        self.vm.is_yieldable(thread)
    }

    /// Returns the coroutine that this call runs in, or `None` when it runs in the main thread, as
    /// PUC-Rio Lua 5.5.1's `lua_pushthread` tells them apart.
    #[must_use]
    pub const fn running_coroutine(&self) -> Option<Handle> {
        self.vm.running
    }

    /// Returns the main thread's object, as [`Vm::main_thread`] does.
    ///
    /// # Errors
    ///
    /// Returns the errors of [`Vm::main_thread`].
    pub fn main_thread(&mut self) -> Result<Value, Error> {
        self.vm.main_thread()
    }

    /// Returns the chunk and line that the Lua function `level` levels up is running, as PUC-Rio
    /// Lua 5.5.1's `luaL_where` finds them for `error` and the library's argument errors: level 1
    /// is the function that called this native function, level 2 the one that called that, and so
    /// on. Returns `None` for level 0, which is this function, for a level that is a native
    /// function, such as `pcall` below the function it called, or the host, and past the last. Each
    /// level past the first counts a work unit, up to the levels of the stack.
    #[must_use]
    pub fn position(&self, level: usize) -> Option<Position> {
        // The frames of a plain call that failed are above this function's levels.
        let frames = self
            .failed
            .map_or(self.vm.frames.len(), |(_, frames)| frames);
        let below = self.vm.frames.get(..frames).unwrap_or(&[]);
        // Each frame is a level, and so may be a native function above it.
        let levels = below.len().saturating_mul(2).saturating_add(1);
        self.vm.heap.work.add(level.saturating_sub(1).min(levels));
        position_at_level(&self.vm.heap, below, self.caller, level)
    }

    /// Returns the owner that [`Heap::set_owner`] gave the closest Lua function on the stack: the
    /// one that called this native function, or, when native functions such as `pcall` called one
    /// another down to this one, the one that called the first of them. In a coroutine that runs
    /// only native functions, it is the closest Lua function of the thread that resumed the
    /// coroutine. Returns `None` when that function has no owner, or the host made the call.
    #[must_use]
    pub fn caller_owner(&self) -> Option<Owner> {
        self.vm.owner_of(self.caller, self.failed)
    }

    /// Reads the levels of the stack of the thread `thread`, or of the running thread for `None`,
    /// as `debug.getinfo`, `debug.getlocal`, `debug.setlocal`, and `debug.traceback` number them
    /// (ADR-0072): level 0 of the running thread is this native function, level 1 the function
    /// that called it, and so on down, to the host's level at the bottom of the main thread. A
    /// coroutine that yielded starts with `coroutine.yield`, and one that an error ended keeps the
    /// levels it had when the error left it. It counts a work unit for each frame and each native
    /// function's call it looks at, and makes room for the levels first.
    ///
    /// # Errors
    ///
    /// Returns [`Error::StaleHandle`] when `thread` names no live thread,
    /// [`Error::InstructionLimit`] when the work units would pass the instruction limit, and
    /// [`Error::MemoryLimit`] or [`Error::OutOfMemory`] when there is no room for the levels.
    pub fn stack_levels(&mut self, thread: Option<Handle>) -> Result<StackLevels, Error> {
        self.vm.stack_levels(thread, self.caller, self.failed)
    }

    /// Returns what `debug.getinfo` gives of level `level` of `levels`, which
    /// [`NativeCall::stack_levels`] read in this call, or `None` past the last level.
    ///
    /// # Errors
    ///
    /// Returns [`Error::MemoryLimit`] or [`Error::OutOfMemory`] when there is no room for the copy
    /// of a name of more than 1,024 bytes (ADR-0109).
    pub fn level_info(
        &mut self,
        levels: &StackLevels,
        level: usize,
    ) -> Result<Option<Info>, Error> {
        self.vm.level_info(levels, level)
    }

    /// Returns the name and the value, without a counted reference of its own, of local `n` of
    /// level `level` of `levels`, as `debug.getlocal` gives them, with locals counted from 0
    /// (ADR-0072): a Lua function's locals active where it runs, then `(temporary)` for each
    /// register above them, and `(vararg)` for its extra argument −`n` for a negative `n`; a
    /// native function's arguments and the values it pushed, as `(C temporary)`. A function-wide
    /// local that no assignment has reached reads as `nil`. Returns `None` for a local the level
    /// doesn't have.
    ///
    /// # Errors
    ///
    /// Returns [`Error::MemoryLimit`] or [`Error::OutOfMemory`] when there is no room for the copy
    /// of a name of more than 1,024 bytes (ADR-0109).
    pub fn local(
        &mut self,
        levels: &StackLevels,
        level: usize,
        n: i64,
    ) -> Result<Option<(Box<str>, Value)>, Error> {
        self.vm.level_local(levels, level, n)
    }

    /// Sets local `n` of level `level` of `levels`, as [`NativeCall::local`] numbers them, to
    /// `value`, which its slot then holds a counted reference to, as `debug.setlocal` does, and
    /// returns its name; or returns `None` and changes nothing for a local the level doesn't have.
    ///
    /// # Errors
    ///
    /// Returns [`Error::StaleHandle`] when `value` names no live object, and the errors of
    /// [`NativeCall::local`].
    pub fn set_local(
        &mut self,
        levels: &StackLevels,
        level: usize,
        n: i64,
        value: Value,
    ) -> Result<Option<Box<str>>, Error> {
        self.vm.set_level_local(levels, level, n, value)
    }

    /// Returns the name and the value, without a counted reference of its own, of upvalue `n`,
    /// counted from 0, of `function`, as `debug.getupvalue` gives them: a Lua function's upvalue
    /// with its name, or `(no name)` when its debug information has none, and a native function's
    /// with an empty name. Returns `None` for an upvalue the function doesn't have, and for a value
    /// that isn't a function.
    ///
    /// # Errors
    ///
    /// Returns [`Error::MemoryLimit`] or [`Error::OutOfMemory`] when there is no room for the copy
    /// of a name of more than 1,024 bytes (ADR-0109).
    pub fn function_upvalue(
        &mut self,
        function: Value,
        n: usize,
    ) -> Result<Option<(Box<str>, Value)>, Error> {
        self.vm.function_upvalue(function, n)
    }

    /// Sets upvalue `n`, counted from 0, of `function` to `value`, which the upvalue then holds a
    /// counted reference to, as `debug.setupvalue` does, and returns its name, as
    /// [`NativeCall::function_upvalue`] gives it; or returns `None` and changes nothing for an
    /// upvalue the function doesn't have, or a value that isn't a function. Every closure that
    /// shares the upvalue sees the new value.
    ///
    /// # Errors
    ///
    /// Returns [`Error::StaleHandle`] when `value` names no live object, and the errors of
    /// [`NativeCall::function_upvalue`].
    pub fn set_function_upvalue(
        &mut self,
        function: Value,
        n: usize,
        value: Value,
    ) -> Result<Option<Box<str>>, Error> {
        self.vm.set_function_upvalue(function, n, value)
    }

    /// Sets the hook of the thread `thread`, or of the running thread for `None`, to `hook`, as
    /// `debug.sethook` does (ADR-0072): a hook with no events is none, and its count starts again.
    /// A coroutine made afterward by the running thread gets its events and its count, but not its
    /// function. The thread holds a counted reference to the function.
    ///
    /// # Errors
    ///
    /// Returns [`Error::StaleHandle`] when `thread` names no live thread, or the hook's function
    /// no live object.
    pub fn set_hook(&mut self, thread: Option<Handle>, hook: HookSpec) -> Result<(), Error> {
        self.vm.set_hook(thread, hook)
    }

    /// Returns the hook of the thread `thread`, or of the running thread for `None`, as
    /// `debug.gethook` gives it, with its function without a counted reference of its own, or
    /// `None` when it has no events.
    ///
    /// # Errors
    ///
    /// Returns [`Error::StaleHandle`] when `thread` names no live thread.
    pub fn hook(&self, thread: Option<Handle>) -> Result<Option<HookSpec>, Error> {
        self.vm.hook_of(thread)
    }

    /// Returns whether an error this native function raises now would leave the script, so that
    /// only the host would see it: no protected call, finalizer, or coroutine of the script would
    /// catch it, as on the main thread or in a task's coroutine, whose error the host gets. A
    /// native function asks before it works out a hint, which an error that leaves the script
    /// carries in [`RuntimeError::hint`], as the VM gathers one for an instruction's error
    /// (ADR-0056).
    #[must_use]
    pub fn error_leaves_script(&self) -> bool {
        self.vm.error_leaves_script()
    }

    /// Returns the frames that the error of the plain call which failed last left, the innermost
    /// first, and forgets them, as [`Vm::take_traceback`] does for the host: none when a protected
    /// call, a finalizer, or a coroutine of the script would catch the error. An error that this
    /// native function returns after that gets the frames of the calls in progress here, unless it
    /// gives the error its frames back with [`NativeCall::set_traceback`].
    pub fn take_traceback(&mut self) -> Vec<TraceFrame> {
        self.vm.take_traceback()
    }

    /// Gives the error that this native function returns the frames `frames`, in place of those of
    /// the calls in progress here, when the error leaves the script: the frames that
    /// [`NativeCall::take_traceback`] took, for the same error made anew. An empty list changes
    /// nothing. An error that the function returns as [`NativeCall::call`] gave it keeps its frames
    /// without this call.
    pub fn set_traceback(&mut self, frames: Vec<TraceFrame>) {
        self.traceback = frames;
    }

    /// Returns the hint "did you mean" with the string key closest to `name` among the keys of the
    /// tables in `tables`: one or two edits away, and fewer edits away than `name` has bytes, the
    /// fewest edits first, then the lowest in byte order, as the VM's hint for a global or a field
    /// finds one, though a candidate may be any string, such as a module's name with dots in it. A
    /// name longer than 64 bytes, or more than 1,000 keys in all, gives none (ADR-0071). A value
    /// that isn't a table adds no key. It changes nothing in the state: no count, no counted byte,
    /// and no work unit.
    #[must_use]
    pub fn did_you_mean(&self, name: &[u8], tables: &[Value]) -> Option<Hint> {
        self.vm.closest_key(name, tables)
    }
}

impl Vm {
    /// Calls `function` with `arguments` for a native function that the frame `caller` called, in a
    /// loop of the interpreter of its own, as [`NativeCall::call`] describes: the caller's frame
    /// waits in the list of suspended frames meanwhile, so that it stays a level of the positions
    /// inside the call. It counts a work unit, as the instruction of a call does, because native
    /// functions that call each other, such as a `tostring` that is its own `__tostring`, run none
    /// (ADR-0107).
    pub(super) fn plain_call(
        &mut self,
        caller: &Frame,
        function: Value,
        arguments: &[Value],
    ) -> Result<Vec<Value>, Error> {
        if self.nested >= MAX_NESTED {
            return Err(Error::CStackOverflow);
        }
        let (func, frames, nested) = (self.stack.len(), self.frames.len(), self.nested);
        let ready = self.place_call(caller, function, arguments);
        self.nested += 1;
        let results = ready.and_then(|kind| self.run(func, arguments.len(), kind));
        self.nested = nested;
        if results.is_ok() {
            self.frames.truncate(frames);
        }
        results
    }

    /// Puts `function` and `arguments` on top of the stack for a plain call, and `caller`'s frame
    /// in the list of suspended frames, and returns the kind of the call. It counts the call's work
    /// units. It is a function of its own so that its frame isn't on the native stack during the
    /// call.
    #[inline(never)]
    fn place_call(
        &mut self,
        caller: &Frame,
        function: Value,
        arguments: &[Value],
    ) -> Result<Kind, Error> {
        self.heap.work.add(1 + value_units(arguments.len()));
        // A Lua function's frame waits below the call; the host's place has no frame.
        let (kind, waiting) = if caller.kind == Kind::Base {
            (Kind::Host, Ok(()))
        } else {
            let suspended = self.frames.len() + 1;
            let reserved = self.heap.with_room(|heap| {
                meter::reserve(
                    &mut self.frames,
                    suspended,
                    MAX_SLOTS,
                    FRAME_CHARGE,
                    &mut heap.meter,
                )
            });
            (Kind::Plain, reserved.map(|()| self.frames.push(*caller)))
        };
        waiting
            .and_then(|()| {
                std::iter::once(&function)
                    .chain(arguments)
                    .try_for_each(|&value| {
                        self.heap
                            .increment(value)
                            .and_then(|()| self.stack.push(value, &mut self.heap))
                    })
            })
            .map(|()| kind)
    }
}
