//! The modules of script crates, which `require` finds after the host's and before those of
//! `package`, as the [package spec] describes (ADR-0038: packages and modules; ADR-0081: packages
//! are Rust crates). A [`Resolver`] that the host gives a state with [`set_resolver`] says which
//! module a name means to the code that calls `require`, and each module loads once, into a cache
//! that no script reaches.
//!
//! It is a module of its own because it is the one place where the standard library meets script
//! crates, whose graph it doesn't know: the `lunite` crate implements the trait with the module
//! graph of `lunite-package`.
//!
//! [package spec]: https://github.com/jabbott-iii/Lunite/blob/main/docs/specs/package.md#how-a-state-uses-the-graph

use std::fmt;
use std::rc::Rc;

use lunite_vm::{Arenas, Error, Handle, NativeCall, Owner, Value, Vm};

use crate::arguments::{get, room_for_copies, spend_bytes, table_handle, userdata_at};
use crate::base::subtable;
use crate::package::{Found, Loading, compiled, put};
use crate::string::text;

/// The registry's userdata of the state's [`Resolver`], which the host sets. No script reaches it,
/// even with `package`.
const RESOLVER: &[u8] = b"_CRATE_RESOLVER";

/// The registry's table of the crates' modules, which the first one that loads makes: each module
/// that has loaded, by its crate's number, a colon, and its name inside the crate. No script
/// reaches it, even with `package`.
const CRATE_MODULES: &[u8] = b"_CRATE_MODULES";

/// What a crate's module gets after its name, and what `require` returns after a module it has just
/// loaded from a crate, as a host's module has `:host:`.
const CRATE_DATA: &[u8] = b":crate:";

/// Finds the modules of the script crates in a state, for `require`.
///
/// Each crate is an [`Owner`], a number that the resolver chooses, and each function of a crate's
/// module belongs to it, so `require` can tell the resolver whose code asks. A module of a crate
/// can then mean another module by a name than code elsewhere does.
///
/// # Example
///
/// ```
/// use std::num::NonZeroU32;
/// use std::rc::Rc;
///
/// use lunite_stdlib::{CrateModule, Resolver, Unresolved, open_base, open_require, set_resolver};
/// use lunite_vm::{Error, Owner, Value, Vm};
///
/// /// One crate, `game`, whose module `rules` is its own.
/// #[derive(Debug)]
/// struct Game;
///
/// impl Resolver for Game {
///     fn resolve(
///         &self,
///         from: Option<Owner>,
///         name: &[u8],
///     ) -> Result<CrateModule<'_>, Unresolved> {
///         let game = |name, source| CrateModule {
///             owner: Owner(NonZeroU32::MIN),
///             package: "game",
///             name,
///             source,
///         };
///         match name {
///             b"game" => Ok(game("", b"return require('game.rules')")),
///             b"game.rules" if from.is_some() => Ok(game("rules", b"return 'the rules'")),
///             b"game.rules" => Err(Unresolved::Refused {
///                 message: "module 'game.rules' is private to crate 'game'".into(),
///             }),
///             _ => Err(Unresolved::NoCrate { hint: None }),
///         }
///     }
/// }
///
/// # fn main() -> Result<(), Error> {
/// let mut vm = Vm::with_seed(1)?;
/// open_base(&mut vm)?;
/// open_require(&mut vm)?;
/// set_resolver(&mut vm, Rc::new(Game))?;
/// let source = b"return require('game') == 'the rules', pcall(require, 'game.rules')";
/// let chunk = vm.load_text(source, b"=demo", None)?;
/// let results = vm.call(chunk, &[])?;
/// assert_eq!(results[..2], [Value::Boolean(true), Value::Boolean(false)]);
/// assert_eq!(
///     vm.heap().error_text(&Error::Value(results[2])),
///     b"module 'game.rules' is private to crate 'game'"
/// );
/// # Ok(())
/// # }
/// ```
pub trait Resolver: fmt::Debug {
    /// Returns the module that `name`, the name `require` got up to its first zero byte, means to
    /// the code of the crate `from`, or to code outside every crate for `None`.
    ///
    /// # Errors
    ///
    /// Returns why the name means no module to that code.
    fn resolve(&self, from: Option<Owner>, name: &[u8]) -> Result<CrateModule<'_>, Unresolved>;
}

/// A module of a script crate, as a [`Resolver`] finds it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CrateModule<'a> {
    /// The crate, which the module's functions belong to. With `name`, it tells the module from
    /// every other, so two versions of one crate are two owners.
    pub owner: Owner,
    /// The crate's own name, whatever name the code that asked uses for it.
    pub package: &'a str,
    /// The module's name inside the crate, such as `rules`, or an empty one for the root module.
    pub name: &'a str,
    /// The module's source: Lunite source text, or a precompiled chunk, which loads only in a state
    /// whose host granted them.
    pub source: &'a [u8],
}

impl CrateModule<'_> {
    /// Returns the module's whole name, which starts with its crate's own: `game.rules`, or `game`
    /// for the root module.
    fn whole_name(&self) -> String {
        if self.name.is_empty() {
            self.package.into()
        } else {
            format!("{}.{}", self.package, self.name)
        }
    }
}

