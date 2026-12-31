//! The error type of the embedding API, and its conversions from the VM's errors and back: an
//! error that reaches the host becomes an [`Error`], and an `Error` that a Rust function returns
//! becomes the error the script that called it gets. It is a module of its own so that every part
//! of the API that fails can name it.

use std::convert::identity;
use std::fmt;
use std::rc::Rc;

use lunite_package::GraphError;
use lunite_vm::{Heap, Hint, Lossy, NativeCall, Position, TraceFrame};

use crate::copies::{charge, copy};
use crate::state::{Access, Shared};
use crate::{ErrorKind, Value};

/// An error from the embedding API.
///
/// A message is bytes, as Lua's strings are, since a syntax error's message quotes the source,
/// which need not be valid UTF-8; `Display` writes any byte that isn't as U+FFFD.
///
/// A Rust function returns one to raise an error in the script that called it: a
/// [`RuntimeError`] as the script would have raised it, or any other error as the string of its
/// message. [`Error::runtime`] makes one with a message of the function's own.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub enum Error {
    /// A chunk that didn't compile, with PUC-Rio Lua 5.5.1's message for its first error, as `load`
    /// returns it: the chunk's name and line before the message, such as
    /// `input:1: unexpected symbol near '='`, or `C stack overflow` alone for nesting too deep.
    Syntax(Vec<u8>),
    /// An error that a script raised and nothing in it caught: its message, where it points in the
    /// source, its hint, and its Lua value, as [`RuntimeError`] describes. `Display` writes the
    /// message alone. The error is boxed, so a `Result` with an `Error` stays small. A script
    /// decides how long its parts are, so an error whose parts have no room under the memory limit
    /// becomes [`Error::Limit`], and one whose parts the system refuses [`Error::Memory`]
    /// (ADR-0109).
    Runtime(Box<RuntimeError>),
    /// The system refused an allocation: PUC-Rio Lua 5.5.1's `not enough memory`, which a script's
    /// `pcall` catches, but which reaches the host as this error, not as a runtime error.
    Memory,
    /// A limit of the state's [`Limits`](crate::Limits) stopped the script, as [`Limit`] names it.
    /// No protected call, coroutine, or finalizer in the script catches it, and no message handler
    /// or `__close` runs for it (ADR-0014: the VM is the sandbox; ADR-0059). The state is ready for
    /// another call afterward. A Rust function that gets one from a call it makes returns it, so
    /// that it stops the script that called the function too.
    Limit(Limit),
    /// An error that only a bug in Lunite, or code that breaks the bytecode's rules, raises,
    /// such as a handle to an object that was freed. No protected call catches it. `Display`
    /// writes the VM's message, such as
    /// `internal error: the code breaks a rule of the bytecode verifier`.
    Internal(ErrorKind),
    /// A Lua value of a type that the Rust type asked for can't hold, such as a string where a
    /// `bool` was asked for.
    FromLua {
        /// The Lua type of the value, as `type` names it, such as `string`.
        from: &'static str,
        /// The Rust type asked for, such as `bool`, or `Vec` for any `Vec` but `Vec<u8>`.
        to: &'static str,
    },
    /// A handle used after its state was dropped (ADR-0034).
    StateDropped,
    /// A handle used with a state other than its own.
    WrongState,
    /// A userdata's Rust value, of the [`UserData`](crate::UserData) type with this
    /// [`NAME`](crate::UserData::NAME), borrowed while it was borrowed already: mutably, or at
    /// all for a mutable borrow, as a method that is running borrows it.
    Borrowed(&'static str),
    /// A script called `os.exit`, which ends no process: the host decides what to do (ADR-0068).
    /// As a limit's error, no protected call catches it, and no message handler or `__close` runs
    /// for it, and a Rust function that gets one from a call returns it. `Display` writes
    /// `the script exited with status 3`.
    Exit {
        /// The status: 0 for `os.exit(true)` or no argument, 1 for `os.exit(false)`, or the low
        /// 32 bits of the integer given, as C's `exit` takes it.
        status: i32,
        /// Whether the script asked for the state to be closed first, which `os.exit`'s second
        /// argument says: a host that ends its process then drops the [`Lua`](crate::Lua) first,
        /// so that its finalizers run, as `lua_close` runs them.
        close: bool,
    },
    /// The host's output sink stopped the script, by returning `ControlFlow::Break` for something
    /// the script wrote ([`Lua::set_output_sink`](crate::Lua::set_output_sink)). As a limit's
    /// error, no protected call catches it, and no message handler or `__close` runs for it, and a
    /// Rust function that gets one from a call returns it (ADR-0079: an output sink may stop the
    /// script). `Display` writes `the host stopped the script`.
    Stopped,
    /// Script crates that make no module graph, or that
    /// [`Lua::add_packages`](crate::Lua::add_packages) and
    /// [`Lua::add_module`](crate::Lua::add_module) can't put in a state beside the host's modules,
    /// because one name means both. `Display` writes the graph's message, and
    /// [`GraphError::hint`] says how to fix a name.
    Packages(Box<GraphError>),
    /// A second module graph for a state, which takes one.
    PackagesInstalled,
    /// A [`Chunk::package`](crate::Chunk::package) that names no script crate of the state.
    UnknownPackage,
}

