//! The traceback of an error that reaches the host: the frames that the error leaves, gathered when
//! it is raised, before any of them is left (ADR-0084: `RuntimeError` holds the frames an error
//! left). It is a module of its own because it reads the levels that the debug interface numbers,
//! but changes nothing in the state except the count of work units, to which naming a function adds
//! (ADR-0107: one work unit for each 64 bytes in the VM).

use std::fmt::{self, Write};
use std::hash::{DefaultHasher, Hasher};
use std::iter;

use super::debug::Place;
use super::{Frame, Vm};
use crate::error::Lossy;
use crate::heap::Live;
use crate::{Error, Value};

/// The most levels a traceback shows whole, as PUC-Rio Lua 5.5.1's `luaL_traceback` counts them,
/// the host's included.
const MOST: usize = 22;
/// The levels it keeps from the top of a longer stack: PUC-Rio's `LEVELS1`.
const FIRST: usize = 10;
/// The levels it keeps from the bottom of a longer stack: PUC-Rio's `LEVELS2`.
const LAST: usize = 11;

/// The most bytes of a function's name that a frame holds. A name may be as long as a source, and
/// the bytes of a traceback aren't counted against the memory limit.
const MAX_NAME: usize = 200;

/// The key of the registry's table of loaded modules, PUC-Rio Lua 5.5.1's `LUA_LOADED_TABLE`, which
/// the standard library keeps there.
const LOADED: &[u8] = b"_LOADED";

/// A frame that an error left on its way to the host: a call that was in progress when the error
/// was raised (ADR-0084).
///
/// Its `Display` is the line that `debug.traceback` writes for it, such as `[C]: in global 'error'`
/// or `main.lit:2: in upvalue 'check'`, with U+FFFD for any byte that isn't valid UTF-8.
///
/// The struct may gain fields, so a host reads its fields and never builds one.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub struct TraceFrame {
    /// The name of the function's chunk as a message shows it, such as `main.lit` for `@main.lit`,
    /// or `[C]` for a native function.
    pub chunk: Vec<u8>,
    /// The line the function was running, counted from 1, or `None` for a native function or a
    /// chunk without its debug information.
    pub line: Option<u32>,
    /// What the function is, in the words of `debug.traceback`: what its caller read it from, such
    /// as `global 'greet'` or `method 'draw'`; `main chunk`; its name among the loaded modules,
    /// such as `function 'string.rep'`; where it was defined, such as `function <main.lit:3>`; or
    /// `?`. A name longer than 200 bytes is cut there and ends with `...`.
    pub function: Vec<u8>,
}

impl fmt::Display for TraceFrame {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let chunk = String::from_utf8_lossy(&self.chunk);
        let line = self
            .line
            .map_or_else(String::new, |line| format!(":{line}"));
        let function = String::from_utf8_lossy(&self.function);
        write!(f, "{chunk}{line}: in {function}")
    }
}

/// The traceback of the error that is leaving the script.
#[derive(Debug)]
pub(super) struct Traceback {
    /// The hash of the error, to tell it from one that a native function raises in its place. A
    /// copy of the error itself could be as long as a source (ADR-0109).
    error: Option<u64>,
    /// The frames, the innermost first.
    frames: Vec<TraceFrame>,
}

impl Traceback {
    /// Returns the traceback of `error`, which left `frames`.
    fn new(error: &Error, frames: Vec<TraceFrame>) -> Self {
        Self {
            error: Hashed::of(error),
            frames,
        }
    }

    /// Returns whether this is the traceback of `error`.
    fn is_of(&self, error: &Error) -> bool {
        self.error.is_some() && self.error == Hashed::of(error)
    }
}

/// The hash of what is written to it.
struct Hashed(DefaultHasher);

