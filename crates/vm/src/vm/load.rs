//! Loading a chunk and dumping a function: [`Vm::load_text`] reads source text with
//! `lunite-syntax`'s lexer and parser, compiles it with `lunite-compiler`, and puts it in the
//! heap as a function, or gives PUC-Rio Lua 5.5.1's message for its first error, as `load` returns
//! it; [`Vm::load_binary`] does the same for a precompiled chunk, which `lunite-bytecode` reads
//! and verifies; and [`Vm::dump`] writes a Lua function as a precompiled chunk, as `string.dump`
//! does. It is a module of its own because it is the one place where the VM uses the parser, the
//! compiler, and the chunk format (ADR-0054: the VM compiles `load`'s text; ADR-0073: it reads and
//! writes precompiled chunks).

use std::iter;
use std::rc::Rc;
use std::slice;
use std::sync::Arc;

use lunite_bytecode::{
    ChunkError, Constant, Detail, Prototype, SIGNATURE, read_chunk, write_chunk,
};
use lunite_compiler::{ErrorKind, TopLevel, compile_with};
use lunite_syntax::{
    CompactTree, Limits, Origin, ParseErrorKind, SourceError, SourceId, first_error, lex, parse,
};

use super::Vm;
use crate::error::chunk_id;
use crate::function::{Cell, ChunkName, Proto, cells_charge, load_room};
use crate::meter::charge;
use crate::{Error, Handle, Heap, Object, Value};

/// The most bytes that the message of a source's error, or of a chunk's, holds besides the text it
/// quotes: its own words, the first 60 bytes of the chunk's name, and the line.
const MESSAGE_WORDS: usize = 256;

/// How many times the length of an error's message its making takes at most: the message as it
/// grows, and the copy of it behind the chunk's name.
const MESSAGE_COPIES: u64 = 3;

impl Vm {
    /// Compiles `source`, a chunk of source text named `chunk`, and returns a Lua function of it,
    /// as a counted reference that the caller owns, as PUC-Rio Lua 5.5.1's `load` does for text.
    ///
    /// The chunk's name goes in the debug information of each of its prototypes, so that its
    /// errors name it as PUC-Rio's `luaO_chunkid` writes it: `=input` as `input`, `@main.lit` as
    /// `main.lit`, and any other name as `[string "..."]`. The function's first upvalue, its
    /// `_ENV`, is `env`, or the table of globals for `None`, and any other upvalue is `nil`, as
    /// [`Vm::load`] sets them. The source is read and compiled under the state's
    /// [`Limits`](crate::Limits): its length under the source length, and the memory that both take
    /// under the bytes the memory limit leaves (ADR-0042: reading a source takes at most 176 bytes
    /// per byte; ADR-0109: compiling it takes its memory from the same budget). When that memory is
    /// more than the bytes left, a loop collection runs, and the source is read once more.
    ///
    /// # Examples
    ///
    /// ```
    /// use lunite_vm::{Error, Value, Vm};
    ///
    /// # fn main() -> Result<(), Error> {
    /// let mut vm = Vm::with_seed(1)?;
    /// let function = vm.load_text(b"return 6 * 7", b"=answer", None)?;
    /// assert_eq!(vm.call(function, &[])?, [Value::Integer(42)]);
    ///
    /// let broken = vm.load_text(b"x = = 1", b"=input", None);
    /// assert_eq!(
    ///     broken,
    ///     Err(Error::Syntax(Box::from(&b"input:1: unexpected symbol near '='"[..])))
    /// );
    /// # Ok(())
    /// # }
    /// ```
    ///
    /// # Errors
    ///
    /// Returns [`Error::Syntax`] with PUC-Rio's message for the source's first lexical, syntax, or
    /// compile error, such as `input:1: unexpected symbol near '='`, or `C stack overflow` for
    /// nesting too deep, which PUC-Rio writes with no chunk name or line, and with the lexer's
    /// message for a source longer than the state's source length and the setting that raises it,
    /// such as `source of 20 bytes is longer than the limit of 16 bytes (Limits::source_len)`;
    /// [`Error::MemoryLimit`] when reading the source, compiling it, the function made of it, or
    /// the message of its error would pass the memory limit after a loop collection;
    /// [`Error::StaleHandle`] when `env` refers to no live object; and [`Error::OutOfMemory`] when
    /// the system refuses an allocation.
    pub fn load_text(
        &mut self,
        source: &[u8],
        chunk: &[u8],
        env: Option<Value>,
    ) -> Result<Value, Error> {
        self.load_text_with(source, chunk, env, TopLevel::Locals)
    }

