//! The checks of a library function's arguments, shared by every library so that their wording
//! can't drift between them: PUC-Rio Lua 5.5.1's `luaL_check*` and `luaL_opt*` functions, and the
//! errors of `luaL_argerror`, `luaL_typeerror`, and `luaL_error`, with the same messages. None
//! converts between strings and numbers (ADR-0023), and none takes a float for an integer
//! (ADR-0024), as the [standard library spec] says.
//!
//! An argument error is an error value, the string of its message, with the chunk and line of the
//! Lua function that called the library function before it, as `luaL_error` writes it. The
//! message names the function as its call names it, or by its key in a table of the registry's
//! `_LOADED`, as PUC-Rio's `pushglobalfuncname` finds it (ADR-0054).
//!
//! [standard library spec]: https://github.com/jabbott-iii/Lunite/blob/main/docs/specs/stdlib.md#arguments-and-errors

use std::any::Any;
use std::convert::identity;
use std::rc::Rc;

use lunite_vm::{Arenas, Error, Event, Handle, Heap, NativeCall, Value, VariableKind};

use crate::files::c_string;
use crate::string::text;

/// The registry's table of loaded modules, whose `_G` is the table of globals.
pub(crate) const LOADED: &[u8] = b"_LOADED";

/// What the name of a global starts with when it is found through [`LOADED`].
const GLOBALS: &[u8] = b"_G.";

/// The most copies of a name, such as a file's or a command's, that a call of the system or of the
/// host makes at once, with those in the message of its error, in the longest encoding of any
/// target, UTF-16 for Windows.
const NAME_COPIES: u64 = 8;

/// The bound of the floats with an integer value that fits in 64 bits: 2^63.
const TWO_TO_63: f64 = 9_223_372_036_854_775_808.0;

/// A fragment of a text that a library function builds, such as an error's message.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Fragment<'t> {
    /// Bytes at hand.
    Bytes(&'t [u8]),
    /// The bytes of a string, read where the heap holds them, so that a long one is copied only
    /// once.
    String(Handle),
}

impl<'t> Fragment<'t> {
    /// Returns the bytes of the fragment.
    pub(crate) fn bytes(self, heap: &'t Heap) -> &'t [u8] {
        match self {
            Self::Bytes(bytes) => bytes,
            Self::String(handle) => text(heap, handle),
        }
    }
}

impl<'t> From<&'t [u8]> for Fragment<'t> {
    fn from(bytes: &'t [u8]) -> Self {
        Self::Bytes(bytes)
    }
}

impl<'t> From<&'t str> for Fragment<'t> {
    fn from(words: &'t str) -> Self {
        Self::Bytes(words.as_bytes())
    }
}

impl From<Handle> for Fragment<'_> {
    fn from(string: Handle) -> Self {
        Self::String(string)
    }
}

/// The text that `tostring` gave for a value.
#[derive(Debug)]
pub(crate) enum Text {
    /// A string in the heap.
    String(Handle),
    /// The text of a number, which a `__tostring` may return.
    Number(String),
}

impl Text {
    /// Returns the text of `value`, what `tostring` gave.
    pub(crate) fn of(value: Value) -> Self {
        match value {
            Value::String(handle) => Self::String(handle),
            number => Self::Number(number.to_number_text().unwrap_or_default()),
        }
    }

    /// Returns the text as a fragment of another.
    pub(crate) fn fragment(&self) -> Fragment<'_> {
        match self {
            Self::String(handle) => Fragment::from(*handle),
            Self::Number(digits) => Fragment::from(digits.as_str()),
        }
    }

    /// Returns the bytes of the text.
    pub(crate) fn bytes<'a>(&'a self, heap: &'a Heap) -> &'a [u8] {
        self.fragment().bytes(heap)
    }
}