impl Hashed {
    /// Returns the hash of `error`, with every value and name that it holds, or `None` for NaN as
    /// an error's value, which isn't equal to itself.
    fn of(error: &Error) -> Option<u64> {
        let nan = matches!(error, Error::Value(Value::Float(float)) if float.is_nan());
        let mut hashed = Self(DefaultHasher::new());
        // A hash never refuses what is written to it.
        write!(hashed, "{error:?}").unwrap_or_default();
        (!nan).then(|| hashed.0.finish())
    }
}

impl Write for Hashed {
    fn write_str(&mut self, piece: &str) -> fmt::Result {
        self.0.write(piece.as_bytes());
        Ok(())
    }
}

impl Vm {
    /// Returns the frames that the error which ended the last call from the host left, the
    /// innermost first, and forgets them (ADR-0084: `RuntimeError` holds the frames an error left).
    ///
    /// A frame is a call that was in progress when the error was raised: a Lua function's or a
    /// native function's, such as `error`'s own. They are the lines that `debug.traceback` gives at
    /// that point, but for its last, `[C]: in ?`, which stands for the host. As there, a stack of
    /// more than 22 levels, the host's included, gives the first 10 and the last 11, and a function
    /// that made a tail call has no frame any more.
    ///
    /// Any error that leaves the script has frames, one that `error`, a library function, or a
    /// host's native function raised included, but for an internal error, one that stops the script
    /// ([`Error::is_stop`]), and a refused allocation. An error that a protected call or a
    /// coroutine of the script catches gathers none, so catching errors costs a script nothing
    /// more. Returns no frames after a call that gave no error.
    ///
    /// ```
    /// use lunite_vm::{Arenas, Error, Vm};
    ///
    /// # fn main() -> Result<(), Error> {
    /// let mut vm = Vm::with_seed(1)?;
    /// let source = b"local function area(shape)\n  return shape.width\nend\nlocal a = area()";
    /// let function = vm.load_text(source, b"@main.lit", None)?;
    /// assert!(vm.call(function, &[]).is_err());
    /// let frames: Vec<String> = vm.take_traceback().iter().map(ToString::to_string).collect();
    /// assert_eq!(
    ///     frames,
    ///     ["main.lit:2: in local 'area'", "main.lit:4: in main chunk"]
    /// );
    /// # vm.heap_mut().release(function)?;
    /// # Ok(())
    /// # }
    /// ```
    pub fn take_traceback(&mut self) -> Vec<TraceFrame> {
        // A finalizer may run while the traceback of the call's error waits for the host.
        if self.error_leaves_script() {
            self.traceback
                .take()
                .map(|traceback| traceback.frames)
                .unwrap_or_default()
        } else {
            Vec::new()
        }
    }

    /// Returns `error`, which was raised while `frame` ran, with its context, as [`Vm::describe`]
    /// gives it, after gathering its traceback, unless an inner loop of the interpreter or a native
    /// function gathered it already.
    pub(super) fn raised(&mut self, frame: &Frame, error: Error) -> Error {
        let error = self.describe(frame, error);
        if self.traceback.is_none() {
            self.gather(frame, None, &error);
        }
        error
    }

    /// Gathers the traceback of `error`, which a native function that the frame `caller` called
    /// returned. `failed` says which plain call of the function failed, if one did and its frames
    /// are still there, and `given` holds the frames that the function gave the error.
    ///
    /// An error that the function passes on from its plain call keeps the frames gathered inside
    /// that call. Any other error was raised here, above the frames of the call that failed.
    pub(super) fn raised_by_native(
        &mut self,
        caller: &Frame,
        failed: Option<(usize, usize)>,
        given: Vec<TraceFrame>,
        error: &Error,
    ) {
        let passed_on = failed.is_some()
            && self
                .traceback
                .as_ref()
                .is_some_and(|traceback| traceback.is_of(error));
        if passed_on || !self.error_leaves_script() {
            return;
        }
        self.traceback = None;
        if given.is_empty() {
            self.gather(caller, failed, error);
        } else {
            self.traceback = Some(Traceback::new(error, given));
        }
    }