    /// Compiles `source` and returns a Lua function of it, as [`Vm::load_text`] does, with
    /// `top_level` saying what the names that the chunk's main function assigns become:
    /// [`TopLevel::Locals`], as `load_text` compiles every chunk, or [`TopLevel::Globals`], as if
    /// `global *` covered the main function's own body, as the interactive prompt compiles each
    /// line so that a name one line assigns is there on the next (ADR-0033).
    ///
    /// # Examples
    ///
    /// ```
    /// use lunite_vm::{Error, TopLevel, Value, Vm};
    ///
    /// # fn main() -> Result<(), Error> {
    /// let mut vm = Vm::with_seed(1)?;
    /// let line = vm.load_text_with(b"x = 6 * 7", b"=stdin", None, TopLevel::Globals)?;
    /// vm.call(line, &[])?;
    /// let next = vm.load_text(b"return x", b"=stdin", None)?;
    /// assert_eq!(vm.call(next, &[])?, [Value::Integer(42)]);
    /// # Ok(())
    /// # }
    /// ```
    ///
    /// # Errors
    ///
    /// Returns the errors of [`Vm::load_text`].
    pub fn load_text_with(
        &mut self,
        source: &[u8],
        chunk: &[u8],
        env: Option<Value>,
        top_level: TopLevel,
    ) -> Result<Value, Error> {
        let env = env.unwrap_or_else(|| self.globals());
        self.heap
            .with_room(|heap| compile_text(heap, source, chunk, top_level))
            .and_then(|prototype| self.load_with(prototype, env))
    }

    /// Reads `chunk`, a precompiled chunk named `name`, and returns a Lua function of it, as a
    /// counted reference that the caller owns, as PUC-Rio Lua 5.5.1's `load` does for a binary
    /// chunk. `lunite-bytecode`'s `read_chunk` reads it and checks it with the verifier, so no
    /// code that breaks one of the verifier's rules ever runs (ADR-0010, ADR-0073).
    ///
    /// The chunk's prototypes keep the chunk name it holds, not `name`, which names the chunk only
    /// in its errors, as PUC-Rio's `luaU_undump` does. The function's first upvalue is `env`, or
    /// the table of globals for `None`, as [`Vm::load_text`] sets it. The chunk is read under the
    /// state's [`Limits`](crate::Limits): its length under the source length, and the memory
    /// reading it takes, at most 64 bytes per byte, under the bytes the memory limit leaves, with
    /// a loop collection and a second try when it is more. It reads whatever
    /// [`Vm::binary_chunks`] says, since only the host calls it.
    ///
    /// # Examples
    ///
    /// ```
    /// use lunite_vm::{Detail, Error, Value, Vm};
    ///
    /// # fn main() -> Result<(), Error> {
    /// let mut vm = Vm::with_seed(1)?;
    /// let function = vm.load_text(b"return 6 * 7", b"=answer", None)?;
    /// let chunk = vm.dump(function, Detail::Full)?.unwrap_or_default();
    /// let loaded = vm.load_binary(&chunk, b"=answer", None)?;
    /// assert_eq!(vm.call(loaded, &[])?, [Value::Integer(42)]);
    ///
    /// let broken = vm.load_binary(&chunk[..17], b"=answer", None);
    /// assert_eq!(
    ///     broken,
    ///     Err(Error::Syntax(Box::from(&b"answer: bad binary format (truncated chunk)"[..])))
    /// );
    /// # Ok(())
    /// # }
    /// ```
    ///
    /// # Errors
    ///
    /// Returns [`Error::Syntax`] with PUC-Rio's form of message, `name: bad binary format (why)`,
    /// for a chunk the reader or the verifier refuses, where `name` is `name` past a first `@` or
    /// `=`, or `binary string` when `name` starts with the byte 27, as a chunk does that `load`
    /// names after itself, such as `input: bad binary format (truncated chunk)`; and with the
    /// lexer's message for a chunk longer than the state's source length and the setting that
    /// raises it, such as `source of 20 bytes is longer than the limit of 16 bytes
    /// (Limits::source_len)`. Returns [`Error::MemoryLimit`] when reading the
    /// chunk, or the function made of it, would pass the memory limit after a loop collection;
    /// [`Error::StaleHandle`] when `env` refers to no live object; and [`Error::OutOfMemory`] when
    /// the system refuses an allocation.
    pub fn load_binary(
        &mut self,
        chunk: &[u8],
        name: &[u8],
        env: Option<Value>,
    ) -> Result<Value, Error> {
        let env = env.unwrap_or_else(|| self.globals());
        let limit = self.heap.limits().source_len;
        if u32::try_from(chunk.len()).map_or(true, |len| len > limit) {
            return Err(syntax(
                lunite_syntax::Error::SourceTooLong {
                    len: chunk.len(),
                    limit,
                },
                self.heap.meter.limit(),
            ));
        }
        self.heap
            .with_room(|heap| {
                read_chunk(chunk, heap.meter.left())
                    .map_err(|error| binary_error(heap, &error, name))
            })
            .and_then(|prototype| self.load_with(prototype, env))
    }

