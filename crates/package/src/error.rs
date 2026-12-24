//! The errors of the module graph: [`GraphError`], which building one returns, and
//! [`RequireError`], which looking up a name in one returns.

use std::error;
use std::fmt;

use crate::names::{NameError, can_name_crate, is_module_name};

/// Why script crates make no graph.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum GraphError {
    /// A crate or a dependency has a name no crate can have.
    Name(NameError),
    /// A crate's name isn't a Lua name: an ASCII letter or `_`, then letters, digits, or `_`.
    InvalidCrateName {
        /// The crate's name.
        name: String,
    },
    /// The name a crate gives a dependency isn't a Lua name.
    InvalidDependencyName {
        /// The dependency's name.
        name: String,
        /// The name of the crate that depends on it.
        dependent: String,
    },
    /// A module's name breaks the rules that [`module_name`](crate::module_name) describes.
    InvalidModuleName {
        /// The module's name inside its crate.
        name: String,
        /// The crate's name.
        package: String,
    },
    /// A module's name is longer than [`Limits::name_len`](crate::Limits::name_len).
    ModuleNameTooLong {
        /// The crate's name.
        package: String,
        /// The name's length, in bytes.
        len: usize,
        /// The limit.
        limit: usize,
    },
    /// A crate holds two modules of one name, as `src/a.lit` and `src/a/init.lit` both make `a`.
    DuplicateModule {
        /// The module's name inside its crate, which is empty for the root module.
        name: String,
        /// The crate's name.
        package: String,
    },
    /// A crate uses one name for two crates: for two dependencies, or for a dependency and itself.
    DuplicateNamespace {
        /// The name.
        name: String,
        /// The name of the crate that uses it twice.
        package: String,
    },
    /// Two of the packages given to the graph have one name, so code outside every crate couldn't
    /// tell them apart. Two versions of a crate can both be dependencies.
    DuplicatePackage {
        /// The name.
        name: String,
    },
    /// The graph holds more script crates than [`Limits::packages`](crate::Limits::packages).
    TooManyPackages {
        /// The limit.
        limit: usize,
    },
    /// A crate holds more modules than [`Limits::modules`](crate::Limits::modules).
    TooManyModules {
        /// The crate's name.
        package: String,
        /// The number of modules it holds.
        count: usize,
        /// The limit.
        limit: usize,
    },
}

impl GraphError {
    /// How to fix a name that a crate or a dependency can't have, as [`NameError::hint`] gives it,
    /// or `None` for an error whose message says it all.
    #[must_use]
    pub fn hint(&self) -> Option<&'static str> {
        match self {
            Self::Name(error) => Some(error.hint()),
            Self::InvalidCrateName { .. }
            | Self::InvalidDependencyName { .. }
            | Self::InvalidModuleName { .. }
            | Self::ModuleNameTooLong { .. }
            | Self::DuplicateModule { .. }
            | Self::DuplicateNamespace { .. }
            | Self::DuplicatePackage { .. }
            | Self::TooManyPackages { .. }
            | Self::TooManyModules { .. } => None,
        }
    }

    /// Returns the number of the `M` code under which the tools report the error, as
    /// [`ManifestError::code`](crate::ManifestError::code) describes. The errors that only a host
    /// or a [`Package`](crate::Package) written by hand can cause share the code of the closest one
    /// that a tool reports.
    pub(crate) fn code(&self) -> u16 {
        match self {
            Self::Name(NameError::ReservedCrate { .. } | NameError::HostCrate { .. }) => 9,
            Self::Name(NameError::ReservedDependency { .. } | NameError::HostDependency { .. }) => {
                10
            }
            Self::InvalidCrateName { .. } => 11,
            Self::InvalidDependencyName { .. } => 12,
            Self::DuplicateNamespace { .. } => 13,
            Self::DuplicatePackage { .. } => 14,
            Self::DuplicateModule { .. } => 15,
            Self::ModuleNameTooLong { .. } | Self::InvalidModuleName { .. } => 16,
            Self::TooManyModules { .. } => 17,
            Self::TooManyPackages { .. } => 18,
        }
    }
}

impl From<NameError> for GraphError {
    fn from(error: NameError) -> Self {
        Self::Name(error)
    }
}