/// Adds `fragments` to `text`, one after another, after making room for all of them under the
/// memory limit (ADR-0109).
pub(crate) fn append(
    heap: &mut Heap,
    text: &mut Vec<u8>,
    fragments: &[Fragment<'_>],
) -> Result<(), Error> {
    let more = length(heap, fragments);
    heap.reserve(text, more, 1).map(|()| {
        for fragment in fragments {
            text.extend_from_slice(fragment.bytes(heap));
        }
    })
}

/// Returns the text of `fragments`, one after another, as [`append`] adds them.
pub(crate) fn joined(heap: &mut Heap, fragments: &[Fragment<'_>]) -> Result<Vec<u8>, Error> {
    let mut text = Vec::new();
    append(heap, &mut text, fragments).map(|()| text)
}

/// Adds `fragments` to `text` as [`append`] does, after counting a work unit for each of their
/// bytes, as the functions that build a string count them (ADR-0060).
pub(crate) fn add(
    call: &mut NativeCall<'_>,
    text: &mut Vec<u8>,
    fragments: &[Fragment<'_>],
) -> Result<(), Error> {
    let more = length(call.heap(), fragments);
    call.heap()
        .spend(more)
        .and_then(|()| append(call.heap(), text, fragments))
}

/// Returns the number of bytes in `fragments`.
fn length(heap: &Heap, fragments: &[Fragment<'_>]) -> usize {
    fragments.iter().fold(0, |len: usize, fragment| {
        len.saturating_add(fragment.bytes(heap).len())
    })
}

/// Returns argument `n`, counting from 1 as messages do, or `None` past the last.
pub(crate) fn argument(call: &NativeCall<'_>, n: usize) -> Option<Value> {
    call.arguments().get(n - 1).copied()
}

/// Returns argument `n`, or `nil` past the last.
pub(crate) fn value(call: &NativeCall<'_>, n: usize) -> Value {
    argument(call, n).unwrap_or(Value::Nil)
}

/// Returns the handle of `value` when it is a table.
pub(crate) const fn table_handle(value: Value) -> Option<Handle> {
    match value {
        Value::Table(handle) => Some(handle),
        _ => None,
    }
}

/// Returns the Rust value of type `T` that `value` holds, when it is a userdata of one.
pub(crate) fn userdata_at<T: Any>(heap: &Heap, value: Value) -> Option<Rc<T>> {
    let Value::Userdata(handle) = value else {
        return None;
    };
    heap.userdata(handle)
        .ok()
        .and_then(|data| Rc::clone(data).downcast::<T>().ok())
}

/// Returns argument `n`, or raises `value expected` when the call has fewer, as `luaL_checkany`
/// does.
pub(crate) fn check_any(call: &mut NativeCall<'_>, n: usize) -> Result<Value, Error> {
    match argument(call, n) {
        Some(value) => Ok(value),
        None => Err(argument_error(call, n, b"value expected")),
    }
}

/// Returns the table that is argument `n`, or raises `table expected`, as `luaL_checktype` does.
pub(crate) fn check_table(call: &mut NativeCall<'_>, n: usize) -> Result<Handle, Error> {
    value_handle(call, n).ok_or_else(|| type_error(call, n, "table"))
}

/// Returns the handle of argument `n` when it is a table.
fn value_handle(call: &NativeCall<'_>, n: usize) -> Option<Handle> {
    table_handle(value(call, n))
}

/// Returns the string that is argument `n`, or raises `string expected`, as `luaL_checkstring`
/// does without converting a number.
pub(crate) fn check_string(call: &mut NativeCall<'_>, n: usize) -> Result<Handle, Error> {
    match argument(call, n) {
        Some(Value::String(handle)) => Ok(handle),
        _ => Err(type_error(call, n, "string")),
    }
}

/// Returns the string that is argument `n`, or `None` when it is `nil` or absent, as
/// `luaL_optstring` does without converting a number.
pub(crate) fn opt_string(call: &mut NativeCall<'_>, n: usize) -> Result<Option<Handle>, Error> {
    match argument(call, n) {
        None | Some(Value::Nil) => Ok(None),
        Some(_) => check_string(call, n).map(Some),
    }
}

/// Counts a work unit for each byte of the string `handle`, which the caller reads (ADR-0107).
pub(crate) fn spend_bytes(call: &mut NativeCall<'_>, handle: Handle) -> Result<(), Error> {
    let len = text(call.heap(), handle).len();
    call.spend(len)
}

/// Returns a copy of the bytes of the string `handle`, after counting a work unit for each
/// (ADR-0107) and making room for the copy under the memory limit (ADR-0109).
pub(crate) fn copied(call: &mut NativeCall<'_>, handle: Handle) -> Result<Vec<u8>, Error> {
    spend_bytes(call, handle).and_then(|()| joined(call.heap(), &[handle.into()]))
}

/// Returns a copy of the bytes of the string `handle` before its first zero byte, which is all
/// that C reads of a name, after counting a work unit for each byte of the string (ADR-0107) and
/// making room for the copy under the memory limit (ADR-0109).
pub(crate) fn copied_name(call: &mut NativeCall<'_>, handle: Handle) -> Result<Vec<u8>, Error> {
    let len = c_string(text(call.heap(), handle)).len();
    let mut name = Vec::new();
    spend_bytes(call, handle)
        .and_then(|()| call.heap().reserve_exact(&mut name, len, 1))
        .map(|()| {
            name.extend_from_slice(c_string(text(call.heap(), handle)));
            name
        })
}

/// Returns a copy of the name in the string `handle`, as [`copied_name`] copies it, for a call of
/// the system, such as one that opens a file, after making room for the copies that the call makes
/// too, as [`room_for_copies`] does.
pub(crate) fn system_name(call: &mut NativeCall<'_>, handle: Handle) -> Result<Vec<u8>, Error> {
    copied_name(call, handle)
        .and_then(|name| room_for_copies(call.heap(), name.len()).map(|()| name))
}

/// Makes room under the memory limit for the copies that a call of the system, or of the host,
/// makes of a name of `len` bytes, which can't say that the system refused them (ADR-0109).
pub(crate) fn room_for_copies(heap: &mut Heap, len: usize) -> Result<(), Error> {
    let len = u64::try_from(len).unwrap_or(u64::MAX);
    heap.make_room_in_parts(len.saturating_mul(NAME_COPIES))
}

/// Returns the integer that is argument `n`, as `luaL_checkinteger` does, except that a float
/// never stands in for one (ADR-0024): a float with an integer value raises
/// `integer expected, got float`, any other float `number has no integer representation`, as in
/// PUC-Rio, and any other value `number expected`.
pub(crate) fn check_integer(call: &mut NativeCall<'_>, n: usize) -> Result<i64, Error> {
    match argument(call, n) {
        Some(Value::Integer(integer)) => Ok(integer),
        Some(Value::Float(float)) => {
            let message: &[u8] = if has_integer_value(float) {
                b"integer expected, got float"
            } else {
                b"number has no integer representation"
            };
            Err(argument_error(call, n, message))
        }
        _ => Err(type_error(call, n, "number")),
    }
}

/// Returns the number that is argument `n`, as a float, as `luaL_checknumber` does without
/// converting a string (ADR-0023): an integer becomes the float nearest it, and any other value
/// raises `number expected`.
pub(crate) fn check_number(call: &mut NativeCall<'_>, n: usize) -> Result<f64, Error> {
    match argument(call, n) {
        Some(Value::Float(float)) => Ok(float),
        Some(Value::Integer(integer)) => Ok(nearest_float(integer)),
        _ => Err(type_error(call, n, "number")),
    }
}

/// Returns the float nearest `integer`, ties to even, as C's conversion of a `long long` to a
/// `double` gives it.
#[expect(
    clippy::cast_precision_loss,
    reason = "an integer past 2^53 becomes the nearest float, as Lua converts it"
)]
const fn nearest_float(integer: i64) -> f64 {
    integer as f64
}

/// Returns whether `float` has the value of a 64-bit integer, such as `3.0`.
pub(crate) fn has_integer_value(float: f64) -> bool {
    float.fract() == 0.0 && (-TWO_TO_63..TWO_TO_63).contains(&float)
}

/// Returns the number that is argument `n`, as a float, or `default` when it is `nil` or absent, as
/// `luaL_optnumber` does, with the checks of [`check_number`].
pub(crate) fn opt_number(call: &mut NativeCall<'_>, n: usize, default: f64) -> Result<f64, Error> {
    match argument(call, n) {
        None | Some(Value::Nil) => Ok(default),
        Some(_) => check_number(call, n),
    }
}

/// Returns the integer that is argument `n`, or `default` when it is `nil` or absent, as
/// `luaL_optinteger` does, with the checks of [`check_integer`].
pub(crate) fn opt_integer(call: &mut NativeCall<'_>, n: usize, default: i64) -> Result<i64, Error> {
    match argument(call, n) {
        None | Some(Value::Nil) => Ok(default),
        Some(_) => check_integer(call, n),
    }
}

/// Returns the position in `options` of the string that is argument `n`, or of `default` when the
/// argument is `nil` or absent and there is one, as `luaL_checkoption` does, or raises
/// `invalid option`.
pub(crate) fn check_option(
    call: &mut NativeCall<'_>,
    n: usize,
    default: Option<&[u8]>,
    options: &[&[u8]],
) -> Result<usize, Error> {
    let name = match (argument(call, n), default) {
        (None | Some(Value::Nil), Some(default)) => Ok(Fragment::from(default)),
        _ => check_string(call, n)
            .and_then(|handle| spend_bytes(call, handle).map(|()| Fragment::from(handle))),
    }?;
    let given = name.bytes(call.heap());
    options
        .iter()
        .position(|&option| option == given)
        .ok_or_else(|| argument_error_of(call, n, &["invalid option '".into(), name, "'".into()]))
}

/// Returns the error for argument `n` of the wrong type, as `luaL_typeerror` writes it: what was
/// expected, then what came, as its metatable's `__name` names it when that is a string, or by its
/// type, or `no value` past the last argument.
pub(crate) fn type_error(call: &mut NativeCall<'_>, n: usize, expected: &str) -> Error {
    let got = argument(call, n).map_or(Ok(Fragment::from("no value")), |value| {
        type_name(call, value)
    });
    got.map_or_else(identity, |got| {
        argument_error_of(call, n, &[expected.into(), " expected, got ".into(), got])
    })
}

/// Returns the name of `value`'s type as an argument error writes it: its metatable's `__name`
/// when that is a string, whose bytes count their work, and its type otherwise.
pub(crate) fn type_name(
    call: &mut NativeCall<'_>,
    value: Value,
) -> Result<Fragment<'static>, Error> {
    match call.heap().metamethod(value, Event::Name) {
        // The metatable keeps the string alive while a message is made of it.
        Ok(Value::String(name)) => spend_bytes(call, name).map(|()| Fragment::from(name)),
        _ => Ok(Fragment::from(value.type_name())),
    }
}

/// Returns the error for argument `n`, counted from 1, whose problem `extra` says, as
/// `luaL_argerror` writes it: `bad argument #1 to 'select' (number expected, got string)`, with the
/// function's name, and with `calling 'name' on bad self` for the object of a method call, whose
/// arguments count from the one after it.
///
/// The error is an error value: the string of the message, after the chunk and line of the Lua
/// function that called the native function, as `luaL_error` writes them. A native function
/// returns it, as the base library's functions do. The name is the one the call gave the function,
/// such as `greet` for `greet(1)`, or its key in a table of the registry's `_LOADED`, or `?`.
///
/// A name that the call doesn't give is searched for among the libraries and the globals, of which
/// a script can make any number, so each one looked at counts a work unit, and the error is the
/// limit's when the search passes the instruction limit (ADR-0107). A message of more than 1,024
/// bytes needs room under the memory limit, so the error is that limit's when it has none
/// (ADR-0109).
///
/// # Example
///
/// ```
/// use lunite_stdlib::{argument_error, open_base};
/// use lunite_vm::{Error, NativeCall, Value, Vm};
///
/// /// Returns its argument, which must be an integer.
/// fn whole(call: &mut NativeCall<'_>) -> Result<(), Error> {
///     match call.arguments().first() {
///         Some(&Value::Integer(n)) => call.push(Value::Integer(n)),
///         _ => Err(argument_error(call, 1, b"integer expected")),
///     }
/// }
///
/// # fn main() -> Result<(), Error> {
/// let mut vm = Vm::with_seed(1)?;
/// open_base(&mut vm)?;
/// let whole = vm.heap_mut().create_native(whole)?;
/// if let Value::Table(globals) = vm.globals() {
///     let name = vm.heap_mut().create_string(b"whole")?;
///     vm.heap_mut().table_set(globals, name, whole)?;
/// }
/// let chunk = vm.load_text(b"local ok, e = pcall(whole, 'x') return e", b"=demo", None)?;
/// let message = vm.call(chunk, &[])?[0];
/// if let Value::String(message) = message {
///     assert_eq!(
///         vm.heap().string_bytes(message)?,
///         b"bad argument #1 to 'whole' (integer expected)"
///     );
/// }
/// # Ok(())
/// # }
/// ```
pub fn argument_error(call: &mut NativeCall<'_>, n: usize, extra: &[u8]) -> Error {
    argument_error_of(call, n, &[extra.into()])
}

/// Returns the error for argument `n` whose problem the fragments `extra` say, as
/// [`argument_error`] writes it.
pub(crate) fn argument_error_of(
    call: &mut NativeCall<'_>,
    n: usize,
    extra: &[Fragment<'_>],
) -> Error {
    called_name(call)
        .and_then(|(name, kind)| {
            // The name is held while the message, which copies it, is made.
            call.holding(name.len(), 1, |call| {
                let n = if kind == VariableKind::Method {
                    n - 1
                } else {
                    n
                };
                let (before, after) = if n == 0 {
                    ("calling '".to_owned(), "' on bad self (")
                } else {
                    (format!("bad argument #{n} to '"), "' (")
                };
                let named = [before.as_str().into(), name.as_slice().into(), after.into()];
                Ok(raise_of(call, &[&named, extra, &[")".into()]].concat()))
            })
        })
        .unwrap_or_else(identity)
}

/// Returns the name that a call gave the library function it runs, and what kind of name it is, or
/// the name that [`global_name`] finds.
fn called_name(call: &mut NativeCall<'_>) -> Result<(Vec<u8>, VariableKind), Error> {
    call.called_as().and_then(|called| match called {
        Some(variable) => Ok((variable.name.into_string().into_bytes(), variable.kind)),
        None => global_name(call).map(|name| (name, VariableKind::Global)),
    })
}

/// Returns the error value of `message`, a string with the chunk and line of the Lua function that
/// called the library function before it, as `luaL_error` raises it, or the error of making the
/// string.
pub(crate) fn raise(call: &mut NativeCall<'_>, message: &[u8]) -> Error {
    raise_of(call, &[message.into()])
}

/// Returns the error value of the message that the fragments `message` make, as [`raise`] makes it.
pub(crate) fn raise_of(call: &mut NativeCall<'_>, message: &[Fragment<'_>]) -> Error {
    raise_at(call, 1, message)
}

/// Returns the error value of the message that the fragments `message` make, with the chunk and
/// line of the Lua function `level` levels up before it.
pub(crate) fn raise_at(call: &mut NativeCall<'_>, level: usize, message: &[Fragment<'_>]) -> Error {
    let mut text = location(call, level);
    append(call.heap(), &mut text, message)
        .and_then(|()| call.heap().create_string_from(text))
        .map_or_else(identity, Error::Value)
}

