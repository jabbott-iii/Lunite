//! The `package` library and `require`, §6.3 of the Lua 5.5 manual, as the [standard library
//! spec] describes: `package.loaded`, `package.preload`, `package.path`, `package.cpath`,
//! `package.config`, `package.searchers`, `package.searchpath`, and `package.loadlib`, and the
//! global `require`. Each is a port of PUC-Rio Lua 5.5.1's `loadlib.c`, and returns what PUC-Rio's
//! returns and raises the errors it raises, apart from these differences (ADR-0070):
//!
//! - The Lua searcher reads files through the [`Loader`] the host gives, never the file system on
//!   its own, and a file the loader can't open is a file that doesn't exist.
//! - `package.searchers` holds two searchers, the preload searcher at 0 and the Lua searcher at 1:
//!   no C module loads (ADR-0017), so `package.loadlib` returns `nil`, PUC-Rio's message for a
//!   build without dynamic libraries, and `absent`, and `package.cpath` is empty.
//! - `package.path` is `./?.lit;./?/init.lit` on every target, and no environment variable
//!   changes it.
//! - A name is a string, never a number, and a searcher's message counts only when it is a string
//!   (ADR-0023). `require` takes a module as loaded when `package.loaded` holds neither `nil` nor
//!   `false` for it, as library functions test for "no value" (ADR-0026).
//!
//! It also holds the modules a host adds with [`add_module`] and [`add_source_module`], which
//! `require` finds first, in every state, with `package` or without it, and which load into a cache
//! that no script reaches (ADR-0036: modules a host adds for `require`; ADR-0071: their cache, and
//! the error of a module not found). [`open_require`] gives a state without `package` its
//! `require`. The modules of script crates, which `require` finds next, are in a module of their
//! own.
//!
//! It is a module of its own because it is the one library that loads code from outside the
//! program, through the host's loader and the host's own modules. That code runs inside `require`,
//! so each text that `require` still needs is held under the memory limit meanwhile (ADR-0109).
//!
//! [standard library spec]: https://github.com/jabbott-iii/Lunite/blob/main/docs/specs/stdlib.md#libraries

use std::convert;
use std::fmt;
use std::fs::File;
use std::io::{self, Cursor, ErrorKind, Read};
use std::rc::Rc;

use lunite_vm::{
    Arenas, Error, Handle, Heap, Hint, NativeCall, NativeFunction, Owner, RuntimeError, Value, Vm,
};

use crate::arguments::{
    Fragment, LOADED, add, append, check_string, copied_name, get, joined, opt_string, raise,
    raise_of, room_for_copies, spend_bytes, table_handle, userdata_at,
};
use crate::base::{first, load_chunk, open_library, put_global, set, subtable};
use crate::collection::release_all;
use crate::files::{Access, FileAccess};
use crate::io::{cannot, skip_comment};
use crate::resolver::{Unresolved, find_crate};
use crate::stream::BUFFER;
use crate::string::{push_buffer, push_bytes, string_in, text};

/// The registry's table of the loaders that `package.preload` holds, PUC-Rio's
/// `LUA_PRELOAD_TABLE`.
const PRELOAD: &[u8] = b"_PRELOAD";

/// The registry's table of the host's modules, which the first module the host adds makes: each
/// name's module once it has loaded, or a [`Source`] for a source module that hasn't (ADR-0071).
/// No script reaches it, even with `package`.
const HOST_MODULES: &[u8] = b"_HOST_MODULES";

/// What a host's source module gets after its name, and what `require` returns after a module it
/// has just loaded from the host, as the preload searcher's data is `:preload:`.
const HOST_DATA: &[u8] = b":host:";

/// Where a host's source module comes from, as an error that loads one names it.
const FROM_HOST: &str = "the host";

/// The default `package.path`: the current folder's modules, as files and as folders with an
/// `init.lit` (ADR-0070).
const PATH: &[u8] = b"./?.lit;./?/init.lit";

/// `package.config`: the directory separator, the templates' separator, the mark a name replaces,
/// the mark of the executable's folder, and the mark a C module's name ignores, a line each, as
/// PUC-Rio has them on Linux.
const CONFIG: &[u8] = b"/\n;\n?\n!\n-\n";

/// What `package.loadlib` returns as its message: PUC-Rio's `DLMSG`, for a build without dynamic
/// libraries.
const NO_DYNAMIC_LIBRARIES: &[u8] = b"dynamic libraries not enabled; check your Lua installation";

/// The functions of `package` that need nothing but their arguments.
const FUNCTIONS: [(&[u8], NativeFunction); 1] = [(b"loadlib", loadlib)];

/// The fields of `package` that a script may set, as ADR-0098 lists them, since they say how
/// `require` finds a module.
const SETTINGS: [&str; 4] = ["path", "preload", "searchers", "loaded"];

/// What opens the files a `package` library's Lua searcher and `package.searchpath` read: a folder
/// under a [`FileAccess`] policy, or anything else the host keeps modules in, such as sources
/// compiled into its binary on the web, where the standard library has no file system (ADR-0070).
///
/// A template of `package.path`, with the module's name in place of each `?`, gives the path, such
/// as `./game/rules.lit` for `require("game.rules")`. A file opens when [`Loader::open`] gives a
/// reader, and the searcher reads from it at most the state's source length, as a chunk. An error
/// of any kind means the file isn't there, and the searcher tries the next template.
///
/// # Example
///
/// ```
/// use std::io::{self, Cursor, ErrorKind, Read};
/// use std::rc::Rc;
///
/// use lunite_stdlib::{Loader, open_base, open_package};
/// use lunite_vm::{Error, Value, Vm};
///
/// /// The modules a host compiles into its binary, by path.
/// #[derive(Debug)]
/// struct Bundled;
///
/// impl Loader for Bundled {
///     fn open(&self, path: &[u8]) -> io::Result<Box<dyn Read>> {
///         match path {
///             b"./greet.lit" => Ok(Box::new(Cursor::new("return 'hello, ' + ...".as_bytes()))),
///             _ => Err(ErrorKind::NotFound.into()),
///         }
///     }
/// }
///
/// # fn main() -> Result<(), Error> {
/// let mut vm = Vm::with_seed(1)?;
/// open_base(&mut vm)?;
/// open_package(&mut vm, Rc::new(Bundled))?;
/// let chunk = vm.load_text(b"return require('greet') == 'hello, greet'", b"=demo", None)?;
/// assert_eq!(vm.call(chunk, &[])?, [Value::Boolean(true)]);
/// # Ok(())
/// # }
/// ```
pub trait Loader: fmt::Debug {
    /// Opens the file `path` names, for reading, as C's `fopen` does for PUC-Rio's searcher.
    ///
    /// # Errors
    ///
    /// Returns the error that kept the file from opening: one that doesn't exist, or one the
    /// loader keeps from the state's scripts.
    fn open(&self, path: &[u8]) -> io::Result<Box<dyn Read>>;
}