    /// Returns `function` as a precompiled chunk, with the debug information `detail` asks for, as
    /// PUC-Rio Lua 5.5.1's `lua_dump` writes one, or `None` for any value but a Lua function, which
    /// has no code to write. [`Vm::load_binary`] reads the chunk back as a function of the same
    /// code, with fresh upvalues. It writes whatever [`Vm::binary_chunks`] says, since only the
    /// host calls it.
    ///
    /// Before it writes, it makes room under the memory limit for its copy of the prototypes and
    /// for the chunk, which it bounds as three times the bytes the prototypes and their string
    /// constants count, so neither passes the limit, though neither is counted.
    ///
    /// # Errors
    ///
    /// Returns [`Error::StaleHandle`] when `function` refers to no live object,
    /// [`Error::MemoryLimit`] when the room for the dump would pass the memory limit after a loop
    /// collection, and [`Error::OutOfMemory`] when the system refuses it.
    pub fn dump(&mut self, function: Value, detail: Detail) -> Result<Option<Vec<u8>>, Error> {
        let Value::Function(handle) = function else {
            return Ok(None);
        };
        let main = self
            .heap
            .closures
            .get(handle)
            .map(|closure| closure.proto)?;
        self.heap
            .make_room_in_parts(self.heap.dump_room(main))
            .map(|()| Some(write_chunk(&self.heap.prototype(main), detail)))
    }

    /// Puts `prototype`, a chunk's main prototype, and every prototype nested in it in the heap,
    /// and returns a Lua function of it, as a counted reference that the caller owns, whose first
    /// upvalue is `env` and whose other upvalues are `nil`, as [`Vm::load`] describes.
    pub(super) fn load_with(&mut self, prototype: Prototype, env: Value) -> Result<Value, Error> {
        let upvalues = prototype.upvalues.len();
        // The cells and the closure are counted on top of the prototypes, so their room comes
        // first, and then neither can be refused for want of memory.
        let parts = charge(upvalues, Cell::CHARGE).saturating_add(cells_charge(upvalues));
        // The heap's lists of the constants and the children can't say that the system refused
        // them.
        let proto = self
            .heap
            .ask_in_parts(load_room(&prototype))
            .and_then(|()| self.heap.load(prototype))?;
        self.heap
            .make_room_for(|heap| &heap.closures, parts)
            .and_then(|()| {
                iter::once(env)
                    .chain(iter::repeat(Value::Nil))
                    .take(upvalues)
                    .map(|value| {
                        self.heap
                            .increment(value)
                            .and_then(|()| self.heap.create_cell(Cell::Closed(value)))
                    })
                    .collect::<Result<Vec<_>, _>>()
            })
            .and_then(|cells| self.heap.create_closure(proto, cells))
            .map(Value::Function)
            .or_else(|error| {
                self.heap
                    .let_go_of_code(iter::empty(), iter::once(proto))
                    .and(Err(error))
            })
    }
}