/// Returns the chunk and line of the Lua function `level` levels up, and `: `, as `luaL_where`
/// writes them, or nothing when that level isn't a Lua function.
pub(crate) fn location(call: &NativeCall<'_>, level: usize) -> Vec<u8> {
    call.position(level).map_or_else(Vec::new, |position| {
        let line = position.line.unwrap_or_default();
        [position.chunk(), format!(":{line}: ").into_bytes()].concat()
    })
}

/// Returns the name of the function the call runs, as PUC-Rio's `pushglobalfuncname` finds it: a
/// key of a table in the registry's `_LOADED` whose value is the function, after the table's own
/// key and a `.`, without the `_G.` of the table of globals, or a key of `_LOADED` itself; `?`
/// when there is none.
fn global_name(call: &mut NativeCall<'_>) -> Result<Vec<u8>, Error> {
    let function = call.callee();
    loaded_name(call, function).map(|found| found.unwrap_or_else(|| b"?".to_vec()))
}

/// Returns the name of `function` as PUC-Rio's `pushglobalfuncname` finds it: a key of a table in
/// the registry's `_LOADED` whose value is the function, after the table's own key and a `.`,
/// without the `_G.` of the table of globals, or a key of `_LOADED` itself; or `None`. Each key it
/// looks at counts a work unit.
pub(crate) fn loaded_name(
    call: &mut NativeCall<'_>,
    function: Value,
) -> Result<Option<Vec<u8>>, Error> {
    call.registry()
        .and_then(|registry| get(call.heap(), registry, LOADED))
        .and_then(|loaded| {
            let found = find_field(call, loaded, function, 2);
            call.heap().release(loaded).and(found)
        })
        .and_then(|found| {
            found
                .map(|keys| {
                    let own = Fragment::from(keys.own);
                    // The tables still hold the keys, so their bytes are there.
                    match keys.table {
                        Some(table) => joined(call.heap(), &[table.into(), ".".into(), own]),
                        None => joined(call.heap(), &[own]),
                    }
                    .map(|mut name| {
                        if name.starts_with(GLOBALS) {
                            name.drain(..GLOBALS.len());
                        }
                        name
                    })
                })
                .transpose()
        })
}