    /// Leaves the frames of a plain call that failed, from slot `at` and past the first `frames` of
    /// the list of suspended frames, for the native function that dropped its error, and forgets
    /// the error's traceback.
    pub(super) fn leave_failed(&mut self, (at, frames): (usize, usize)) -> Result<(), Error> {
        self.take_traceback();
        self.unwind(at, frames)
    }

    /// Gathers the traceback of `error`, raised while `caller` ran, or by a native function it
    /// called, when only the host sees the error and gets it as a runtime error.
    fn gather(&mut self, caller: &Frame, failed: Option<(usize, usize)>, error: &Error) {
        let shown = !error.is_uncatchable() && *error != Error::OutOfMemory;
        if shown && self.error_leaves_script() {
            self.traceback = Some(Traceback::new(error, self.trace_frames(caller, failed)));
        }
    }

    /// Returns the frames of the running thread's stack, the innermost first, for an error raised
    /// where [`Vm::gather`] says.
    fn trace_frames(&self, caller: &Frame, failed: Option<(usize, usize)>) -> Vec<TraceFrame> {
        let mut unnamed = Vec::new();
        let mut frames: Vec<TraceFrame> = self
            .places(caller, failed)
            .into_iter()
            .filter_map(|(place, below)| self.place_info(place, below))
            .enumerate()
            .map(|(at, (info, name))| {
                let function = match name {
                    Some(name) => {
                        let kind = name.kind.name().as_bytes();
                        [kind, b" '", &cut(name.bytes(&self.heap)), b"'"].concat()
                    }
                    None if info.what == "main" => b"main chunk".to_vec(),
                    None => {
                        unnamed.push((at, info.function));
                        if info.what == "C" {
                            b"?".to_vec()
                        } else {
                            let line = format!(":{}>", info.line_defined);
                            [b"function <", &info.short_source[..], line.as_bytes()].concat()
                        }
                    }
                };
                TraceFrame {
                    line: u32::try_from(info.current_line)
                        .ok()
                        .filter(|&line| line > 0),
                    chunk: info.short_source,
                    function,
                }
            })
            .collect();
        for (at, name) in self.loaded_names(&unnamed) {
            frames.get_mut(at).into_iter().for_each(|frame| {
                frame.function = [b"function '", &name[..], b"'"].concat();
            });
        }
        frames
    }

    /// Returns the levels that a traceback shows of the running thread's stack, the innermost
    /// first, each with the level below it: every one, or the first 10 and the last 11 of more than
    /// 22. The host's level counts as one, and isn't among them. It looks only at the ends of the
    /// stack, so an error from a stack overflow costs no more than another.
    fn places(
        &self,
        caller: &Frame,
        failed: Option<(usize, usize)>,
    ) -> Vec<(Place, Option<Place>)> {
        let (frames, natives, caller) = self.levels_of(caller, failed);
        let lua = || frames.iter().copied().chain(caller).map(Place::Lua);
        let native = || natives.iter().copied().map(Place::Native);
        let host = usize::from(self.running.is_none());
        let count = frames.len() + natives.len() + usize::from(caller.is_some()) + host;
        let (first, last) = if count > MOST {
            (FIRST, LAST - host)
        } else {
            (MOST, 0)
        };
        // One more than it keeps, for the level below the last.
        let top = merge(lua().rev(), native().rev(), |lua, native| lua > native).take(first + 1);
        let mut bottom: Vec<Place> = merge(lua(), native(), |lua, native| lua < native)
            .take(last)
            .collect();
        bottom.reverse();
        with_below(top.collect())
            .take(first)
            .chain(with_below(bottom))
            .collect()
    }

