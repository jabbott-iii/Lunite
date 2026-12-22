//! The script crates of a state: [`Lua::add_packages`], which installs a module graph, and the
//! resolver with which `require` follows it. They are a module of their own because they are the
//! one place that joins the module graph of `lunite-package` to the standard library's `require`,
//! which knows no script crate.

use std::rc::Rc;

use lunite_package::{GraphError, ModuleGraph, PackageId, RequireError};
use lunite_stdlib::{CrateModule, Resolver, Unresolved, host_modules, set_resolver};
use lunite_vm::Owner;

use crate::error::Fault;
use crate::{Error, Lua};

/// The module graph that a state's `require` follows. The number of a crate in it is the owner of
/// the crate's functions.
#[derive(Debug)]
pub(crate) struct Packages(ModuleGraph);

impl Packages {
    /// Returns the owner of the functions of the crate `package`, or the error of a graph without
    /// it.
    pub(crate) fn owner(&self, package: PackageId) -> Result<Owner, Error> {
        self.0
            .package_name(package)
            .map(|_| Owner(package.into()))
            .ok_or(Error::UnknownPackage)
    }

    /// Checks that the host's module `name` hides no crate of the graph.
    pub(crate) fn check_host_module(&self, name: &[u8]) -> Result<(), Error> {
        self.0
            .check_host_module(&String::from_utf8_lossy(name))
            .map_err(|error| GraphError::from(error).into())
    }
}

impl Resolver for Packages {
    fn resolve(&self, from: Option<Owner>, name: &[u8]) -> Result<CrateModule<'_>, Unresolved> {
        // A name that isn't UTF-8 names no module, and neither does one with the U+FFFD that takes
        // the place of its other bytes.
        let name = String::from_utf8_lossy(name);
        from.map_or_else(
            || self.0.resolve_outside(&name),
            |from| self.0.resolve(from.0.into(), &name),
        )
        .map(|module| CrateModule {
            owner: Owner(module.package().into()),
            package: self.0.package_name(module.package()).unwrap_or_default(),
            name: module.name(),
            source: module.source(),
        })
        .map_err(|error| match error {
            RequireError::UnknownCrate { .. } => Unresolved::NoCrate { hint: error.hint() },
            RequireError::UnknownModule { .. } => Unresolved::NoModule { hint: error.hint() },
            other => Unresolved::Refused {
                message: other.to_string(),
            },
        })
    }
}

impl Lua {
    /// Installs the script crates of `graph`, so that `require` finds their modules in this state
    /// (ADR-0081: packages are Rust crates that hold Lunite modules). A state takes one graph,
    /// which holds every script crate its host uses, and all they depend on.
    ///
    /// `require` looks for the host's modules first, those of [`Lua::add_module`] and
    /// [`Lua::add_source_module`], and then follows the graph:
    ///
    /// - Code in a crate finds the modules of its own crate, private ones included, and the root
    ///   module and the exported ones of each crate it depends on, under the names it gives them.
    ///   It finds none of `package`'s modules, nor a library that `package.loaded` holds.
    /// - Any other code, such as a chunk the host loads, finds the root module and the exported
    ///   ones of the crates given to the graph, not of those they depend on. In a state with
    ///   `package`, it finds `package`'s modules after them, under a name whose first part names no
    ///   such crate.
    ///
    /// A function belongs to the crate whose module's source it is in, wherever it is called from,
    /// and so does code that the function gives `load`. [`Chunk::package`](crate::Chunk::package)
    /// makes a chunk of the host's belong to a crate.
    ///
    /// Each module runs once per state for each version of its crate, the first time some code
    /// requires it. It gets its whole name, with its crate's own name first, and `:crate:` as
    /// `...`, and `require` returns its first result, or `true` when it gives `nil`, and `:crate:`
    /// the first time. A cache that no script reaches keeps the module, so no script can replace
    /// it, even through `package.loaded`. A module's chunk has its whole name, so its errors show
    /// `json.stream:3:`, and its source is read as [`Lua::add_source_module`] describes. A private
    /// module raises `module 'json.lexer' is private to crate 'json'`, and a name that means no
    /// module raises `module 'name' not found`, whose [`RuntimeError`](crate::RuntimeError) has the
    /// hint of the host's closest module, or else one that says what to add to which `Cargo.toml`.
    ///
    /// Every crate shares the state's table of globals, so a crate can still replace a global
    /// function, such as `require` itself, for all of them.
    ///
    /// # Errors
    ///
    /// Returns [`Error::Packages`] when a crate, or a name that a crate gives a dependency, is the
    /// first part of the name of a module the host added, which would hide it;
    /// [`Error::PackagesInstalled`] when the state has a graph already; [`Error::Memory`] when the
    /// system refuses an allocation; and [`Error::Limit`] when one would pass the memory limit. The
    /// state has no script crates after an error, or the ones it had.
    ///
    /// ```
    /// use lunite::{Error, Lua, ModuleGraph, Options};
    ///
    /// /// The script crate `game`, as its generated file defines it.
    /// mod game {
    ///     use lunite_package::{Module, Package};
    ///
    ///     pub static PACKAGE: Package = Package::new(
    ///         "game",
    ///         "0.3.1",
    ///         &[
    ///             Module::exported("", b"return {title = require('game.names').title}"),
    ///             Module::private("names", b"return {title = 'Tiles'}"),
    ///         ],
    ///         &[],
    ///     );
    /// }
    ///
    /// # fn main() -> Result<(), Error> {
    /// let mut lua = Lua::new(Options::default())?;
    /// lua.add_packages(ModuleGraph::of(&[&game::PACKAGE])?)?;
    /// let title: String = lua.load("return require('game').title").eval()?;
    /// assert_eq!(title, "Tiles");
    ///
    /// let refused = lua.load("require('game.names')").name("=main").exec();
    /// assert_eq!(
    ///     refused.unwrap_err().to_string(),
    ///     "main:1: module 'game.names' is private to crate 'game'"
    /// );
    /// # Ok(())
    /// # }
    /// ```
    pub fn add_packages(&mut self, graph: ModuleGraph) -> Result<(), Error> {
        if self.packages.is_some() {
            return Err(Error::PackagesInstalled);
        }
        let packages = Rc::new(Packages(graph));
        self.enter(|_, vm| {
            host_modules(vm)
                .map_err(Fault::Vm)
                .and_then(|names| {
                    names
                        .iter()
                        .try_for_each(|name| packages.check_host_module(name))
                        .map_err(Fault::Api)
                })
                .and_then(|()| set_resolver(vm, Rc::clone(&packages) as _).map_err(Fault::Vm))
        })?;
        self.packages = Some(packages);
        Ok(())
    }
}