impl Loader for FileAccess {
    /// Opens the file `path` names under the policy, which resolves it as `io.open` does: a path
    /// that a directory's policy refuses, or any path under [`FileAccess::NoFiles`], fails with
    /// [`ErrorKind::PermissionDenied`] and the policy's reason, so the searcher reads it as a
    /// missing file.
    fn open(&self, path: &[u8]) -> io::Result<Box<dyn Read>> {
        self.resolve(path, Access::Read)
            .map_err(|refusal| {
                refusal.problem().map_or_else(convert::identity, |problem| {
                    io::Error::new(
                        ErrorKind::PermissionDenied,
                        String::from_utf8_lossy(problem).into_owned(),
                    )
                })
            })
            .and_then(File::open)
            .map(|file| Box::new(file) as Box<dyn Read>)
    }
}

/// The loader of a state's `package` library: the value of the userdata that the Lua searcher and
/// `package.searchpath` hold as an upvalue.
#[derive(Debug)]
struct Modules(Rc<dyn Loader>);

/// The source of a host's source module that hasn't loaded yet: the value of the userdata that
/// stands for the module in the registry's `_HOST_MODULES`. Its bytes stay outside the heap's
/// count until `require` reads them, as a file's bytes do (ADR-0071).
#[derive(Debug)]
struct Source(Box<[u8]>);

/// Puts the global `require` in `vm`, a state without the `package` library, which finds the
/// modules the host adds with [`add_module`] and [`add_source_module`] and no others: a name the
/// host didn't add raises `module 'name' not found` (ADR-0036, ADR-0071). [`open_package`] puts
/// in a `require` that looks through `package` too.
///
/// # Errors
///
/// Returns [`Error::OutOfMemory`] when the system refuses an allocation, and
/// [`Error::MemoryLimit`] when `require` would take the heap past its memory limit.
///
/// # Example
///
/// ```
/// use lunite_stdlib::{add_module, open_base, open_require};
/// use lunite_vm::{Error, Value, Vm};
///
/// # fn main() -> Result<(), Error> {
/// let mut vm = Vm::with_seed(1)?;
/// open_base(&mut vm)?;
/// open_require(&mut vm)?;
/// add_module(&mut vm, b"answer", Value::Integer(42))?;
/// let source = b"return require('answer'), pcall(require, 'string')";
/// let chunk = vm.load_text(source, b"=demo", None)?;
/// let results = vm.call(chunk, &[])?;
/// assert_eq!(results[..2], [Value::Integer(42), Value::Boolean(false)]);
/// let message = vm.heap().error_text(&Error::Value(results[2]));
/// assert_eq!(message, b"module 'string' not found");
/// # Ok(())
/// # }
/// ```
pub fn open_require(vm: &mut Vm) -> Result<(), Error> {
    let globals = vm.globals();
    let heap = vm.heap_mut();
    let require = heap.create_native(require);
    put_global(heap, globals, b"require", require)
}

/// Adds `value` as the host's module `name`, which `require(name)` returns in every state, before
/// any module of `package` (ADR-0036). It replaces a module of that name the host added before,
/// loaded or not, from the next `require` on. A `nil` module is stored as `true`, as `require`
/// stores a loader's `nil`. The module stays in the registry's `_HOST_MODULES`, which no script
/// reaches, so no script can replace it (ADR-0071).
///
/// # Errors
///
/// Returns [`Error::OutOfMemory`] when the system refuses an allocation, [`Error::MemoryLimit`]
/// when the module would take the heap past its memory limit, and [`Error::StaleHandle`] when
/// `value` refers to no live object.
pub fn add_module(vm: &mut Vm, name: &[u8], value: Value) -> Result<(), Error> {
    let value = if matches!(value, Value::Nil) {
        Value::Boolean(true)
    } else {
        value
    };
    add_entry(vm, name, value)
}

/// Adds `source`, Lunite source text, as the host's module `name`, which `require(name)`
/// compiles and runs the first time a script asks for it, as it does a file's module, and returns
/// after that without running it again (ADR-0036). It replaces a module of that name the host added
/// before, loaded or not, from the next `require` on.
///
/// The chunk is named `=name`, so a message shows `name:3:`, and it gets the name and `:host:` as
/// `...`; `require` returns its first result, or `true` when it gives `nil`, and `:host:` the first
/// time. `require` reads it as `loadfile` reads a file: past a byte order mark and a first line
/// that starts with `#`, at most the state's source length, counting a work unit for each byte, and
/// a syntax error raises `error loading module 'name' from the host:`, a line feed, a tab, and the
/// message (ADR-0071). The source's bytes stay outside the heap's count until then. The module is
/// code outside every script crate, even when a crate's code is the first to require it.
///
/// # Errors
///
/// Returns [`Error::OutOfMemory`] when the system refuses an allocation, and
/// [`Error::MemoryLimit`] when the module would take the heap past its memory limit.
///
/// # Example
///
/// ```
/// use lunite_stdlib::{add_source_module, open_base, open_require, open_string};
/// use lunite_vm::{Error, Value, Vm};
///
/// # fn main() -> Result<(), Error> {
/// let mut vm = Vm::with_seed(1)?;
/// open_base(&mut vm)?;
/// open_string(&mut vm)?;
/// open_require(&mut vm)?;
/// let greet = b"local name, data = ... return name + ' from ' + data";
/// add_source_module(&mut vm, b"greet", greet)?;
/// let source = b"local a, b = require('greet') return a, b, require('greet')";
/// let chunk = vm.load_text(source, b"=demo", None)?;
/// let results = vm.call(chunk, &[])?;
/// let texts: Vec<Vec<u8>> = results
///     .iter()
///     .map(|&value| vm.heap().error_text(&Error::Value(value)))
///     .collect();
/// assert_eq!(texts, [&b"greet from :host:"[..], b":host:", b"greet from :host:"]);
/// # Ok(())
/// # }
/// ```
pub fn add_source_module(vm: &mut Vm, name: &[u8], source: &[u8]) -> Result<(), Error> {
    vm.heap_mut()
        .create_userdata(Rc::new(Source(Box::from(source))), 0)
        .and_then(|marker| {
            let added = add_entry(vm, name, marker);
            vm.heap_mut().release(marker).and(added)
        })
}