impl Heap {
    /// Returns three times the bytes that the prototype `main` and every prototype nested in it
    /// count, with the bytes of their string constants: more than [`Heap::prototype`]'s copy of
    /// them and the chunk [`write_chunk`] writes of it take together. The copy takes at most 1.5
    /// times what a prototype counts, since a constant takes 24 bytes for the 16 it counts, and
    /// the chunk at most 1.25 times, since a line takes at most 5 bytes for the 4 it counts and a
    /// span 10 for 8, each besides the bytes of the string constants. The name that a prototype
    /// shares with the one it is nested in adds nothing, since the copy shares it and the chunk
    /// doesn't repeat it.
    fn dump_room(&self, main: Handle) -> u64 {
        let mut room: u64 = 0;
        // Each entry is the children of a prototype that are still to be counted, and the
        // prototype's name, so the list is no longer than the prototypes nest deep.
        let mut pending: Vec<(&[Handle], Option<&Rc<ChunkName>>)> =
            vec![(slice::from_ref(&main), None)];
        while let Some((children, outer)) = pending.last_mut() {
            let Some((&handle, rest)) = children.split_first() else {
                pending.pop();
                continue;
            };
            *children = rest;
            let proto = self.prototypes.get(handle).ok();
            let name = proto.map(|proto| &proto.debug.name);
            let own_name = name
                .filter(|name| !outer.is_some_and(|outer| Rc::ptr_eq(outer, name)))
                .map_or(0, |name| charge(name.bytes.len(), 1));
            let strings = proto.map_or(0, |proto| {
                proto
                    .body
                    .constants
                    .iter()
                    .fold(0, |bytes: u64, &constant| {
                        bytes.saturating_add(self.constant_bytes(constant))
                    })
            });
            room = room
                .saturating_add(Proto::CHARGE)
                .saturating_add(proto.map_or(0, Proto::parts_charge))
                .saturating_add(own_name)
                .saturating_add(strings);
            pending.push((proto.map_or(&[], |proto| &proto.children), name));
        }
        room.saturating_mul(3)
    }

    /// Returns the bytes of `constant` when it is a string, and else 0.
    fn constant_bytes(&self, constant: Value) -> u64 {
        let bytes = match constant {
            Value::String(handle) => self.string_bytes(handle).map_or(0, <[u8]>::len),
            _ => 0,
        };
        u64::try_from(bytes).unwrap_or(u64::MAX)
    }

    /// Returns the prototype `main`, and every prototype nested in it, as a [`Prototype`] that
    /// [`write_chunk`] can write, with no hints, which the heap doesn't keep. It works from a list
    /// of its own instead of recursing.
    fn prototype(&self, main: Handle) -> Prototype {
        // Each entry is a prototype copied but for the children still to copy, and their handles.
        let mut parents: Vec<(Prototype, &[Handle])> = Vec::new();
        let (mut current, mut children) = self.copy(main);
        loop {
            if let Some((&child, rest)) = children.split_first() {
                let (copy, its_children) = self.copy(child);
                parents.push((std::mem::replace(&mut current, copy), rest));
                children = its_children;
                continue;
            }
            match parents.pop() {
                Some((mut parent, rest)) => {
                    parent.children.push(current);
                    current = parent;
                    children = rest;
                }
                None => return current,
            }
        }
    }

    /// Returns a copy of the prototype `handle` names with no children yet, and its children's
    /// handles.
    fn copy(&self, handle: Handle) -> (Prototype, &[Handle]) {
        self.prototypes
            .get(handle)
            .ok()
            .map(|proto| {
                let mut copy = Prototype::default();
                copy.code = proto.body.words.to_vec();
                copy.constants = proto
                    .body
                    .constants
                    .iter()
                    .map(|&value| self.chunk_constant(value))
                    .collect();
                copy.children = Vec::with_capacity(proto.children.len());
                copy.upvalues = proto.upvalues.to_vec();
                copy.params = proto.params;
                copy.is_vararg = proto.is_vararg;
                copy.max_registers = proto.max_registers;
                copy.debug = proto.debug.to_info();
                (copy, &*proto.children)
            })
            .unwrap_or_default()
    }