impl From<GraphError> for Error {
    fn from(error: GraphError) -> Self {
        Self::Packages(Box::new(error))
    }
}

impl Error {
    /// Returns a runtime error with `message`, for a Rust function to return: the script that
    /// called it gets the message's string as the error's value, as `error(message, 0)` raises
    /// one, with no chunk or line before it.
    ///
    /// ```
    /// use lunite::{Error, Lua, Options};
    ///
    /// # fn main() -> Result<(), Error> {
    /// let mut lua = Lua::new(Options::default())?;
    /// let check = lua.create_function(|_, id: i64| {
    ///     if id < 0 { Err(Error::runtime("negative id")) } else { Ok(id) }
    /// })?;
    /// lua.globals()?.raw_set(&mut lua, "check", check)?;
    /// let caught: String = lua.load("local ok, e = pcall(check, -1) return e").eval()?;
    /// assert_eq!(caught, "negative id");
    /// # Ok(())
    /// # }
    /// ```
    pub fn runtime(message: impl Into<Vec<u8>>) -> Self {
        let message = message.into();
        Self::Runtime(Box::new(RuntimeError {
            value: Value::String(message.clone()),
            message,
            location: None,
            hint: None,
            traceback: Vec::new(),
            raised: None,
        }))
    }
}

/// A runtime error that reached the host: its message, unchanged from what a script that caught
/// it would see, and beside it, where the error points in the source, a hint, which is a likely fix
/// (ADR-0029: runtime errors with their source line, a caret, and a hint; ADR-0056), the frames the
/// error left (ADR-0084), and its Lua value.
///
/// The struct may gain fields, so a host reads its fields and never builds one; a Rust function
/// that raises an error of its own returns [`Error::runtime`].
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct RuntimeError {
    /// The message as PUC-Rio's `lua` writes it: the message of an error that an instruction
    /// raised, such as `main.lit:3: attempt to index a nil value (global 'config')`; a string or a
    /// number that `error` raised; or `(error object is a table value)` for any other value.
    pub message: Vec<u8>,
    /// Where the error points, for an error that an instruction raised: the expression whose
    /// value the message names, such as `pirnt` in `pirnt("hi")`, or else the whole failing
    /// expression, such as `a < b`. An error that `error` or a library function raised has none.
    pub location: Option<Location>,
    /// A likely fix, when Lunite can work one out, such as ``did you mean `print`?``. The VM
    /// works it out only for an error that no protected call, coroutine, or finalizer in the
    /// script can catch, so a script that catches its errors never pays for one (ADR-0056).
    pub hint: Option<String>,
    /// The frames that the error left, the innermost first: the calls that were in progress when it
    /// was raised, each with its chunk, line, and function, as [`TraceFrame`] describes. They are
    /// the lines that `debug.traceback` gives at that point, without its last, `[C]: in ?`, which
    /// stands for the host, and a host gets them without granting scripts the `debug` library.
    ///
    /// An error that `error`, a library function, or a Rust function raised has frames too, the
    /// first of them that function's own, so the first frame with a line says where the script
    /// raised it. A stack of more than 22 levels, the host's included, gives the first 10 and the
    /// last 11.
    ///
    /// Empty for an error that no call raised, such as [`Error::runtime`]'s before a script gets
    /// it, and for one that a protected call, a coroutine, or a finalizer of the script would have
    /// caught, which a Rust function may get from a call it makes. An error that a Rust function
    /// returns as it got it keeps its frames.
    ///
    /// ```
    /// use lunite::{Error, Lua, Options};
    ///
    /// # fn main() -> Result<(), Error> {
    /// let mut lua = Lua::new(Options::default())?;
    /// let script = "local function check(n)\n  assert(n > 0, 'too small')\nend\ncheck(0)";
    /// if let Err(Error::Runtime(error)) = lua.load(script).name("@main.lit").exec() {
    ///     let frames: Vec<String> = error.traceback.iter().map(ToString::to_string).collect();
    ///     assert_eq!(
    ///         frames,
    ///         [
    ///             "[C]: in global 'assert'",
    ///             "main.lit:2: in local 'check'",
    ///             "main.lit:4: in main chunk",
    ///         ]
    ///     );
    ///     // The error has no location, but its first frame with a line says where it was raised.
    ///     assert_eq!(error.location, None);
    ///     assert_eq!(error.traceback.iter().find_map(|frame| frame.line), Some(2));
    /// }
    /// # Ok(())
    /// # }
    /// ```
    pub traceback: Vec<TraceFrame>,
    /// The error's Lua value, as a protected call in the script would get it: the value that
    /// `error` raised, such as a table, or the message's string for any other error.
    pub value: Value,
    /// The VM's error, for one that an instruction or the VM raised, which keeps its kind; `None`
    /// for an error value.
    raised: Option<ErrorKind>,
}

