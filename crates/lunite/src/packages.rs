//! The script crates of a state: [`Lua::add_packages`], which installs a module graph,
//! [`Lua::add_packages_for_tests`], which installs one for the tests of a crate, and the resolver
//! with which `require` follows it. They are a module of their own because they are the one place
//! that joins the module graph of `lunite-package` to the standard library's `require`, which knows
//! no script crate.

use std::rc::Rc;

use lunite_package::{GraphError, ModuleGraph, PackageId, RequireError};
use lunite_stdlib::{CrateModule, Resolver, Unresolved, host_modules, set_resolver};
use lunite_vm::Owner;

use crate::error::Fault;
use crate::{Error, Lua};

/// The module graph that a state's `require` follows. The number of a crate in it is the owner of
/// the crate's functions.
#[derive(Debug)]
pub(crate) struct Packages {
    graph: ModuleGraph,
    /// The crate whose tests the code outside every crate is, or `None` for a host's code.
    tests_of: Option<PackageId>,
}

impl Packages {
    /// Returns the owner of the functions of the crate `package`, or the error of a graph without
    /// it.
    pub(crate) fn owner(&self, package: PackageId) -> Result<Owner, Error> {
        self.graph
            .package_name(package)
            .map(|_| Owner(package.into()))
            .ok_or(Error::UnknownPackage)
    }

    /// Checks that the host's module `name` hides no crate of the graph.
    pub(crate) fn check_host_module(&self, name: &[u8]) -> Result<(), Error> {
        self.graph
            .check_host_module(&String::from_utf8_lossy(name))
            .map_err(|error| GraphError::from(error).into())
    }
}

impl Resolver for Packages {
    fn resolve(&self, from: Option<Owner>, name: &[u8]) -> Result<CrateModule<'_>, Unresolved> {
        // A name that isn't UTF-8 names no module, and neither does one with the U+FFFD that takes
        // the place of its other bytes.
        let name = String::from_utf8_lossy(name);
        match (from, self.tests_of) {
            (Some(from), _) => self.graph.resolve(from.0.into(), &name),
            (None, Some(of)) => self.graph.resolve_in_tests(of, &name),
            (None, None) => self.graph.resolve_outside(&name),
        }
        .map(|module| CrateModule {
            owner: Owner(module.package().into()),
            package: self
                .graph
                .package_name(module.package())
                .unwrap_or_default(),
            name: module.name(),
            source: module.source(),
        })
        .map_err(|error| match error {
            RequireError::UnknownCrate { .. } | RequireError::UnknownDevCrate { .. } => {
                Unresolved::NoCrate { hint: error.hint() }
            }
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
    /// Every crate shares the state's table of globals, so a crate can still change a global that
    /// the host or another crate set, for all of them, but nothing of the standard library, such as
    /// `string.upper` or `require` itself (ADR-0098: a read-only standard library).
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
        self.install_packages(Packages {
            graph,
            tests_of: None,
        })
    }

    /// Installs the script crates of `graph` for a state that runs the tests of `package`, one of
    /// them: each script in the crate's `tests/` folder runs in a state like this one, as code
    /// outside every crate. It does what [`Lua::add_packages`] does, except that the code outside
    /// every crate sees the crates as [`ModuleGraph::resolve_in_tests`] says:
    ///
    /// - It finds the root module and the exported ones of `package`, and of each crate that
    ///   `package` depends on or dev-depends on, under the names `package` gives them. The private
    ///   modules of `package` are refused, so a test checks what another crate would see.
    /// - In a state with `package`, the library, it finds that library's modules after them, such
    ///   as the helpers that tests share, and those see the crates the same way.
    ///
    /// Only a graph that [`ModuleGraph::from_metadata`] makes knows the dev-dependencies.
    ///
    /// # Errors
    ///
    /// Returns [`Error::UnknownPackage`] when `graph` has no crate with the ID `package`, and the
    /// errors of [`Lua::add_packages`]. The state has no script crates after an error, or the ones
    /// it had.
    ///
    /// ```
    /// use lunite::{Error, Lua, ModuleGraph, Options};
    /// use lunite_package::{Module, Package};
    ///
    /// static PACKAGE: Package = Package::new(
    ///     "game",
    ///     "0.3.1",
    ///     &[
    ///         Module::exported("", b"return {title = 'Tiles'}"),
    ///         Module::private("names", b"return {}"),
    ///     ],
    ///     &[],
    /// );
    ///
    /// # fn main() -> Result<(), Error> {
    /// let graph = ModuleGraph::of(&[&PACKAGE])?;
    /// let game = graph.package("game").ok_or(Error::UnknownPackage)?;
    /// let mut lua = Lua::new(Options::default())?;
    /// lua.add_packages_for_tests(graph, game)?;
    /// lua.load("assert(require('game').title == 'Tiles')").exec()?;
    ///
    /// let refused = lua.load("require('game.names')").name("=test").exec();
    /// assert_eq!(
    ///     refused.unwrap_err().to_string(),
    ///     "test:1: module 'game.names' is private to crate 'game'"
    /// );
    /// # Ok(())
    /// # }
    /// ```
    pub fn add_packages_for_tests(
        &mut self,
        graph: ModuleGraph,
        package: PackageId,
    ) -> Result<(), Error> {
        let packages = Packages {
            graph,
            tests_of: Some(package),
        };
        packages.owner(package)?;
        self.install_packages(packages)
    }

    /// Makes `require` in this state follow `packages`, unless the state has a graph already.
    fn install_packages(&mut self, packages: Packages) -> Result<(), Error> {
        if self.packages.is_some() {
            return Err(Error::PackagesInstalled);
        }
        let packages = Rc::new(packages);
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