/// Sets `entry` as the host's module `name` in the registry's `_HOST_MODULES`, which it makes when
/// the host adds its first module.
fn add_entry(vm: &mut Vm, name: &[u8], entry: Value) -> Result<(), Error> {
    vm.registry().and_then(|registry| {
        let heap = vm.heap_mut();
        subtable(heap, registry, HOST_MODULES).and_then(|host| {
            let added = set(heap, host, name, entry);
            heap.release(host).and(added)
        })
    })
}

/// Returns the names of the modules that the host added to `vm` with [`add_module`] and
/// [`add_source_module`], loaded or not, in byte order.
///
/// # Errors
///
/// Returns [`Error::OutOfMemory`] when the system refuses an allocation, and
/// [`Error::MemoryLimit`] when one would take the heap past its memory limit.
///
/// ```
/// use lunite_stdlib::{add_module, add_source_module, host_modules};
/// use lunite_vm::{Error, Value, Vm};
///
/// # fn main() -> Result<(), Error> {
/// let mut vm = Vm::with_seed(1)?;
/// add_source_module(&mut vm, b"game.rules", b"return {}")?;
/// add_module(&mut vm, b"answer", Value::Integer(42))?;
/// assert_eq!(host_modules(&mut vm)?, [&b"answer"[..], b"game.rules"]);
/// # Ok(())
/// # }
/// ```
pub fn host_modules(vm: &mut Vm) -> Result<Vec<Vec<u8>>, Error> {
    vm.registry().and_then(|registry| {
        let heap = vm.heap_mut();
        get(heap, registry, HOST_MODULES).and_then(|host| {
            let names = table_handle(host).map_or(Ok(Vec::new()), |table| keys(heap, table));
            heap.release(host).and(names)
        })
    })
}

/// Returns the bytes of each key of `table`, whose keys are strings, in byte order.
fn keys(heap: &mut Heap, table: Handle) -> Result<Vec<Vec<u8>>, Error> {
    let mut keys = Vec::new();
    let mut walked = heap.table_next(table, Value::Nil);
    while let Ok(Some((key, value))) = walked {
        if let Value::String(name) = key {
            keys.push(text(heap, name).to_vec());
        }
        walked = heap
            .release(value)
            .and_then(|()| heap.table_next(table, key))
            .and_then(|next| heap.release(key).map(|()| next));
    }
    keys.sort();
    walked.map(|_| keys)
}

/// Puts the `package` library in `vm`, with `loader` to open the files its Lua searcher reads:
/// the table `package`, in the table of globals and the registry's `_LOADED`, and the global
/// `require`, as PUC-Rio's `luaopen_package` does (ADR-0070).
///
/// `package.loaded` is the registry's `_LOADED`, which holds each library a state opened, and
/// `package.preload` the registry's `_PRELOAD`, which the preload searcher reads, so a script that
/// replaces either field changes nothing `require` reads. `require` and the searchers hold the
/// `package` table, and read `package.searchers` and `package.path` from it at each call.
///
/// # Errors
///
/// Returns [`Error::OutOfMemory`] when the system refuses an allocation, and
/// [`Error::MemoryLimit`] when the library would take the heap past its memory limit.
///
/// # Example
///
/// ```
/// use std::rc::Rc;
///
/// use lunite_stdlib::{FileAccess, open_base, open_package};
/// use lunite_vm::{Error, Value, Vm};
///
/// # fn main() -> Result<(), Error> {
/// let mut vm = Vm::with_seed(1)?;
/// open_base(&mut vm)?;
/// open_package(&mut vm, Rc::new(FileAccess::NoFiles))?;
/// let source = b"package.preload.answer = function(name, data) return name + ' ' + data end
///     return require('answer') == 'answer :preload:', package.loaded.answer == 'answer :preload:'";
/// let chunk = vm.load_text(source, b"=demo", None)?;
/// assert_eq!(vm.call(chunk, &[])?, [Value::Boolean(true), Value::Boolean(true)]);
///
/// let chunk = vm.load_text(b"return require('missing')", b"=demo", None)?;
/// let error = vm.call(chunk, &[]).unwrap_err();
/// assert_eq!(
///     vm.heap().error_text(&error),
///     b"demo:1: module 'missing' not found:\n\t\
///       no field package.preload['missing']\n\t\
///       no file './missing.lit'\n\t\
///       no file './missing/init.lit'"
/// );
/// # Ok(())
/// # }
/// ```
pub fn open_package(vm: &mut Vm, loader: Rc<dyn Loader>) -> Result<(), Error> {
    let globals = vm.globals();
    vm.registry().and_then(|registry| {
        open_library(vm, "package", &SETTINGS, &FUNCTIONS, 8, |heap, library| {
            heap.create_userdata(Rc::new(Modules(loader)), 0)
                .and_then(|modules| {
                    let filled = fill(heap, registry, library, modules);
                    heap.release(modules).and(filled)
                })
                .and_then(|()| {
                    let require = heap.create_native_with_upvalues(require, &[library]);
                    put_global(heap, globals, b"require", require)
                })
        })
    })
}

/// Puts in the `package` table `library` its fields but `loadlib`: `searchpath` and the Lua
/// searcher with `modules`, the userdata of the loader, as an upvalue, the searchers, the paths,
/// `config`, and the registry's `_LOADED` and `_PRELOAD`.
fn fill(heap: &mut Heap, registry: Value, library: Value, modules: Value) -> Result<(), Error> {
    let searchpath = heap.create_native_with_upvalues(searchpath, &[modules]);
    put(heap, library, b"searchpath", searchpath)
        .and_then(|()| {
            let searchers = heap.create_table(2, 0).and_then(|searchers| {
                let filled =
                    add_searcher(heap, searchers, 0, search_preload, &[library]).and_then(|()| {
                        add_searcher(heap, searchers, 1, search_lua, &[library, modules])
                    });
                filled.map(|()| searchers)
            });
            put(heap, library, b"searchers", searchers)
        })
        .and_then(|()| put_string(heap, library, b"path", PATH))
        .and_then(|()| put_string(heap, library, b"cpath", b""))
        .and_then(|()| put_string(heap, library, b"config", CONFIG))
        .and_then(|()| {
            let loaded = subtable(heap, registry, LOADED);
            put(heap, library, b"loaded", loaded)
        })
        .and_then(|()| {
            let preload = subtable(heap, registry, PRELOAD);
            put(heap, library, b"preload", preload)
        })
}