    /// Returns the names of the functions of `unnamed`, each with the position given with it, for
    /// those that `debug.traceback` finds among the loaded modules, as PUC-Rio Lua 5.5.1's
    /// `pushglobalfuncname` does: the key of a module's field, after the module's name and a `.`,
    /// without the `_G.` of a global, or the key of the module itself, cut as [`cut_bytes`] cuts
    /// it. It walks the modules once, and keeps no list of what they hold, so that a table a script
    /// filled takes no uncounted memory.
    fn loaded_names(&self, unnamed: &[(usize, Value)]) -> Vec<(usize, Vec<u8>)> {
        let live = self.heap.live();
        let mut unnamed = unnamed.to_vec();
        let mut names = Vec::new();
        let loaded = self
            .registry
            .filter(|_| !unnamed.is_empty())
            .and_then(|registry| {
                self.fields(&live, Value::Table(registry))
                    .find(|&(key, _)| key == LOADED)
            })
            .map_or(Value::Nil, |(_, loaded)| loaded);
        for (module, value) in self.fields(&live, loaded) {
            let mut find = |value: Value, name: &dyn Fn() -> Vec<u8>| {
                unnamed.retain(|&(at, function)| {
                    let found = function == value;
                    if found {
                        names.push((at, name()));
                    }
                    !found
                });
            };
            find(value, &|| cut_bytes(module));
            for (field, value) in self.fields(&live, value) {
                find(value, &|| {
                    let name = [start_of(module), b".", start_of(field)].concat();
                    cut_bytes(name.strip_prefix(b"_G.").unwrap_or(&name))
                });
            }
        }
        names
    }

    /// Returns the key and the value of each entry of `table` whose key is a string, in the order
    /// of `next`, or none when `table` isn't a table. `live` tells the entries of a weak table that
    /// are dead.
    fn fields<'a>(
        &'a self,
        live: &'a Live<'a>,
        table: Value,
    ) -> impl Iterator<Item = (&'a [u8], Value)> {
        let table = match table {
            Value::Table(handle) => self.heap.tables.get(handle).ok(),
            _ => None,
        };
        table
            .into_iter()
            .flat_map(|table| table.present(live))
            .filter_map(|(key, value)| self.heap.bytes_of(key).map(|key| (key, value)))
    }
}

/// Returns the levels of `lua` and `native`, two lists in the order of their stack slots, in one
/// list in the same order, which `before` gives for the slots of the first level left of each.
fn merge(
    lua: impl Iterator<Item = Place>,
    native: impl Iterator<Item = Place>,
    before: impl Fn(usize, usize) -> bool,
) -> impl Iterator<Item = Place> {
    let (mut lua, mut native) = (lua.peekable(), native.peekable());
    iter::from_fn(move || {
        let next = native.peek().map(Place::slot);
        lua.next_if(|place| next.is_none_or(|next| before(place.slot(), next)))
            .or_else(|| native.next())
    })
}

/// Returns each of `places`, a run of levels from the innermost, with the one below it.
fn with_below(places: Vec<Place>) -> impl Iterator<Item = (Place, Option<Place>)> {
    let below: Vec<Place> = places.iter().skip(1).copied().collect();
    places
        .into_iter()
        .zip(below.into_iter().map(Some).chain([None]))
}

/// Returns the text of `name`, with U+FFFD for each byte that isn't valid UTF-8, as [`cut_bytes`]
/// cuts it. It copies no more of a long name than it shows.
fn cut(name: &[u8]) -> Vec<u8> {
    cut_bytes(Lossy(start_of(name)).copy().as_bytes())
}

/// Returns the bytes of `name` that a frame holds: all of them, or the first 200 and `...` of a
/// longer one.
fn cut_bytes(name: &[u8]) -> Vec<u8> {
    match name.split_at_checked(MAX_NAME) {
        Some((start, rest)) if !rest.is_empty() => [start, b"..."].concat(),
        _ => name.to_vec(),
    }
}

/// Returns the start of `name` from which a frame shows the same as from the whole: the bytes that
/// it holds, and enough more to tell that the name is longer.
fn start_of(name: &[u8]) -> &[u8] {
    &name[..name.len().min(MAX_NAME + char::MAX_LEN_UTF8)]
}