    /// Returns a prototype's constant `value` as the chunk format holds it: `nil`, a boolean, a
    /// number, or a string, the only values a constant holds.
    fn chunk_constant(&self, value: Value) -> Constant {
        match value {
            Value::Boolean(boolean) => Constant::Boolean(boolean),
            Value::Integer(integer) => Constant::Integer(integer),
            Value::Float(float) => Constant::Float(float),
            Value::String(handle) => {
                Constant::String(Box::from(self.string_bytes(handle).unwrap_or_default()))
            }
            _ => Constant::Nil,
        }
    }
}

/// Returns the error of [`Vm::load_binary`] for `error`, which `read_chunk` gave for the chunk
/// named `name`: the memory limit's for a chunk over the budget, `not enough memory` for one the
/// system has no room for, and [`Error::Syntax`] with PUC-Rio's `name: bad binary format (why)` for
/// any other.
fn binary_error(heap: &Heap, error: &ChunkError, name: &[u8]) -> Error {
    match error {
        ChunkError::OverBudget { .. } => {
            return Error::MemoryLimit {
                limit: heap.meter.limit(),
            };
        }
        ChunkError::OutOfMemory => return Error::OutOfMemory,
        _ => {}
    }
    // PUC-Rio's `luaU_undump` names the chunk past its `@` or `=`, and a chunk that `load` named
    // after itself, which starts with the signature's escape, `binary string`.
    let name: &[u8] = match name.split_first() {
        Some((b'@' | b'=', rest)) => rest,
        Some((&first, _)) if first == SIGNATURE[0] => b"binary string",
        _ => name,
    };
    syntax_error(heap, name.len(), || {
        [name, format!(": bad binary format ({error})").as_bytes()].concat()
    })
}

/// Returns the main prototype of `source`, a chunk named `chunk`, read under the limits of `heap`
/// and compiled with `top_level`, with the name in the debug information of each of its prototypes;
/// or [`Error::Syntax`] with the message of its first error; or [`Error::MemoryLimit`] or
/// [`Error::OutOfMemory`] when the memory limit or the system leaves no room to read or compile it.
fn compile_text(
    heap: &Heap,
    source: &[u8],
    chunk: &[u8],
    top_level: TopLevel,
) -> Result<Prototype, Error> {
    let memory_limit = heap.meter.limit();
    let refused = |error| syntax(error, memory_limit);
    let mut limits = Limits::default();
    limits.source_len = heap.limits().source_len;
    limits.memory = heap.meter.left();
    // `lex` refuses a source longer than the limit, and `lex` and `parse` one whose reading would
    // take more memory than the budget.
    let (lexed, events) = lex(source, SourceId::new(0), Origin::String, &limits)
        .and_then(|lexed| parse(source, &lexed).map(|events| (lexed, events)))
        .map_err(refused)?;
    if let Some(first) = first_error(&lexed, &events) {
        return Err(source_error(heap, chunk, &first));
    }
    // A source with no error builds a tree, unless the budget refuses it, so the tree's error is
    // one of the syntax crate's own, as the lexer's is.
    let built = CompactTree::build(source, &lexed, &events);
    drop(events);
    let compiled = built
        .map_err(refused)
        .map(|tree| compile_with(source, &lexed, &tree, top_level))?;
    drop(lexed);
    compiled
        .map_err(|error| compile_error(heap, chunk, &error))
        .and_then(|mut prototype| {
            heap.admit_in_parts(charge(chunk.len(), 1)).map(|()| {
                name_chunk(&mut prototype, chunk);
                prototype
            })
        })
}