/// Sets entry `n` of the table `searchers` to a new native function that runs `function`, with
/// `upvalues`.
fn add_searcher(
    heap: &mut Heap,
    searchers: Value,
    n: i64,
    function: NativeFunction,
    upvalues: &[Value],
) -> Result<(), Error> {
    heap.create_native_with_upvalues(function, upvalues)
        .and_then(|searcher| {
            let set = table_handle(searchers).map_or(Ok(()), |table| {
                heap.table_set(table, Value::Integer(n), searcher)
            });
            heap.release(searcher).and(set)
        })
}

/// Sets the field `name` of `table` to `made`, a new value that the caller owns, which it then
/// releases.
pub(crate) fn put(
    heap: &mut Heap,
    table: Value,
    name: &[u8],
    made: Result<Value, Error>,
) -> Result<(), Error> {
    made.and_then(|value| {
        let set = set(heap, table, name, value);
        heap.release(value).and(set)
    })
}

/// Sets the field `name` of `table` to a new string of `bytes`.
fn put_string(heap: &mut Heap, table: Value, name: &[u8], bytes: &[u8]) -> Result<(), Error> {
    let string = heap.create_string(bytes);
    put(heap, table, name, string)
}

/// `package.loadlib(path, init)`: returns `nil`, PUC-Rio's message for a build without dynamic
/// libraries, and `absent`, since no C library loads (ADR-0017).
fn loadlib(call: &mut NativeCall<'_>) -> Result<(), Error> {
    check_string(call, 1)?;
    check_string(call, 2)?;
    call.push(Value::Nil)
        .and_then(|()| push_bytes(call, NO_DYNAMIC_LIBRARIES))
        .and_then(|()| push_bytes(call, b"absent"))
}

/// Returns the bytes of the string argument `n`, up to its first zero byte, as C reads the string
/// `luaL_checkstring` gives and [`copied_name`] copies it.
fn name_argument(call: &mut NativeCall<'_>, n: usize) -> Result<Vec<u8>, Error> {
    check_string(call, n).and_then(|handle| copied_name(call, handle))
}

/// Returns the bytes of the string argument `n`, up to its first zero byte, or `default` when it
/// is `nil` or absent, as C reads the string `luaL_optstring` gives and [`copied_name`] copies it.
fn optional_argument(
    call: &mut NativeCall<'_>,
    n: usize,
    default: &[u8],
) -> Result<Vec<u8>, Error> {
    opt_string(call, n)?.map_or_else(|| Ok(default.to_vec()), |handle| copied_name(call, handle))
}

/// Returns the loader that upvalue `n` of the running native function holds, in its userdata.
fn loader_at(call: &mut NativeCall<'_>, n: usize) -> Option<Rc<Modules>> {
    call.upvalue(n)
        .and_then(|modules| userdata_at::<Modules>(call.heap(), modules))
}

/// `package.searchpath(name, path [, sep [, rep]])`: returns the first file of `path` that opens,
/// with `name` in place of each `?`, after each `sep` in it, `.` by default, is replaced by `rep`,
/// `/` by default; or `nil` and the message that lists the files it tried, as PUC-Rio's
/// `ll_searchpath` does.
///
/// It checks its arguments from the last to the first, as PUC-Rio Lua 5.5.1 built by GCC on
/// x86-64 Linux checks them, since C leaves the order of a call's arguments to the compiler and
/// GCC evaluates them from the right, so a call with two bad arguments names the same one.
fn searchpath(call: &mut NativeCall<'_>) -> Result<(), Error> {
    // Each copy is held while the next one is made.
    let rep = optional_argument(call, 4, b"/")?;
    call.holding(rep.len(), 1, |call| {
        let sep = optional_argument(call, 3, b".")?;
        call.holding(sep.len(), 1, |call| {
            let path = name_argument(call, 2)?;
            call.holding(path.len(), 1, |call| {
                let name = name_argument(call, 1)?;
                let loader = loader_at(call, 0);
                call.holding(name.len(), 1, |call| {
                    search(call, loader.as_deref(), &name, &path, &sep, &rep)
                })
            })
        })
    })
    .and_then(|found| match found {
        Ok((file, _)) => push_buffer(call, file),
        Err(message) => call
            .push(Value::Nil)
            .and_then(|()| push_buffer(call, message)),
    })
}

/// A file that a search found: its name, and the reader it opened with.
type Opened = (Vec<u8>, Box<dyn Read>);

/// Searches `path`, templates parted by `;`, for the first file that `loader` opens, with `name`
/// in place of each `?`, after each `sep` in `name` is replaced by `rep` when `sep` isn't empty,
/// as PUC-Rio's `searchpath` does. Returns the file and its reader, or the message that lists the
/// files it tried: `no file '...'` for each, parted by a newline and a tab.
///
/// Each byte it makes counts a work unit, and the memory limit must have room for it (ADR-0060).
fn search(
    call: &mut NativeCall<'_>,
    loader: Option<&Modules>,
    name: &[u8],
    path: &[u8],
    sep: &[u8],
    rep: &[u8],
) -> Result<Result<Opened, Vec<u8>>, Error> {
    let mut files = Vec::new();
    if sep.is_empty() {
        substitute(call, &mut files, path, b"?", name)
    } else {
        let mut named = Vec::new();
        substitute(call, &mut named, name, sep, rep)
            .and_then(|()| substitute(call, &mut files, path, b"?", &named))
    }?;
    // An empty path names no file, as PUC-Rio's `getnextfilename` finds none in it.
    let names = || {
        files
            .split(|&byte| byte == b';')
            .filter(|_| !files.is_empty())
    };
    let longest = names().map(<[u8]>::len).max().unwrap_or(0);
    room_for_copies(call.heap(), longest)?;
    let opened = names().find_map(|file| {
        loader
            .and_then(|loader| loader.0.open(file).ok())
            .map(|reader| (file, reader))
    });
    if let Some((file, reader)) = opened {
        return joined(call.heap(), &[file.into()]).map(|file| Ok((file, reader)));
    }
    let mut tried = Vec::new();
    append(call.heap(), &mut tried, &["no file '".into()])
        .and_then(|()| substitute(call, &mut tried, &files, b";", b"'\n\tno file '"))
        .and_then(|()| append(call.heap(), &mut tried, &["'".into()]))
        .map(|()| Err(tried))
}