/// Why a name means no module of a script crate to the code that asked for it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Unresolved {
    /// The name's first part names no crate that the code can see. `require` goes on to the modules
    /// of `package` for code outside every crate, in a state with `package`, and else raises
    /// `module 'name' not found`.
    NoCrate {
        /// A likely fix, for the host to show below the message.
        hint: Option<String>,
    },
    /// The crate that the name's first part names has no such module, so `require` raises
    /// `module 'name' not found`.
    NoModule {
        /// A likely fix, for the host to show below the message.
        hint: Option<String>,
    },
    /// The code may not have the module, such as another crate's private one, so `require` raises
    /// `message`.
    Refused {
        /// The message, such as `module 'json.lexer' is private to crate 'json'`.
        message: String,
    },
}

/// The resolver of a state: the value of the userdata in the registry.
#[derive(Debug)]
struct Crates(Rc<dyn Resolver>);

/// Makes `require` in `vm` find the modules of script crates through `resolver`, after the
/// modules the host adds with [`add_module`](crate::add_module) and
/// [`add_source_module`](crate::add_source_module), and before those of `package`.
///
/// Each module runs the first time some code requires it, and `require` returns what it gave to
/// every code that can have it, from a cache that no script reaches: `package.loaded` holds none
/// of them. A module gets its whole name, with its crate's own name first, and `:crate:` as `...`,
/// and its chunk has that name, so a message shows `json.stream:3:`. It is read as a host's
/// source module is, past a byte order mark and a first line that starts with `#`, at most the
/// state's source length, with a work unit for each byte, and a syntax error in it raises
/// `error loading module 'json.stream' from crate 'json':`, a line feed, a tab, and the message.
///
/// The code of a crate finds the host's modules and what the resolver gives it, and nothing else:
/// not the modules of `package`, and not the libraries that `package.loaded` holds.
///
/// A state keeps one resolver. A second one takes the first one's place, but the functions already
/// loaded keep the [`Owner`]s, and the cache the modules, that the first one gave.
///
/// # Errors
///
/// Returns [`Error::OutOfMemory`] when the system refuses an allocation, and
/// [`Error::MemoryLimit`] when one would take the heap past its memory limit.
pub fn set_resolver(vm: &mut Vm, resolver: Rc<dyn Resolver>) -> Result<(), Error> {
    vm.registry().and_then(|registry| {
        let heap = vm.heap_mut();
        let crates = heap.create_userdata(Rc::new(Crates(resolver)), 0);
        put(heap, registry, RESOLVER, crates)
    })
}

/// Finds the module that `name` means to the code of the crate `from`, or to code outside every
/// crate for `None`: pushes it when it has loaded, and else compiles it. Returns why the name means
/// none instead, which is [`Unresolved::NoCrate`] without a hint in a state without a resolver.
///
/// The resolver reads the whole name, so each of its bytes counts a work unit first, and copies it
/// into its messages, so the name needs room for the copies, which are text: each byte that isn't
/// valid UTF-8 takes three (ADR-0109).
pub(crate) fn find_crate(
    call: &mut NativeCall<'_>,
    from: Option<Owner>,
    name: Handle,
) -> Result<Result<Found, Unresolved>, Error> {
    let crates = call.registry().and_then(|registry| {
        let held = get(call.heap(), registry, RESOLVER)?;
        let crates = userdata_at::<Crates>(call.heap(), held);
        call.heap().release(held).map(|()| crates)
    })?;
    let Some(crates) = crates else {
        return Ok(Err(Unresolved::NoCrate { hint: None }));
    };
    let len = text(call.heap(), name).len();
    spend_bytes(call, name).and_then(|()| room_for_copies(call.heap(), len.saturating_mul(3)))?;
    match crates.0.resolve(from, text(call.heap(), name)) {
        Ok(module) => find_module(call, &module).map(Ok),
        Err(unresolved) => Ok(Err(unresolved)),
    }
}

/// Pushes `module` from the registry's `_CRATE_MODULES`, or compiles it when it isn't there.
fn find_module(call: &mut NativeCall<'_>, module: &CrateModule<'_>) -> Result<Found, Error> {
    let cache = call
        .registry()
        .and_then(|registry| subtable(call.heap(), registry, CRATE_MODULES))?;
    let key = format!("{}:{}", module.owner.0, module.name);
    let found = call.heap().create_string(key.as_bytes()).and_then(|key| {
        let found = find_in(call, cache, key, module);
        call.heap().release(key).and(found)
    });
    call.heap().release(cache).and(found)
}

/// Pushes what the table `cache` holds for `key`, the key of `module`, or compiles the module when
/// it holds nothing.
fn find_in(
    call: &mut NativeCall<'_>,
    cache: Value,
    key: Value,
    module: &CrateModule<'_>,
) -> Result<Found, Error> {
    let entry =
        table_handle(cache).map_or(Ok(Value::Nil), |table| call.heap().table_get(table, key));
    if !matches!(entry, Ok(Value::Nil)) {
        return entry.and_then(|entry| call.push(entry).map(|()| Found::Loaded));
    }
    let name = module.whole_name();
    let loading = Loading {
        name: name.as_str().into(),
        from: &["crate '".into(), module.package.into(), "'".into()],
        data: CRATE_DATA,
        source: module.source,
        owner: Some(module.owner),
    };
    call.heap()
        .create_string(name.as_bytes())
        .and_then(|given| {
            let ready = compiled(call, cache, key, given, &loading);
            call.heap().release(given).and(ready).map(Found::Source)
        })
}