/// Returns an error of the syntax crate as the VM's: a refusal of the budget for the memory of
/// reading a source as the memory limit's error, naming `memory_limit`; one of the system as
/// [`Error::OutOfMemory`]; and any other as [`Error::Syntax`], with its message and the setting
/// that raises the source length, as in `source of 20 bytes is longer than the limit of 16 bytes
/// (Limits::source_len)` (ADR-0075).
///
/// The lexer's refusal of a source longer than the source length is the only other error that
/// reaches here: a source with no syntax error builds a tree unless the budget or the system
/// refuses it.
fn syntax(error: lunite_syntax::Error, memory_limit: u64) -> Error {
    match error {
        lunite_syntax::Error::OverBudget { .. } => Error::MemoryLimit {
            limit: memory_limit,
        },
        lunite_syntax::Error::OutOfMemory => Error::OutOfMemory,
        other => Error::Syntax(
            format!("{other} (Limits::source_len)")
                .into_bytes()
                .into_boxed_slice(),
        ),
    }
}

/// Returns `error`, the first of a source named `chunk`, as [`Error::Syntax`] with PUC-Rio's
/// message: `C stack overflow` alone for nesting too deep, and any other with the chunk and line.
fn source_error(heap: &Heap, chunk: &[u8], error: &SourceError<'_>) -> Error {
    // The message quotes no more than the bytes that the error is about.
    let span = error.span();
    let quoted = usize::try_from(span.end - span.start).unwrap_or(usize::MAX);
    syntax_error(heap, quoted, || match error {
        SourceError::Parse(parse) if parse.kind == ParseErrorKind::NestingTooDeep => {
            parse.message()
        }
        other => located(chunk, other.line(), &other.message()),
    })
}

/// Returns `error`, which the compiler found in the source named `chunk`, as the VM's: a refusal of
/// the budget as the memory limit's error, one of the system as [`Error::OutOfMemory`], and any
/// other as [`Error::Syntax`] with its message after the chunk and the line.
fn compile_error(heap: &Heap, chunk: &[u8], error: &lunite_compiler::Error) -> Error {
    match error.kind {
        ErrorKind::OverBudget { .. } => Error::MemoryLimit {
            limit: heap.meter.limit(),
        },
        ErrorKind::OutOfMemory => Error::OutOfMemory,
        _ => syntax_error(heap, error.quoted(), || {
            located(chunk, error.line, &error.message())
        }),
    }
}

/// Returns [`Error::Syntax`] with the message that `write` writes, which quotes at most `quoted`
/// bytes of a source or of a chunk's name, once there is room for it, or the error that says there
/// is none.
fn syntax_error(heap: &Heap, quoted: usize, write: impl FnOnce() -> Vec<u8>) -> Error {
    let room = charge(quoted.saturating_add(MESSAGE_WORDS), MESSAGE_COPIES);
    match heap.admit_in_parts(room) {
        Ok(()) => Error::Syntax(write().into_boxed_slice()),
        Err(refused) => refused,
    }
}

/// Returns `message` after the name of the chunk `chunk` and `line`, as PUC-Rio's `luaO_chunkid`
/// and `luaX_syntaxerror` write them: `input:3: message`.
fn located(chunk: &[u8], line: u32, message: &[u8]) -> Vec<u8> {
    [
        chunk_id(chunk).as_slice(),
        format!(":{line}: ").as_bytes(),
        message,
    ]
    .concat()
}