impl fmt::Display for GraphError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Name(error) => error.fmt(f),
            Self::InvalidCrateName { name } => {
                write!(f, "the crate name `{name}` isn't a Lua name")
            }
            Self::InvalidDependencyName { name, dependent } => write!(
                f,
                "the dependency name `{name}` of the crate `{dependent}` isn't a Lua name"
            ),
            Self::InvalidModuleName { name, package } => write!(
                f,
                "the module name `{name}` of the crate `{package}` isn't made of Lua names \
                 joined by dots"
            ),
            Self::ModuleNameTooLong {
                package,
                len,
                limit,
            } => write!(
                f,
                "a module name of the crate `{package}` is {len} bytes, more than the limit of \
                 {limit}"
            ),
            Self::DuplicateModule { name, package } if name.is_empty() => {
                write!(f, "the crate `{package}` holds two root modules")
            }
            Self::DuplicateModule { name, package } => {
                write!(f, "the crate `{package}` holds two modules named `{name}`")
            }
            Self::DuplicateNamespace { name, package } => write!(
                f,
                "the crate `{package}` uses the name `{name}` for two crates"
            ),
            Self::DuplicatePackage { name } => {
                write!(
                    f,
                    "two different crates given to the graph are named `{name}`"
                )
            }
            Self::TooManyPackages { limit } => {
                write!(
                    f,
                    "the graph holds more than the limit of {limit} script crates"
                )
            }
            Self::TooManyModules {
                package,
                count,
                limit,
            } => write!(
                f,
                "the crate `{package}` holds {count} modules, more than the limit of {limit}"
            ),
        }
    }
}

// `Display` writes the whole of a `NameError`, so `source` doesn't give it again.
impl error::Error for GraphError {}

/// Why a name given to `require` names no module that the code calling it can load.
///
/// Its `Display` is the message a script sees, and [`RequireError::hint`] a likely fix (ADR-0029:
/// runtime errors with a hint). Each `name` is the whole name `require` got.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum RequireError {
    /// The name's first part names no crate that the calling code can see.
    UnknownCrate {
        /// The name.
        name: String,
        /// The name of the crate that holds the calling code, or `None` for code outside every
        /// crate.
        from: Option<String>,
    },
    /// The name's first part names no crate that the calling code, a script under a crate's
    /// `tests/` or `examples/` folder, can see.
    UnknownDevCrate {
        /// The name.
        name: String,
        /// The name of the crate whose folder holds the script.
        from: String,
    },
    /// The crate has no such module.
    UnknownModule {
        /// The name.
        name: String,
        /// The crate's own name, which can differ from the name's first part.
        package: String,
    },
    /// The module is private, and the calling code is outside its crate.
    Private {
        /// The name.
        name: String,
        /// The crate's own name, which can differ from the name's first part.
        package: String,
    },
}

impl RequireError {
    /// A likely fix, for the host to show below the message: which `Cargo.toml` would need to list
    /// the crate, or that the crate has no such module. A private module gives `None`, since the
    /// message says it all, and so does a name that no crate or module can have, such as
    /// `my-module`.
    #[must_use]
    pub fn hint(&self) -> Option<String> {
        match self {
            Self::UnknownCrate { name, from } => {
                let (namespace, _) = split(name);
                can_name_crate(namespace).then(|| match from {
                    Some(from) => format!(
                        "add the script crate `{namespace}` to `[dependencies]` in the \
                         `Cargo.toml` of `{from}`"
                    ),
                    None => format!(
                        "add the script crate `{namespace}` to the host's `Cargo.toml` and to its \
                         module graph"
                    ),
                })
            }
            Self::UnknownDevCrate { name, from } => {
                let (namespace, _) = split(name);
                can_name_crate(namespace).then(|| {
                    format!(
                        "add the script crate `{namespace}` to `[dev-dependencies]` in the \
                         `Cargo.toml` of `{from}`"
                    )
                })
            }
            Self::UnknownModule { name, package } => match split(name) {
                (_, None) => Some(format!(
                    "the crate `{package}` has no root module, `src/init.lit`"
                )),
                (_, Some(module)) => is_module_name(name)
                    .then(|| format!("the crate `{package}` has no module `{module}`")),
            },
            Self::Private { .. } => None,
        }
    }
}

impl fmt::Display for RequireError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnknownCrate { name, .. }
            | Self::UnknownDevCrate { name, .. }
            | Self::UnknownModule { name, .. } => {
                write!(f, "module '{name}' not found")
            }
            Self::Private { name, package } => {
                write!(f, "module '{name}' is private to crate '{package}'")
            }
        }
    }
}

impl error::Error for RequireError {}

/// Splits a name given to `require` into its first part, the namespace, and the module's name
/// inside that crate, or `None` for the root module. `json.` names no root module: its second part
/// is empty, and no module has that name.
pub(crate) fn split(name: &str) -> (&str, Option<&str>) {
    name.split_once('.')
        .map_or((name, None), |(namespace, module)| {
            (namespace, Some(module))
        })
}