impl RuntimeError {
    /// Returns the error's kind, such as [`ErrorKind::NotCallable`] for a call of `nil`, for an
    /// error that an instruction or the VM raised; `None` for an error value that `error`, a
    /// library function, or a Rust function raised.
    ///
    /// ```
    /// use lunite::{Error, ErrorKind, Lua, Options};
    ///
    /// # fn main() -> Result<(), Error> {
    /// let mut lua = Lua::new(Options::default())?;
    /// if let Err(Error::Runtime(error)) = lua.load("local f f()").exec() {
    ///     assert_eq!(error.kind(), Some(&ErrorKind::NotCallable("nil")));
    /// }
    /// if let Err(Error::Runtime(error)) = lua.load("error('boom')").exec() {
    ///     assert_eq!(error.kind(), None);
    /// }
    /// # Ok(())
    /// # }
    /// ```
    #[must_use]
    pub fn kind(&self) -> Option<&ErrorKind> {
        self.raised.as_ref().map(ErrorKind::kind)
    }
}

/// Where a runtime error points: a span of a chunk's source, and the line it is on.
///
/// The struct may gain fields, so a host reads its fields and never builds one.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct Location {
    /// The chunk's name, as [`Chunk::name`](crate::Chunk::name) gave it, such as `@main.lit`, or
    /// the source itself, cut to 60 bytes, for a chunk without a name.
    pub chunk: Vec<u8>,
    /// The line, counted from 1, of the instruction that raised the error.
    pub line: u32,
    /// The offset in the chunk's source of the span's first byte.
    pub start: usize,
    /// The offset in the chunk's source just past the span's last byte.
    pub end: usize,
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Syntax(message) => write!(f, "{}", Lossy(message)),
            Self::Runtime(error) => write!(f, "{}", Lossy(&error.message)),
            Self::Memory => f.write_str("not enough memory"),
            Self::Limit(limit) => write!(f, "{limit}"),
            // The VM's message for an internal error starts with `internal error:` already.
            Self::Internal(kind) => write!(f, "{kind}"),
            Self::FromLua { from, to } => write!(f, "can't convert a {from} value to {to}"),
            Self::StateDropped => f.write_str("the value's state was dropped"),
            Self::WrongState => f.write_str("the value belongs to another state"),
            Self::Borrowed(name) => write!(f, "the {name} value is already borrowed"),
            Self::Exit { status, .. } => write!(f, "the script exited with status {status}"),
            Self::Stopped => f.write_str("the host stopped the script"),
            Self::Packages(error) => write!(f, "{error}"),
            Self::PackagesInstalled => f.write_str("the state has a module graph already"),
            Self::UnknownPackage => f.write_str("the state has no such script crate"),
        }
    }
}