/// Adds `text` to `result` with each `pattern` in it, which mustn't be empty, replaced by `with`,
/// left to right and without overlap, as PUC-Rio's `luaL_gsub` and `luaL_addgsub` replace them with
/// C's `strstr`. Each byte it compares counts a work unit, as a plain `string.find` counts them,
/// and so does each byte it adds, for which the memory limit must have room first (ADR-0060).
fn substitute(
    call: &mut NativeCall<'_>,
    result: &mut Vec<u8>,
    text: &[u8],
    pattern: &[u8],
    with: &[u8],
) -> Result<(), Error> {
    let (mut copied, mut start) = (0, 0);
    while let Some(window) = text.get(start..start + pattern.len()) {
        let compared = window
            .iter()
            .zip(pattern)
            .take_while(|(a, b)| a == b)
            .count();
        let found = compared == pattern.len();
        call.heap().spend(compared + usize::from(!found))?;
        if found {
            add(call, result, &[(&text[copied..start]).into(), with.into()])?;
            start += pattern.len();
            copied = start;
        } else {
            start += 1;
        }
    }
    add(call, result, &[(&text[copied..]).into()])
}

/// Runs `run` with a new string of the name in the string `handle`, up to its first zero byte, as
/// C reads it, after counting a work unit for each byte of the string. The state holds the name
/// while `run` loads other code, and nothing else needs a copy of it.
fn with_name(
    call: &mut NativeCall<'_>,
    handle: Handle,
    run: impl FnOnce(&mut NativeCall<'_>, Handle) -> Result<(), Error>,
) -> Result<(), Error> {
    name_string(call, handle).and_then(|name| {
        let done = string_in(&name).map_or(Ok(()), |name| run(call, name));
        call.heap().release(name).and(done)
    })
}

/// Returns the string that [`with_name`] makes, as a counted reference that the caller owns.
#[inline(never)]
fn name_string(call: &mut NativeCall<'_>, handle: Handle) -> Result<Value, Error> {
    copied_name(call, handle).and_then(|name| call.heap().create_string_from(name))
}

/// The searcher at 0 of `package.searchers`, `searcher_preload`: returns the loader that the
/// registry's `_PRELOAD` holds for the name, and `:preload:`, or the message
/// `no field package.preload['name']`.
fn search_preload(call: &mut NativeCall<'_>) -> Result<(), Error> {
    let name = check_string(call, 1)?;
    with_name(call, name, |call, name| {
        call.registry()
            .and_then(|registry| get(call.heap(), registry, PRELOAD))
            .and_then(|preload| {
                let found = call.index(preload, Value::String(name));
                call.heap().release(preload).and(found)
            })
            .and_then(|loader| match loader {
                Value::Nil => {
                    let message = [
                        "no field package.preload['".into(),
                        name.into(),
                        "']".into(),
                    ];
                    joined(call.heap(), &message).and_then(|message| push_buffer(call, message))
                }
                loader => call
                    .push(loader)
                    .and_then(|()| push_bytes(call, b":preload:")),
            })
    })
}

/// Returns `object[name]`, through its metamethods, as a counted reference that the caller owns.
fn index_by(call: &mut NativeCall<'_>, object: Value, name: &[u8]) -> Result<Value, Error> {
    call.heap().create_string(name).and_then(|key| {
        let value = call.index(object, key);
        call.heap().release(key).and(value)
    })
}

/// The searcher at 1 of `package.searchers`, `searcher_Lua`: searches `package.path` for the
/// name's file, with each `.` in the name a `/`, and returns the function of its chunk and the
/// file's name, or the message that lists the files it tried.
fn search_lua(call: &mut NativeCall<'_>) -> Result<(), Error> {
    let name = name_argument(call, 1)?;
    // Reading `package.path` can run a script's code.
    call.holding(name.len(), 1, |call| {
        field_of_package(call, b"path").and_then(|path| load_from(call, &name, path))
    })
}

/// Searches the templates of `path`, the bytes of `package.path`, for the file of the module
/// `name`, and pushes what [`search_lua`] returns. It is a function of its own so that its frame,
/// which holds a buffer of the file's bytes, isn't on the native stack while `package.path` is read
/// (ADR-0110).
#[inline(never)]
fn load_from(call: &mut NativeCall<'_>, name: &[u8], path: Vec<u8>) -> Result<(), Error> {
    let loader = loader_at(call, 1);
    let found = call.holding(path.len(), 1, |call| {
        search(call, loader.as_deref(), name, &path, b".", b"/")
    });
    // The module's source needs the room more than the path does.
    drop(path);
    match found? {
        Ok((file, reader)) => load_module(call, name, file, reader),
        Err(message) => push_buffer(call, message),
    }
}

/// Returns the bytes of the string that the field `name` of the `package` table holds, read
/// through its metamethods, up to their first zero byte, as PUC-Rio's `findfile` reads
/// `package.path`, or raises `'package.path' must be a string` for any other value.
fn field_of_package(call: &mut NativeCall<'_>, name: &[u8]) -> Result<Vec<u8>, Error> {
    let package = call.upvalue(0).unwrap_or(Value::Nil);
    let field = index_by(call, package, name)?;
    let bytes = match field {
        Value::String(handle) => copied_name(call, handle),
        _ => {
            let message = [&b"'package."[..], name, b"' must be a string"].concat();
            Err(raise(call, &message))
        }
    };
    call.heap().release(field).and(bytes)
}

/// Reads the chunk of the module `name` from `reader`, the file `file` opened, as `loadfile`
/// reads one, and pushes its function and the file's name, or raises
/// `error loading module 'name' from file 'file':` and the reason, as PUC-Rio's `checkload` does.
fn load_module(
    call: &mut NativeCall<'_>,
    name: &[u8],
    file: Vec<u8>,
    mut reader: Box<dyn Read>,
) -> Result<(), Error> {
    let function = call.holding(file.len(), 1, |call| {
        let from = ["file '".into(), file.as_slice().into(), "'".into()];
        let longest = longest_source(call);
        let read = read_source(call, &mut reader, longest);
        drop(reader);
        match read? {
            Some(bytes) => joined(call.heap(), &["@".into(), file.as_slice().into()])
                .and_then(|chunk| compile(call, name.into(), &chunk, &from, bytes)),
            None => cannot(call.heap(), &file, "read", None)
                .and_then(|message| Err(loading_error(call, name.into(), &from, &message))),
        }
    })?;
    call.push(function).and_then(|()| push_buffer(call, file))
}

/// Returns the most bytes of a module that its searcher reads: one past the state's source length,
/// so that a longer source is read far enough for the compiler to refuse it.
fn longest_source(call: &mut NativeCall<'_>) -> u64 {
    u64::from(call.heap().limits().source_len).saturating_add(1)
}

/// Compiles `bytes`, the source of the module `name` that `from` names, as the chunk `chunk`, past
/// a byte order mark and a first line that starts with `#`, with mode `bt`, as `loadfile` reads a
/// file, and returns its function. A precompiled module loads only in a state whose host granted
/// binary chunks (ADR-0073). A syntax error raises
/// `error loading module 'name' from <from>:`, a line feed, a tab, and its message, as PUC-Rio's
/// `checkload` raises it.
fn compile(
    call: &mut NativeCall<'_>,
    name: Fragment<'_>,
    chunk: &[u8],
    from: &[Fragment<'_>],
    bytes: Vec<u8>,
) -> Result<Value, Error> {
    let source = skip_comment(bytes);
    match load_chunk(call, &source, chunk, None, None) {
        Err(Error::Syntax(message)) => Err(loading_error(call, name, from, &message)),
        loaded => loaded,
    }
}

/// Returns the error `error loading module 'name' from <from>:`, a line feed, a tab, and `message`,
/// with the caller's position before it, as PUC-Rio's `checkload` raises it.
fn loading_error(
    call: &mut NativeCall<'_>,
    name: Fragment<'_>,
    from: &[Fragment<'_>],
    message: &[u8],
) -> Error {
    let start = ["error loading module '".into(), name, "' from ".into()];
    let end = [":\n\t".into(), message.into()];
    raise_of(call, &[&start, from, &end].concat())
}

/// Reads what `reader` holds, at most `longest` bytes, a buffer at a time, counting a work unit for
/// each byte and making room for them under the memory limit before the source grows, as `io`
/// reads a file (ADR-0068). Returns the bytes, or `None` when the reader fails, which PUC-Rio
/// reports as `cannot read` without the system's message.
fn read_source(
    call: &mut NativeCall<'_>,
    reader: &mut dyn Read,
    longest: u64,
) -> Result<Option<Vec<u8>>, Error> {
    let mut bytes = Vec::new();
    let mut buffer = [0; BUFFER];
    loop {
        let left = longest.saturating_sub(u64::try_from(bytes.len()).unwrap_or(u64::MAX));
        let room = usize::try_from(left).unwrap_or(BUFFER).min(BUFFER);
        match reader.read(&mut buffer[..room]) {
            Ok(0) => return Ok(Some(bytes)),
            Ok(got) => add(call, &mut bytes, &[(&buffer[..got]).into()])?,
            Err(_) => return Ok(None),
        }
    }
}

/// `require(name)`: returns the module `name`, loaded once. The host's module of the name comes
/// first: the one the registry's `_HOST_MODULES` holds, run first when it is a source module that
/// hasn't loaded, and stored there, and `:host:` after it the first time (ADR-0071). Next comes the
/// module of a script crate that the state's [`Resolver`](crate::Resolver) gives for the name and
/// the crate whose code called `require`, and `:crate:` after it the first time.
///
/// Code outside every crate, in a state with `package`, which the upvalue 0 of this `require`
/// holds, goes on when the name's first part is no crate's, as PUC-Rio's `ll_require` does: the
/// value `package.loaded[name]` holds when it is neither `nil` nor `false`
/// (ADR-0026); otherwise the value of the loader that the first of `package.searchers` to find one
/// gives, called with the name and the searcher's data, which it stores in `package.loaded[name]`,
/// or `true` when it gives `nil` and stores nothing, and the searcher's data after it. Any other
/// name raises `module 'name' not found`.
///
/// The loader runs with a plain call, so a yield inside it raises
/// `attempt to yield across a C-call boundary`, as in PUC-Rio, and a loop of modules that require
/// each other runs until the plain calls nested at once reach their limit.
///
/// Up to 200 calls of `require` may nest, so what each does without running a script's code is in
/// functions that have returned before the module runs, such as [`find`], and takes the native
/// stack only once (ADR-0110).
fn require(call: &mut NativeCall<'_>) -> Result<(), Error> {
    let handle = check_string(call, 1)?;
    with_name(call, handle, |call, name| {
        call.registry()
            .and_then(|registry| get(call.heap(), registry, HOST_MODULES))
            .and_then(|host| {
                let original = Value::String(handle);
                let required = match find(call, host, name, original) {
                    Ok(Found::Loaded) => Ok(()),
                    Ok(Found::Source(module)) => run_source(call, &module),
                    Ok(Found::Package(hint)) => {
                        require_in(call, Hints { host, hint }, name, original)
                    }
                    Err(error) => Err(error),
                };
                call.heap().release(host).and(required)
            })
    })
}

/// What `require` found for a name, before it runs any of a script's code.
pub(crate) enum Found {
    /// A module that had loaded, which is pushed.
    Loaded,
    /// A source module that hasn't, a host's or a script crate's.
    Source(Compiled),
    /// Neither, so `package` may have the module. The hint is for a name that means nothing there
    /// either.
    Package(Option<String>),
}

/// Finds the module `name`: the host's, from `host`, the registry's `_HOST_MODULES`, or `nil`
/// before the host adds a module; then a script crate's; then, for code outside every crate in a
/// state with `package`, one that `package` may have. `original` is the name as `require` got it,
/// which a loader gets.
#[inline(never)]
fn find(
    call: &mut NativeCall<'_>,
    host: Value,
    name: Handle,
    original: Value,
) -> Result<Found, Error> {
    table_handle(host)
        .map_or(Ok(Value::Nil), |table| {
            call.heap().table_get(table, Value::String(name))
        })
        .and_then(|entry| match entry {
            Value::Nil => find_added(call, host, name),
            entry => find_host(call, host, name, original, entry),
        })
}

/// Finds the module that `name` means to the code that called `require`, when it isn't one of the
/// host's: a script crate's, or else one that `package` may have, as [`find`] describes.
fn find_added(call: &mut NativeCall<'_>, host: Value, name: Handle) -> Result<Found, Error> {
    let from = call.caller_owner();
    let hint = match find_crate(call, from, name)? {
        Ok(found) => return Ok(found),
        Err(Unresolved::Refused { message }) => return Err(raise(call, message.as_bytes())),
        Err(Unresolved::NoCrate { hint }) if from.is_none() && call.upvalue(0).is_some() => {
            return Ok(Found::Package(hint));
        }
        Err(Unresolved::NoCrate { hint } | Unresolved::NoModule { hint }) => hint,
    };
    Err(not_found(call, Hints { host, hint }, name, None))
}

/// Pushes the host's module `entry`, a counted reference that the call takes over, which
/// `_HOST_MODULES`, `host`, holds for `name`, or compiles it when `entry` is its [`Source`], in
/// whose place `host` keeps the module once it has run.
fn find_host(
    call: &mut NativeCall<'_>,
    host: Value,
    name: Handle,
    original: Value,
    entry: Value,
) -> Result<Found, Error> {
    match userdata_at::<Source>(call.heap(), entry) {
        Some(source) => call.heap().release(entry).and_then(|()| {
            let loading = Loading {
                name: name.into(),
                from: &[FROM_HOST.into()],
                data: HOST_DATA,
                source: &source.0,
                owner: None,
            };
            compiled(call, host, Value::String(name), original, &loading).map(Found::Source)
        }),
        None => call.push(entry).map(|()| Found::Loaded),
    }
}

/// A source module that hasn't loaded, a host's or a script crate's, as [`compiled`] reads it.
pub(crate) struct Loading<'a> {
    /// The module's name, which its chunk has and an error that loads it gives.
    pub(crate) name: Fragment<'a>,
    /// Where the module comes from, as an error that loads it names it.
    pub(crate) from: &'a [Fragment<'a>],
    /// What the module gets after its name, and what `require` returns after the module.
    pub(crate) data: &'static [u8],
    /// The module's source.
    pub(crate) source: &'a [u8],
    /// The script crate that the module's functions belong to, or `None` for a host's module,
    /// whichever code requires it first.
    pub(crate) owner: Option<Owner>,
}

/// A source module that is compiled and hasn't run, as [`run_source`] runs it. It holds a counted
/// reference to each value.
pub(crate) struct Compiled {
    /// The function of the module's chunk.
    function: Value,
    /// The first value the function gets, the module's name.
    given: Value,
    /// The text of the second, which `require` returns after the module.
    data: &'static [u8],
    /// The table that keeps the module once it has run.
    cache: Value,
    /// The module's key in that table.
    key: Value,
}

/// Reads and compiles the source module `loading` as a file's module is read, to run with `given`,
/// its name, and to be kept in the table `cache` for `key`.
pub(crate) fn compiled(
    call: &mut NativeCall<'_>,
    cache: Value,
    key: Value,
    given: Value,
    loading: &Loading<'_>,
) -> Result<Compiled, Error> {
    let longest = longest_source(call);
    // A reader over bytes in memory never fails, so the read gives the bytes.
    let function =
        read_source(call, &mut Cursor::new(loading.source), longest).and_then(|read| {
            let bytes = read.unwrap_or_default();
            joined(call.heap(), &["=".into(), loading.name])
                .and_then(|chunk| compile(call, loading.name, &chunk, loading.from, bytes))
        })?;
    let heap = call.heap();
    heap.set_owner(function, loading.owner)
        .and_then(|()| {
            [given, cache, key]
                .into_iter()
                .try_for_each(|value| heap.increment(value))
        })
        .map(|()| Compiled {
            function,
            given,
            data: loading.data,
            cache,
            key,
        })
}

/// Runs the source module `module`, stores its first result in its cache, or `true` for `nil`, and
/// pushes that and its data.
fn run_source(call: &mut NativeCall<'_>, module: &Compiled) -> Result<(), Error> {
    let results = call.heap().create_string(module.data).and_then(|data| {
        let results = call.call(module.function, &[module.given, data]);
        call.heap().release(data).and(results)
    });
    keep_module(call, module, results)
}

/// Stores and pushes what `module` gave, the first of `results`, as [`run_source`] describes, and
/// releases what `module` holds.
#[inline(never)]
fn keep_module(
    call: &mut NativeCall<'_>,
    module: &Compiled,
    results: Result<Vec<Value>, Error>,
) -> Result<(), Error> {
    let kept = call
        .heap()
        .release(module.function)
        .and(results)
        .and_then(|results| first(call, results))
        .and_then(|value| {
            // A module that gives nothing loads as `true`, as `require` stores a loader's `nil`.
            let value = if matches!(value, Value::Nil) {
                Value::Boolean(true)
            } else {
                value
            };
            let stored = table_handle(module.cache).map_or(Ok(()), |table| {
                call.heap().table_set(table, module.key, value)
            });
            call.push(value).and(stored)
        })
        .and_then(|()| push_bytes(call, module.data));
    [module.given, module.key, module.cache]
        .into_iter()
        .map(|value| call.heap().release(value))
        .fold(kept, Result::and)
}

/// What the hint of a module not found comes from.
struct Hints {
    /// The registry's `_HOST_MODULES`, or `nil`: the closest name in it is the hint.
    host: Value,
    /// What the state's [`Resolver`](crate::Resolver) says, which is the hint when no name is
    /// close.
    hint: Option<String>,
}

/// Returns the error of the module `name` that the host didn't add, no script crate gave, and, in
/// a state with `package`, no searcher found: `module 'name' not found`, then a colon and `tried`,
/// what the searchers said, when there is `package`.
///
/// When the error leaves the script, so that only the host sees it, it is
/// [`Error::ModuleNotFound`] inside [`Error::Runtime`], with the caller's position and the hint
/// that `hints` gives: the host's module whose name is closest to `name` (ADR-0071), or else what
/// the resolver of script crates says. Otherwise it is the string of its message, with the caller's
/// position before it, as PUC-Rio's `luaL_error` raises it, so a script sees the same bytes either
/// way.
#[inline(never)]
fn not_found(
    call: &mut NativeCall<'_>,
    hints: Hints,
    name: Handle,
    tried: Option<Vec<u8>>,
) -> Error {
    if call.error_leaves_script() {
        return joined(call.heap(), &[name.into()]).map_or_else(convert::identity, |name| {
            let hint = call
                .did_you_mean(&name, &[hints.host])
                .or_else(|| hints.hint.map(|hint| Hint::Text(hint.into())));
            let kind = Error::ModuleNotFound {
                name: name.into_boxed_slice(),
                tried: tried.map(Vec::into_boxed_slice),
            };
            let mut error = RuntimeError::new(kind, call.position(1), None);
            error.hint = hint;
            Error::Runtime(Box::new(error))
        });
    }
    let tried = tried.as_deref();
    let message = [
        "module '".into(),
        name.into(),
        "' not found".into(),
        tried.map_or("", |_| ":").into(),
        tried.unwrap_or_default().into(),
    ];
    raise_of(call, &message)
}

/// Pushes the module that the registry's `_LOADED`, which `package.loaded` is at first, holds for
/// `name`, loading it first unless it is there; `original` is the name as `require` got it, which
/// the loader gets, and `hints` gives the hint of a module not found.
#[inline(never)]
fn require_in(
    call: &mut NativeCall<'_>,
    hints: Hints,
    name: Handle,
    original: Value,
) -> Result<(), Error> {
    loaded_table(call).and_then(|loaded| {
        // The hint waits while the searchers run.
        let held = hints.hint.as_ref().map_or(0, String::capacity);
        let found = call.holding(held, 1, |call| find_in_package(call, hints, loaded, name));
        let required = match found {
            Ok(Some((loader, data))) => {
                let results = call.call(loader, &[original, data]);
                keep_loaded(call, loaded, Value::String(name), (loader, data), results)
            }
            Ok(None) => Ok(()),
            Err(error) => Err(error),
        };
        call.heap().release(loaded).and(required)
    })
}

/// Returns the registry's `_LOADED`, as a counted reference that the caller owns.
#[inline(never)]
fn loaded_table(call: &mut NativeCall<'_>) -> Result<Value, Error> {
    call.registry()
        .and_then(|registry| subtable(call.heap(), registry, LOADED))
}

/// Pushes the module that `loaded` holds for `name`, and returns `None`, or, when it holds none,
/// returns the loader that a searcher finds and its data, each a counted reference that the caller
/// owns.
fn find_in_package(
    call: &mut NativeCall<'_>,
    hints: Hints,
    loaded: Value,
    name: Handle,
) -> Result<Option<(Value, Value)>, Error> {
    match call.index(loaded, Value::String(name))? {
        Value::Nil | Value::Boolean(false) => {
            let searchers = searchers(call)?;
            let found = find_loader(call, hints, searchers, name);
            call.heap()
                .release(Value::Table(searchers))
                .and(found)
                .map(Some)
        }
        present => call.push(present).map(|()| None),
    }
}

/// Stores the module that a loader gave, the first of `results`, in `loaded[key]`, and pushes what
/// that then holds and the loader's data. It takes over `ran`, the loader and its data.
#[inline(never)]
fn keep_loaded(
    call: &mut NativeCall<'_>,
    loaded: Value,
    key: Value,
    ran: (Value, Value),
    results: Result<Vec<Value>, Error>,
) -> Result<(), Error> {
    let (loader, data) = ran;
    let module = results
        .and_then(|results| first(call, results))
        .and_then(|module| store(call, loaded, key, module));
    let released = call.heap().release(loader);
    match module.and_then(|module| released.map(|()| module)) {
        Ok(module) => call.push(module).and_then(|()| call.push(data)),
        Err(error) => call.heap().release(data).and(Err(error)),
    }
}

/// Stores `module`, a counted reference that the call takes over, in `loaded[key]` unless it is
/// `nil`, and returns what `loaded[key]` then holds, as a counted reference that the caller owns,
/// storing `true` there first when it holds `nil`.
fn store(
    call: &mut NativeCall<'_>,
    loaded: Value,
    key: Value,
    module: Value,
) -> Result<Value, Error> {
    let stored = if matches!(module, Value::Nil) {
        Ok(())
    } else {
        let set = call.set_index(loaded, key, module);
        call.heap().release(module).and(set)
    };
    stored
        .and_then(|()| call.index(loaded, key))
        .and_then(|held| match held {
            Value::Nil => call
                .set_index(loaded, key, Value::Boolean(true))
                .map(|()| Value::Boolean(true)),
            held => Ok(held),
        })
}

/// What one searcher gave.
enum Step {
    /// A loader and its data, each a counted reference that the caller owns.
    Found(Value, Value),
    /// No loader: the next searcher is tried.
    Next,
    /// No searcher is left.
    End,
}

/// Returns the table `package.searchers`, a counted reference that the caller owns.
#[inline(never)]
fn searchers(call: &mut NativeCall<'_>) -> Result<Handle, Error> {
    let package = call.upvalue(0).unwrap_or(Value::Nil);
    let searchers = index_by(call, package, b"searchers")?;
    if let Some(table) = table_handle(searchers) {
        return Ok(table);
    }
    let error = raise(call, b"'package.searchers' must be a table");
    call.heap().release(searchers).and(Err(error))
}

/// Returns the loader and its data that the first of `searchers`, `package.searchers`, to find one
/// gives for `name`, as PUC-Rio's `findloader` does, or raises `module 'name' not found:` and each
/// searcher's message, a line each, with the hint that `hints` gives when the error leaves the
/// script.
///
/// Each searcher tried counts a work unit, so a long list of searchers stops at the instruction
/// limit.
#[inline(never)]
fn find_loader(
    call: &mut NativeCall<'_>,
    hints: Hints,
    searchers: Handle,
    name: Handle,
) -> Result<(Value, Value), Error> {
    let mut message = b"\n\t".to_vec();
    let mut n = 0;
    loop {
        match try_searcher(call, searchers, n, Value::String(name), &mut message)? {
            Step::Found(loader, data) => return Ok((loader, data)),
            Step::Next => n += 1,
            Step::End => {
                message.truncate(message.len().saturating_sub(2));
                return Err(not_found(call, hints, name, Some(message)));
            }
        }
    }
}

/// Calls entry `n` of the table `searchers` with `key`, and returns what it gave: a loader, a
/// message, which it adds to `message` with a newline and a tab after it, or neither.
fn try_searcher(
    call: &mut NativeCall<'_>,
    searchers: Handle,
    n: i64,
    key: Value,
    message: &mut Vec<u8>,
) -> Result<Step, Error> {
    call.heap()
        .spend(1)
        .and_then(|()| call.heap().table_get(searchers, Value::Integer(n)))
        .and_then(|searcher| {
            if matches!(searcher, Value::Nil) {
                return Ok(Step::End);
            }
            let results = call.holding(message.capacity(), 1, |call| call.call(searcher, &[key]));
            call.heap()
                .release(searcher)
                .and(results)
                .and_then(|results| judge(call, results, message))
        })
}

/// Returns what a searcher's `results` say, which the call takes over: the first two, when the
/// first is a function, or `Next`, after adding the first to `message` when it is a string.
#[inline(never)]
fn judge(
    call: &mut NativeCall<'_>,
    mut results: Vec<Value>,
    message: &mut Vec<u8>,
) -> Result<Step, Error> {
    let result = |n: usize| results.get(n).copied().unwrap_or(Value::Nil);
    let (first, second) = (result(0), result(1));
    // The first two go after the others, whose list then serves for what is released.
    let taken = results.len().min(2);
    results.rotate_left(taken);
    let added = match first {
        Value::Function(_) | Value::Native(_) => {
            results.truncate(results.len() - taken);
            return release_all(call.heap(), results).map(|()| Step::Found(first, second));
        }
        Value::String(handle) => spend_bytes(call, handle)
            .and_then(|()| add(call, message, &[handle.into(), "\n\t".into()])),
        _ => Ok(()),
    };
    release_all(call.heap(), results)
        .and(added)
        .map(|()| Step::Next)
}
