//! The names of crates and modules: which files of a crate are modules and under what name, and
//! which names no crate can have. They are a module of their own because a host's crates and the
//! ones `lunite` finds with Cargo follow the same rules, so that each name in `require` means the
//! same in both.

use std::error;
use std::fmt;

/// The names under which `require` returns a standard library, sorted: what `package.loaded` holds
/// in a state with every library. `_G` is the base library's.
const RESERVED: [&str; 13] = [
    "_G",
    "coroutine",
    "debug",
    "io",
    "list",
    "math",
    "os",
    "package",
    "set",
    "string",
    "table",
    "tuple",
    "utf8",
];

/// Returns the name of the module that the file at `path` holds, or `None` when the file isn't a
/// module. `path` is relative to the crate's `src/` folder, with `/` between its parts on every
/// platform.
///
/// The name is the module's own inside its crate, so scripts call the module `ai.planner` of the
/// crate `game` `game.ai.planner`:
///
/// - Each folder and the file, without its `.lua`, give one part of the name, joined by dots.
/// - A file named `init.lua` holds the module of its folder, so `init.lua` itself is the root
///   module, whose name is empty. `a.lua` and `a/init.lua` both give `a`, and a crate can't hold
///   both.
/// - Each part must be a letter or `_`, then letters, digits, or `_`, all ASCII. A file with any
///   other part in its path, such as `my-module.lua` or `../a.lua`, isn't a module. A reserved word
///   such as `end` is a part like any other, because `require` takes the name in a string.
/// - `main.lua` is the crate's program, never a module. In a folder, the name means nothing
///   special.
///
/// ```
/// use lunite_package::module_name;
///
/// assert_eq!(module_name("ai/planner.lua").as_deref(), Some("ai.planner"));
/// assert_eq!(module_name("ai/init.lua").as_deref(), Some("ai"));
/// assert_eq!(module_name("init.lua").as_deref(), Some(""));
/// assert_eq!(module_name("my-module.lua"), None);
/// assert_eq!(module_name("main.lua"), None);
/// ```
#[must_use]
pub fn module_name(path: &str) -> Option<String> {
    if path == "main.lua" {
        return None;
    }
    let mut parts: Vec<&str> = path.strip_suffix(".lua")?.split('/').collect();
    if parts.last() == Some(&"init") {
        parts.pop();
    }
    parts
        .iter()
        .all(|part| is_lua_name(part))
        .then(|| parts.join("."))
}

/// Returns whether a module can have the name `name` inside its crate: the root module's empty
/// name, or Lua names joined by dots.
pub(crate) fn is_module_name(name: &str) -> bool {
    name.is_empty() || name.split('.').all(is_lua_name)
}

/// Returns whether `part` is a Lua name, reserved words included: an ASCII letter or `_`, then
/// ASCII letters, digits, or `_`.
pub(crate) fn is_lua_name(part: &str) -> bool {
    part.starts_with(|first: char| first.is_ascii_alphabetic() || first == '_')
        && part
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
}

/// Returns whether a crate can have the name `name`: a Lua name that no standard library has.
pub(crate) fn can_name_crate(name: &str) -> bool {
    is_lua_name(name) && !RESERVED.contains(&name)
}

/// Checks the name of a crate's library, which is its own name in `require`.
pub(crate) fn check_crate(name: &str) -> Result<(), NameError> {
    if RESERVED.contains(&name) {
        return Err(NameError::ReservedCrate { name: name.into() });
    }
    Ok(())
}

/// Checks the name that the crate `dependent` gives a script crate it depends on.
pub(crate) fn check_dependency(dependent: &str, name: &str) -> Result<(), NameError> {
    if RESERVED.contains(&name) {
        return Err(NameError::ReservedDependency {
            name: name.into(),
            dependent: dependent.into(),
        });
    }
    Ok(())
}

/// Why a name that a script crate uses was refused, with a [`NameError::hint`] that says how to
/// change it.
///
/// ```
/// use lunite_package::{NameError, Package};
///
/// static PACKAGE: Package = Package::new("string", "0.1.0", &[], &[]);
///
/// let error = PACKAGE.check_names().unwrap_err();
/// assert_eq!(error, NameError::ReservedCrate { name: "string".into() });
/// assert_eq!(
///     error.to_string(),
///     "the crate `string` has the name of a standard library"
/// );
/// assert_eq!(
///     error.hint(),
///     "rename the crate's library, with `name` under `[lib]` in its `Cargo.toml`"
/// );
/// ```
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum NameError {
    /// A crate has the name of a standard library, so `require` would return the library in place
    /// of the crate's root module.
    ReservedCrate {
        /// The crate's name.
        name: String,
    },
    /// A crate gives a script crate it depends on the name of a standard library.
    ReservedDependency {
        /// The dependency's name.
        name: String,
        /// The name of the crate that depends on it.
        dependent: String,
    },
    /// A crate has the first name of a module that the host added, which `require` finds before any
    /// of the crate's modules.
    HostCrate {
        /// The crate's name.
        name: String,
        /// The whole name of the host's module.
        module: String,
    },
    /// A crate gives a script crate it depends on the first name of a module that the host added.
    HostDependency {
        /// The dependency's name.
        name: String,
        /// The name of the crate that depends on it.
        dependent: String,
        /// The whole name of the host's module.
        module: String,
    },
}

impl NameError {
    /// How to fix the name, as a sentence in the imperative for a person to read after the message.
    #[must_use]
    pub fn hint(&self) -> &'static str {
        match self {
            Self::ReservedCrate { .. } => {
                "rename the crate's library, with `name` under `[lib]` in its `Cargo.toml`"
            }
            Self::ReservedDependency { .. } => {
                "rename the dependency in `Cargo.toml`: change its key under `[dependencies]`, \
                 and give the package's own name with `package`"
            }
            Self::HostCrate { .. } => {
                "rename the host's module, or the crate's library, with `name` under `[lib]` in \
                 its `Cargo.toml`"
            }
            Self::HostDependency { .. } => {
                "rename the host's module, or the dependency in `Cargo.toml`: change its key under \
                 `[dependencies]`, and give the package's own name with `package`"
            }
        }
    }
}

impl fmt::Display for NameError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::ReservedCrate { name } => {
                write!(f, "the crate `{name}` has the name of a standard library")
            }
            Self::ReservedDependency { name, dependent } => write!(
                f,
                "the dependency `{name}` of the crate `{dependent}` has the name of a standard \
                 library"
            ),
            Self::HostCrate { name, module } => write!(
                f,
                "the crate `{name}` shares its name with the host's module `{module}`"
            ),
            Self::HostDependency {
                name,
                dependent,
                module,
            } => write!(
                f,
                "the dependency `{name}` of the crate `{dependent}` shares its name with the \
                 host's module `{module}`"
            ),
        }
    }
}

impl error::Error for NameError {}