impl std::error::Error for Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Internal(kind) => Some(kind),
            Self::Packages(error) => Some(error.as_ref()),
            _ => None,
        }
    }
}

/// A limit that stopped a script, with the value it was set to.
///
/// Its text is the VM's message, which names the setting that raises the limit, such as
/// `memory limit of 1048576 bytes reached (Limits::memory)` (ADR-0075).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Limit {
    /// The memory limit, in bytes: an allocation would have taken the bytes the state counts past
    /// it, even after a loop collection.
    Memory(u64),
    /// The instruction limit of one call from the host: the call had run that many instructions
    /// and work units, and the next would have passed it.
    Instructions(u64),
}

impl Limit {
    /// Returns the VM's error for the limit.
    const fn kind(self) -> ErrorKind {
        match self {
            Self::Memory(limit) => ErrorKind::MemoryLimit { limit },
            Self::Instructions(limit) => ErrorKind::InstructionLimit { limit },
        }
    }
}

impl fmt::Display for Limit {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.kind())
    }
}

/// A failure inside an operation: the VM's error, which becomes the API's once the operation is
/// done and the heap is free to convert it, or the API's own.
#[derive(Debug)]
pub(crate) enum Fault {
    /// An error of the VM.
    Vm(ErrorKind),
    /// An error of the API, such as a handle used with another state.
    Api(Error),
}

impl Fault {
    /// Returns the failure as the API's error, converting the VM's error, which left the frames
    /// that `access`, the state's part that ran the operation, gives.
    pub(crate) fn into_error<A>(self, shared: &Rc<Shared>, access: &mut A) -> Error
    where
        A: Access + ?Sized,
    {
        match self {
            Self::Vm(error) => {
                let traceback = access.take_traceback();
                convert(shared, access.heap(), error, traceback)
            }
            Self::Api(error) => error,
        }
    }
}

/// Returns the VM's `error`, which reached the host after leaving the frames of `traceback`, as the
/// API's error. The counted reference of an error value becomes the handle in
/// [`RuntimeError::value`].
///
/// A script decides how long an error's message is, so the copies of a long one need room under the
/// memory limit (ADR-0109: the memory limit bounds the process). Without it, the host gets the
/// error of the limit, or of the system, in the message's place.
pub(crate) fn convert(
    shared: &Rc<Shared>,
    heap: &mut Heap,
    error: ErrorKind,
    traceback: Vec<TraceFrame>,
) -> Error {
    match error {
        ErrorKind::Value(value) => thrown(shared, heap, value, traceback),
        ErrorKind::Syntax(message) => Ok(Error::Syntax(message.into_vec())),
        other => plain(other).or_else(|error| raised(heap, error, traceback)),
    }
    .unwrap_or_else(refused)
}

/// Returns the VM's `error`, of an operation that runs no script, as the API's error: the system or
/// a limit refused something, or Lunite has a bug.
pub(crate) fn refused(error: ErrorKind) -> Error {
    plain(error).unwrap_or_else(Error::Internal)
}

/// Returns the VM's `error` as the API's error when its kind says all of it: not enough memory, a
/// limit's error, `os.exit`'s, that of a sink that stopped the script, or an internal error. Gives
/// back any other error, which has a message.
fn plain(error: ErrorKind) -> Result<Error, ErrorKind> {
    match error.kind() {
        ErrorKind::OutOfMemory => Ok(Error::Memory),
        &ErrorKind::MemoryLimit { limit } => Ok(Error::Limit(Limit::Memory(limit))),
        &ErrorKind::InstructionLimit { limit } => Ok(Error::Limit(Limit::Instructions(limit))),
        &ErrorKind::Exit { status, close } => Ok(Error::Exit { status, close }),
        ErrorKind::Stopped => Ok(Error::Stopped),
        kind if kind.is_internal() => Ok(Error::Internal(error)),
        _ => Err(error),
    }
}