/// Names the chunk of `prototype` `chunk` in its debug information and in that of every prototype
/// nested in it, which share one copy of the name (ADR-0073), working from a list of its own
/// instead of recursing.
fn name_chunk(prototype: &mut Prototype, chunk: &[u8]) {
    let name: Arc<[u8]> = Arc::from(chunk);
    // Each entry is the children of a prototype that are still to be named, so the list is no
    // longer than the prototypes nest deep.
    let mut pending = vec![slice::from_mut(prototype).iter_mut()];
    while let Some(prototypes) = pending.last_mut() {
        match prototypes.next() {
            Some(prototype) => {
                prototype.debug.source = Arc::clone(&name);
                pending.push(prototype.children.iter_mut());
            }
            None => {
                pending.pop();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use lunite_compiler::compile;

    use super::*;

    /// Returns an empty heap whose memory limit is `limit`.
    fn limited(limit: u64) -> Heap {
        let mut heap = Heap::with_seed(0);
        heap.set_limits(crate::Limits::none().memory(limit));
        heap
    }

    /// Returns the compiler's error for `source`.
    fn refused(source: &str) -> lunite_compiler::Error {
        let source = source.as_bytes();
        let lexed = lex(source, SourceId::new(0), Origin::String, &Limits::default()).unwrap();
        let tree = CompactTree::build(source, &lexed, &parse(source, &lexed).unwrap()).unwrap();
        compile(source, &lexed, &tree).unwrap_err()
    }

    #[test]
    fn a_refusal_of_memory_is_the_limit_s_error_or_the_system_s_wherever_it_comes() {
        let heap = limited(5_000);
        let limit = Error::MemoryLimit { limit: 5_000 };
        assert_eq!(
            [
                syntax(lunite_syntax::Error::OverBudget { budget: 9 }, 5_000),
                syntax(lunite_syntax::Error::OutOfMemory, 5_000),
            ],
            [limit.clone(), Error::OutOfMemory]
        );
        let mut error = refused("local x <const> = 1 x = 2");
        let mut compiling = |kind| {
            error.kind = kind;
            compile_error(&heap, b"=c", &error)
        };
        assert_eq!(
            [
                compiling(ErrorKind::OverBudget { budget: 9 }),
                compiling(ErrorKind::OutOfMemory),
            ],
            [limit.clone(), Error::OutOfMemory]
        );
        assert_eq!(
            [
                binary_error(&heap, &ChunkError::OverBudget { budget: 9 }, b"=c"),
                binary_error(&heap, &ChunkError::OutOfMemory, b"=c"),
            ],
            [limit, Error::OutOfMemory]
        );
    }

    #[test]
    fn a_message_needs_room_for_three_times_what_it_quotes_once_that_is_more_than_1024_bytes() {
        let written = |heap: &Heap, quoted| syntax_error(heap, quoted, || b"text".to_vec());
        let text = Error::Syntax(Box::from(&b"text"[..]));
        // 85 bytes and 256 of the message's own words, three times, are 1,023 bytes.
        assert_eq!(written(&limited(0), 85), text);
        assert_eq!(written(&limited(0), 86), Error::MemoryLimit { limit: 0 });
        assert_eq!(written(&limited(1_026), 86), text);
        // A length past every limit is refused like any other.
        assert_eq!(
            written(&limited(u64::MAX - 1), usize::MAX),
            Error::MemoryLimit {
                limit: u64::MAX - 1
            }
        );
    }

    #[test]
    fn each_message_that_quotes_a_long_text_is_whole_or_refused() {
        let name = "n".repeat(2_000);
        let constant = refused(&format!("local {name} <const> = 1 {name} = 2"));
        let source = format!("return '{name}\n");
        let lexed = lex(
            source.as_bytes(),
            SourceId::new(0),
            Origin::String,
            &Limits::default(),
        )
        .unwrap();
        let events = parse(source.as_bytes(), &lexed).unwrap();
        let unfinished = first_error(&lexed, &events).unwrap();
        type Make<'a> = &'a dyn Fn(&Heap) -> Error;
        // What each quotes: the name, the unfinished string with its quote, and the chunk's name.
        let cases: [(&str, u64, String, Make<'_>); 3] = [
            (
                "a compile error",
                2_000,
                format!("c:1: attempt to assign to const variable '{name}'"),
                &|heap| compile_error(heap, b"=c", &constant),
            ),
            (
                "a syntax error",
                2_001,
                format!("c:1: unfinished string near ''{name}'"),
                &|heap| source_error(heap, b"=c", &unfinished),
            ),
            (
                "an error of a precompiled chunk",
                2_000,
                format!("{name}: bad binary format (truncated chunk)"),
                &|heap| binary_error(heap, &ChunkError::Truncated, name.as_bytes()),
            ),
        ];
        for (what, quoted, message, make) in cases {
            let room = 3 * (quoted + 256);
            assert_eq!(
                make(&limited(room - 1)),
                Error::MemoryLimit { limit: room - 1 },
                "{what}"
            );
            assert_eq!(
                make(&limited(room)),
                Error::Syntax(message.into_bytes().into_boxed_slice()),
                "{what}"
            );
        }
    }
}