/// Returns the value of the field `name` of `table`, a counted reference that the caller owns, or
/// `nil` when `table` isn't a table.
pub(crate) fn get(heap: &mut Heap, table: Value, name: &[u8]) -> Result<Value, Error> {
    heap.create_string(name).and_then(|key| {
        let value =
            table_handle(table).map_or(Ok(Value::Nil), |handle| heap.table_get(handle, key));
        heap.release(key).and(value)
    })
}

/// The keys that lead from the registry's `_LOADED` to a function, strings that the tables hold.
#[derive(Clone, Copy, Debug)]
struct Keys {
    /// The key in `_LOADED` of the table that holds the function, unless `_LOADED` holds it
    /// itself.
    table: Option<Handle>,
    /// The function's own key.
    own: Handle,
}

/// Returns the key of `table` whose value is `target`, among its string keys, or for a table that
/// a string key names, that key and the key in the inner table, searching `level` tables deep, as
/// PUC-Rio's `findfield` does. Each entry it looks at counts a work unit, since a script can put
/// any number in the tables it searches.
fn find_field(
    call: &mut NativeCall<'_>,
    table: Value,
    target: Value,
    level: u8,
) -> Result<Option<Keys>, Error> {
    let Some(handle) = table_handle(table).filter(|_| level > 0) else {
        return Ok(None);
    };
    let mut key = Value::Nil;
    loop {
        // The key came from the table, which still holds it, so the walk goes on from it.
        let step = call
            .spend(1)
            .and_then(|()| call.heap().table_next(handle, key));
        match call.heap().release(key).and(step) {
            Ok(Some((next, value))) => {
                key = next;
                let found = visit(call, next, value, target, level);
                match call.heap().release(value).and(found) {
                    Ok(None) => {}
                    other => return call.heap().release(key).and(other),
                }
            }
            other => return other.map(|_| None),
        }
    }
}

/// Returns the keys that the entry of `key` and `value` gives `target`, as [`find_field`] finds
/// them: `key` when it is a string and `value` is `target`, and the key inside `value` otherwise,
/// after `key`. Each byte of the keys found counts a work unit, since a message copies them.
fn visit(
    call: &mut NativeCall<'_>,
    key: Value,
    value: Value,
    target: Value,
    level: u8,
) -> Result<Option<Keys>, Error> {
    let Value::String(name) = key else {
        return Ok(None);
    };
    call.heap()
        .raw_equal(value, target)
        .and_then(|equal| {
            if equal {
                Ok(Some(Keys {
                    table: None,
                    own: name,
                }))
            } else {
                find_field(call, value, target, level - 1).map(|found| {
                    found.map(|keys| Keys {
                        table: Some(name),
                        ..keys
                    })
                })
            }
        })
        .and_then(|found| {
            found.map_or(Ok(None), |keys| {
                spend_bytes(call, name).map(|()| Some(keys))
            })
        })
}