/// Returns the runtime error of `value`, a counted reference that the caller owned, which a script
/// raised, or the error of a copy that has no room.
fn thrown(
    shared: &Rc<Shared>,
    heap: &mut Heap,
    value: lunite_vm::Value,
    traceback: Vec<TraceFrame>,
) -> Result<Error, ErrorKind> {
    Value::from_owned(shared, heap, value).and_then(|owned| {
        match &owned {
            Value::String(bytes) => copy(heap, bytes),
            // The text of any other value names its type or writes a number.
            _ => Ok(heap.error_text(&ErrorKind::Value(value))),
        }
        .map(|message| {
            Error::Runtime(Box::new(RuntimeError {
                message,
                location: None,
                hint: None,
                traceback,
                value: owned,
                raised: None,
            }))
        })
    })
}

/// Returns the VM's `error`, which has a message, as a runtime error, with the location and the
/// hint of an error that an instruction raised, or the error of a copy that has no room.
fn raised(
    heap: &mut Heap,
    error: ErrorKind,
    traceback: Vec<TraceFrame>,
) -> Result<Error, ErrorKind> {
    heap.text(&error)
        .and_then(|message| {
            // The message once more as the error's value, the chunk's name, and the hint's words.
            let context = error.as_runtime();
            let position = context.and_then(|context| context.position.as_ref());
            let hint = context.and_then(|context| context.hint.as_ref());
            let copies = [
                message.len(),
                position.map_or(0, |position| position.source.len()),
                hint.map_or(0, words),
            ];
            heap.make_room_in_parts(copies.into_iter().map(|len| charge(len, 1)).sum())
                .map(|()| RuntimeError {
                    value: Value::String(message.clone()),
                    message,
                    location: position.and_then(location),
                    hint: hint.map(ToString::to_string),
                    traceback,
                    raised: None,
                })
        })
        .map(|runtime| {
            Error::Runtime(Box::new(RuntimeError {
                raised: Some(error),
                ..runtime
            }))
        })
}

/// Returns the length in bytes of the words of `hint` when a script decides it. Every other hint is
/// short.
fn words(hint: &Hint) -> usize {
    match hint {
        Hint::Text(text) => text.len(),
        _ => 0,
    }
}

/// Returns `position` as the place that the host sees, when the chunk's debug information gives its
/// line and its span.
fn location(position: &Position) -> Option<Location> {
    position
        .line
        .zip(position.span)
        .map(|(line, span)| Location {
            chunk: position.source.to_vec(),
            line,
            start: offset(span.start),
            end: offset(span.end),
        })
}

/// Returns `error`, which a Rust function returned from `call`, as the error its caller gets: a
/// runtime error as it was raised, with its frames and its kind, or its value again; not enough
/// memory, a limit's error, `os.exit`'s, and an internal error as the VM's own; and any other error
/// as the string of its message.
pub(crate) fn raise(shared: &Rc<Shared>, call: &mut NativeCall<'_>, error: Error) -> ErrorKind {
    match error {
        Error::Runtime(error) => {
            let RuntimeError {
                traceback,
                value,
                raised,
                ..
            } = *error;
            let raised = raised.map_or_else(
                || value.to_counted(shared, call.heap()).map(ErrorKind::Value),
                Ok,
            );
            match raised {
                Ok(raised) => {
                    call.set_traceback(traceback);
                    raised
                }
                Err(fault) => {
                    let error = fault.into_error(shared, call);
                    raise(shared, call, error)
                }
            }
        }
        Error::Memory => ErrorKind::OutOfMemory,
        Error::Limit(limit) => limit.kind(),
        Error::Exit { status, close } => ErrorKind::Exit { status, close },
        Error::Stopped => ErrorKind::Stopped,
        Error::Internal(kind) => kind,
        other => call
            .heap()
            .create_string(other.to_string().as_bytes())
            .map_or_else(identity, ErrorKind::Value),
    }
}

/// Returns a span's offset as a `usize`, which holds every offset of a source on the targets
/// Lunite runs on.
fn offset(offset: u32) -> usize {
    usize::try_from(offset).unwrap_or(usize::MAX)
}
