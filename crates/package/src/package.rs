//! What a script crate exposes: its [`Package`], with each [`Module`] it holds and each
//! [`Dependency`] on another script crate. They are a module of their own because a script crate's
//! generated file writes them as one `static`, so every constructor here is `const` and every field
//! borrows for `'static`.

use std::fmt;

use crate::names::{self, NameError};

/// The Lunite modules of one script crate, with the script crates it depends on.
///
/// A script crate is a Rust crate that also holds Lunite modules (ADR-0081: Lunite packages are
/// Rust crates, managed by Cargo). Its Rust library exposes one `Package`, as a `static` named
/// `PACKAGE`, in a file that `lunite sync` will write from M14.6 on, so that Cargo compiles the
/// modules into every program that depends on the crate.
///
/// ```
/// use lunite_package::{Dependency, Module, Package};
///
/// mod json {
///     // In a program, this is a crate of its own.
///     use lunite_package::{Module, Package};
///
///     pub static PACKAGE: Package = Package::new(
///         "json",
///         "1.4.0",
///         &[Module::exported("", b"return { null = [] }")],
///         &[],
///     );
/// }
///
/// static PACKAGE: Package = Package::new(
///     "game",
///     env!("CARGO_PKG_VERSION"),
///     &[
///         // A generated file names each module's file: include_bytes!("init.lit").
///         Module::exported("", b"return require('game.rules')"),
///         Module::private("rules", b"return { players = 2 }"),
///     ],
///     &[Dependency::new("json", &json::PACKAGE)],
/// );
///
/// assert_eq!(PACKAGE.modules()[1].source(), b"return { players = 2 }");
/// let json = &PACKAGE.dependencies()[0];
/// assert_eq!((json.name(), json.package().version()), ("json", "1.4.0"));
/// assert_eq!(PACKAGE.check_names(), Ok(()));
/// ```
pub struct Package {
    name: &'static str,
    version: &'static str,
    modules: &'static [Module],
    dependencies: &'static [Dependency],
}

impl Package {
    /// Makes the package of the crate whose library is named `name`, at `version`, which a crate
    /// gives as `env!("CARGO_PKG_VERSION")`. `lunite sync` will write `modules` and `dependencies`
    /// sorted by name.
    ///
    /// It checks nothing, so that a `static` can call it: [`Package::check_names`] checks the
    /// names.
    #[must_use]
    pub const fn new(
        name: &'static str,
        version: &'static str,
        modules: &'static [Module],
        dependencies: &'static [Dependency],
    ) -> Self {
        Self {
            name,
            version,
            modules,
            dependencies,
        }
    }

    /// The crate's own name in `require`, which is its Rust library's name.
    #[must_use]
    pub const fn name(&self) -> &'static str {
        self.name
    }

    /// The crate's version, as its `Cargo.toml` gives it.
    #[must_use]
    pub const fn version(&self) -> &'static str {
        self.version
    }

    /// The crate's modules, in the order [`Package::new`] got them.
    #[must_use]
    pub const fn modules(&self) -> &'static [Module] {
        self.modules
    }

    /// The script crates this one depends on, in the order [`Package::new`] got them.
    #[must_use]
    pub const fn dependencies(&self) -> &'static [Dependency] {
        self.dependencies
    }

    /// Checks that neither the crate nor a dependency of it has the name of a standard library,
    /// such as `string`, because `require("string")` returns the library. A dependency's own
    /// package isn't checked, only the name this crate gives it.
    ///
    /// # Errors
    ///
    /// Returns [`NameError::ReservedCrate`] when the crate has such a name, and otherwise
    /// [`NameError::ReservedDependency`] for the first dependency that has one.
    pub fn check_names(&self) -> Result<(), NameError> {
        names::check_crate(self.name)?;
        self.dependencies
            .iter()
            .try_for_each(|dependency| names::check_dependency(self.name, dependency.name))
    }
}

impl fmt::Debug for Package {
    /// Writes the crate's name and version, its modules, and its dependencies, without the
    /// modules' bytes or the dependencies' own modules.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Package")
            .field("name", &self.name)
            .field("version", &self.version)
            .field("modules", &self.modules)
            .field("dependencies", &self.dependencies)
            .finish()
    }
}

/// One Lunite module of a [`Package`]: its name inside the crate, its source, and whether other
/// crates can require it.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Module {
    name: &'static str,
    source: &'static [u8],
    exported: bool,
}

impl Module {
    /// Makes a module that other crates can require: the root module, or one that `exports` in the
    /// crate's `Cargo.toml` lists. `name` is the module's name inside its crate, as
    /// [`module_name`](crate::module_name) gives it, so `ai.planner` for the module that scripts
    /// call `game.ai.planner`, and an empty string for the root module.
    #[must_use]
    pub const fn exported(name: &'static str, source: &'static [u8]) -> Self {
        Self {
            name,
            source,
            exported: true,
        }
    }

    /// Makes a module that only its own crate can require, named as [`Module::exported`] describes.
    #[must_use]
    pub const fn private(name: &'static str, source: &'static [u8]) -> Self {
        Self {
            name,
            source,
            exported: false,
        }
    }

    /// The module's name inside its crate, which is empty for the root module.
    #[must_use]
    pub const fn name(&self) -> &'static str {
        self.name
    }

    /// The bytes of the module's file.
    #[must_use]
    pub const fn source(&self) -> &'static [u8] {
        self.source
    }

    /// Whether other crates can require the module.
    #[must_use]
    pub const fn is_exported(&self) -> bool {
        self.exported
    }
}

impl fmt::Debug for Module {
    /// Writes the module's name, whether it is exported, and the length of its source, which can be
    /// megabytes long, in place of its bytes.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Module")
            .field("name", &self.name)
            .field("exported", &self.exported)
            .field("len", &self.source.len())
            .finish()
    }
}

/// A script crate that another one depends on, under the name the dependent gives it.
pub struct Dependency {
    name: &'static str,
    package: &'static Package,
}

impl Dependency {
    /// Makes a dependency on `package` that the crate's scripts call `name`: the name its Rust code
    /// uses, which is the dependency's key in `Cargo.toml` when the key renames a package, and the
    /// package's library name otherwise.
    #[must_use]
    pub const fn new(name: &'static str, package: &'static Package) -> Self {
        Self { name, package }
    }

    /// The name the dependent crate uses, which can differ from [`Package::name`].
    #[must_use]
    pub const fn name(&self) -> &'static str {
        self.name
    }

    /// The package of the crate depended on.
    #[must_use]
    pub const fn package(&self) -> &'static Package {
        self.package
    }
}

impl fmt::Debug for Dependency {
    /// Writes the dependency's name and its package's name and version. It stops there because two
    /// crates can share a dependency, so writing each package whole could take time exponential in
    /// the depth of the graph.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Dependency")
            .field("name", &self.name)
            .field(
                "package",
                &format_args!("{} {}", self.package.name, self.package.version),
            )
            .finish()
    }
}
