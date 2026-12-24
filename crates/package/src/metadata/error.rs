//! The errors of a graph built from `cargo metadata`: [`MetadataError`], which building one
//! returns, and [`ManifestError`], the one of its variants that a crate's author can fix, with the
//! code that the tools report it under.

use std::error;
use std::fmt;
use std::io;
use std::path::{Path, PathBuf};

use crate::error::GraphError;
use crate::names::{is_module_name, module_file};

/// Why the output of `cargo metadata` makes no graph.
#[derive(Debug)]
#[non_exhaustive]
pub enum MetadataError {
    /// The output isn't JSON, or it passes a limit of [`Limits::json`](crate::Limits::json).
    Json(lunite_json::Error),
    /// The output is JSON, but not what `cargo metadata --format-version 1` prints.
    Format {
        /// The key whose value is missing or wrong.
        key: &'static str,
        /// What its value must be.
        expected: &'static str,
    },
    /// A script crate breaks a rule. The error names the crate's `Cargo.toml`, and it has a code.
    Manifest(Box<ManifestError>),
    /// The files of a script crate can't be listed or read, or one of them was refused.
    Files {
        /// The crate's `src` folder, or the file.
        path: PathBuf,
        /// What went wrong.
        error: io::Error,
    },
}

impl From<lunite_json::Error> for MetadataError {
    fn from(error: lunite_json::Error) -> Self {
        Self::Json(error)
    }
}

impl From<ManifestError> for MetadataError {
    fn from(error: ManifestError) -> Self {
        Self::Manifest(Box::new(error))
    }
}

impl fmt::Display for MetadataError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Json(error) => write!(f, "can't read the output of `cargo metadata`: {error}"),
            Self::Format { key, expected } => write!(
                f,
                "can't read the output of `cargo metadata`: `{key}` isn't {expected}"
            ),
            Self::Manifest(error) => error.fmt(f),
            Self::Files { path, error } => write!(f, "can't read `{}`: {error}", path.display()),
        }
    }
}

// `Display` writes the whole of the error that a variant holds, so `source` doesn't give it again.
impl error::Error for MetadataError {}

/// A rule that a script crate breaks: a diagnostic of the tools, with an `M` code, a message, a
/// hint, and the place in the crate's `Cargo.toml` that it is about.
///
/// The JSON of `cargo metadata` gives no positions, so the place is a path of keys. A tool finds
/// the key in the file, and makes the diagnostic it reports. This crate doesn't make it, because
/// every script crate depends on this one, and the type of a diagnostic is in the parser's crate.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ManifestError {
    manifest: PathBuf,
    key: Vec<String>,
    kind: ManifestErrorKind,
}

impl ManifestError {
    pub(super) fn new(manifest: PathBuf, key: Vec<String>, kind: ManifestErrorKind) -> Self {
        Self {
            manifest,
            key,
            kind,
        }
    }

    /// The path of the crate's `Cargo.toml`, as Cargo gives it.
    #[must_use]
    pub fn manifest(&self) -> &Path {
        &self.manifest
    }

    /// The keys that lead from the root of the `Cargo.toml` to the value the error is about, such
    /// as `dependencies` and `json`. It is empty for an error about the crate's files.
    ///
    /// The file may lack the last of them: a dependency can take its table from the workspace's
    /// `Cargo.toml`, and a missing dependency has no key. The error is then about the closest key
    /// that the file holds.
    #[must_use]
    pub fn key(&self) -> &[String] {
        &self.key
    }

    /// Which rule the crate breaks.
    #[must_use]
    pub fn kind(&self) -> &ManifestErrorKind {
        &self.kind
    }

    /// The number of the error's `M` code, such as 1 for `M0001`. The [registry] of codes gives
    /// each one's meaning.
    ///
    /// [registry]: https://github.com/jabbott-iii/Lunite/blob/main/docs/specs/diagnostics.md#registry
    #[must_use]
    pub fn code(&self) -> u16 {
        self.kind.code()
    }

    /// How to fix the crate, for a person to read after the message, or `None` for an error whose
    /// message says it all.
    #[must_use]
    pub fn hint(&self) -> Option<String> {
        self.kind.hint()
    }
}

impl fmt::Display for ManifestError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.kind.fmt(f)
    }
}

impl error::Error for ManifestError {}

/// Which rule a script crate breaks.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum ManifestErrorKind {
    /// `[package.metadata.lunite]` holds a key that Lunite doesn't define.
    UnknownKey {
        /// The key.
        key: String,
    },
    /// `[package.metadata.lunite]` or its `exports` has a value of the wrong type.
    WrongType {
        /// The key, or the table as its header gives it.
        key: &'static str,
        /// What the value must be.
        expected: &'static str,
    },
    /// `exports` names a module that the crate doesn't have.
    UnknownExport {
        /// The name.
        name: String,
        /// The crate's name.
        package: String,
    },
    /// The package has no Rust library, so nothing can depend on it.
    NoLibrary {
        /// The package's name.
        package: String,
    },
    /// The package doesn't depend on `lunite-package`.
    MissingLunitePackage {
        /// The package's name.
        package: String,
    },
    /// The package depends on a version of `lunite-package` that isn't compatible with this one,
    /// so it needs another version of Lunite.
    IncompatibleLunitePackage {
        /// The package's name.
        package: String,
        /// The version of `lunite-package` that Cargo chose for it.
        version: String,
        /// The version of this crate, and so of the tool that uses it.
        lunite: String,
    },
    /// A dependency on a script crate is optional.
    OptionalDependency {
        /// The dependency's name.
        name: String,
        /// The name of the crate that depends on it.
        dependent: String,
    },
    /// A dependency on a script crate is limited to some platforms.
    PlatformDependency {
        /// The dependency's name.
        name: String,
        /// The name of the crate that depends on it.
        dependent: String,
        /// The platforms, as Cargo writes them.
        platform: String,
    },
    /// The crate breaks a rule that [`ModuleGraph::of`](crate::ModuleGraph::of) checks too, such as
    /// one for names, or passes a limit.
    Graph(GraphError),
}

impl ManifestErrorKind {
    /// Returns the number of the kind's `M` code, as the registry of the [diagnostics spec] lists
    /// them. A code never changes, so a new kind takes the next free number.
    ///
    /// [diagnostics spec]: https://github.com/jabbott-iii/Lunite/blob/main/docs/specs/diagnostics.md
    fn code(&self) -> u16 {
        match self {
            Self::UnknownKey { .. } => 1,
            Self::WrongType { .. } => 2,
            Self::UnknownExport { .. } => 3,
            Self::NoLibrary { .. } => 4,
            Self::MissingLunitePackage { .. } => 5,
            Self::IncompatibleLunitePackage { .. } => 6,
            Self::OptionalDependency { .. } => 7,
            Self::PlatformDependency { .. } => 8,
            Self::Graph(error) => error.code(),
        }
    }

    /// Returns how to fix the crate, when the message leaves it open.
    fn hint(&self) -> Option<String> {
        match self {
            Self::UnknownKey { .. } => Some("the table's only key is `exports`".into()),
            Self::WrongType { .. } => None,
            Self::UnknownExport { name, package } => Some(export_hint(name, package)),
            Self::NoLibrary { .. } => {
                Some("add `src/lib.rs`, the Rust library that other crates depend on".into())
            }
            Self::MissingLunitePackage { .. } => {
                Some("add the dependency with `cargo add lunite-package`".into())
            }
            Self::IncompatibleLunitePackage {
                version, lunite, ..
            } => Some(format!(
                "use a version of Lunite compatible with {version}, or a version of the crate \
                 that depends on `lunite-package` {lunite}"
            )),
            Self::OptionalDependency { .. } => {
                Some("remove `optional = true` from the dependency".into())
            }
            Self::PlatformDependency { .. } => {
                Some("move the dependency to `[dependencies]`".into())
            }
            Self::Graph(GraphError::DuplicateModule { name, .. }) => {
                let path = name.replace('.', "/");
                Some(format!(
                    "keep only one of `src/{path}.lit` and `src/{path}/init.lit`"
                ))
            }
            Self::Graph(error) => error.hint().map(Into::into),
        }
    }
}

/// Returns how to fix `name`, which the `exports` of the crate `package` holds and no module has.
fn export_hint(name: &str, package: &str) -> String {
    let inside = name
        .strip_prefix(package)
        .and_then(|rest| rest.strip_prefix('.'))
        .filter(|rest| is_module_name(rest));
    if let Some(inside) = inside {
        format!("leave out the crate's own name: `{inside}`")
    } else if is_module_name(name) {
        let file = module_file(name);
        format!("add the file `src/{file}`, or take the name out of `exports`")
    } else {
        "a module's name is made of Lua names joined by dots, such as `ai.planner` for \
         `src/ai/planner.lit`"
            .into()
    }
}

impl From<GraphError> for ManifestErrorKind {
    fn from(error: GraphError) -> Self {
        Self::Graph(error)
    }
}

impl fmt::Display for ManifestErrorKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnknownKey { key } => {
                write!(f, "unknown key `{key}` in `[package.metadata.lunite]`")
            }
            Self::WrongType { key, expected } => write!(f, "`{key}` isn't {expected}"),
            Self::UnknownExport { name, package } => {
                write!(
                    f,
                    "`exports` names `{name}`, but the crate `{package}` has no such module"
                )
            }
            Self::NoLibrary { package } => {
                write!(f, "the script crate `{package}` has no Rust library")
            }
            Self::MissingLunitePackage { package } => write!(
                f,
                "the script crate `{package}` doesn't depend on `lunite-package`"
            ),
            Self::IncompatibleLunitePackage {
                package,
                version,
                lunite,
            } => write!(
                f,
                "the script crate `{package}` needs Lunite {version}, which isn't compatible with \
                 this version, {lunite}"
            ),
            Self::OptionalDependency { name, dependent } => write!(
                f,
                "the dependency `{name}` of the crate `{dependent}` is a script crate, so it can't \
                 be optional"
            ),
            Self::PlatformDependency {
                name,
                dependent,
                platform,
            } => write!(
                f,
                "the dependency `{name}` of the crate `{dependent}` is a script crate, so it can't \
                 be limited to `{platform}`"
            ),
            Self::Graph(error) => error.fmt(f),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::ManifestErrorKind;
    use crate::error::GraphError;
    use crate::names::{NameError, is_module_name, module_file, module_name};

    /// One error of each code, in the order of the codes.
    fn kinds() -> Vec<ManifestErrorKind> {
        let (name, package) = (|| String::from("json"), || String::from("game"));
        let graph = [
            NameError::ReservedCrate { name: name() }.into(),
            NameError::ReservedDependency {
                name: name(),
                dependent: package(),
            }
            .into(),
            GraphError::InvalidCrateName { name: name() },
            GraphError::InvalidDependencyName {
                name: name(),
                dependent: package(),
            },
            GraphError::DuplicateNamespace {
                name: name(),
                package: package(),
            },
            GraphError::DuplicatePackage { name: name() },
            GraphError::DuplicateModule {
                name: name(),
                package: package(),
            },
            GraphError::ModuleNameTooLong {
                package: package(),
                len: 2,
                limit: 1,
            },
            GraphError::TooManyModules {
                package: package(),
                count: 2,
                limit: 1,
            },
            GraphError::TooManyPackages { limit: 1 },
        ];
        let mut kinds = vec![
            ManifestErrorKind::UnknownKey { key: name() },
            ManifestErrorKind::WrongType {
                key: "exports",
                expected: "an array",
            },
            ManifestErrorKind::UnknownExport {
                name: name(),
                package: package(),
            },
            ManifestErrorKind::NoLibrary { package: package() },
            ManifestErrorKind::MissingLunitePackage { package: package() },
            ManifestErrorKind::IncompatibleLunitePackage {
                package: package(),
                version: "0.1.0".into(),
                lunite: "0.2.0".into(),
            },
            ManifestErrorKind::OptionalDependency {
                name: name(),
                dependent: package(),
            },
            ManifestErrorKind::PlatformDependency {
                name: name(),
                dependent: package(),
                platform: "cfg(unix)".into(),
            },
        ];
        kinds.extend(graph.map(ManifestErrorKind::Graph));
        kinds
    }

    #[test]
    fn numbers_the_kinds_from_1_in_order() {
        let codes: Vec<u16> = kinds().iter().map(ManifestErrorKind::code).collect();
        assert_eq!(codes, (1..=18).collect::<Vec<u16>>());
    }

    #[test]
    fn lists_every_code_in_the_registry_of_the_diagnostics_spec() {
        let spec = include_str!("../../../../docs/specs/diagnostics.md");
        // The table of prefixes has a row for `M` too, with no digits.
        let registry: Vec<u16> = spec
            .lines()
            .filter_map(|line| line.strip_prefix("| `M"))
            .filter_map(|row| row.split('`').next().and_then(|code| code.parse().ok()))
            .collect();
        let codes: Vec<u16> = kinds().iter().map(ManifestErrorKind::code).collect();
        assert_eq!(registry, codes);
    }

    #[test]
    fn errors_that_no_tool_reports_share_the_code_of_the_closest_one() {
        let (name, module) = (|| String::from("json"), || String::from("json.fast"));
        for (error, code) in [
            (
                GraphError::from(NameError::HostCrate {
                    name: name(),
                    module: module(),
                }),
                9,
            ),
            (
                GraphError::from(NameError::HostDependency {
                    name: name(),
                    dependent: name(),
                    module: module(),
                }),
                10,
            ),
            (
                GraphError::InvalidModuleName {
                    name: module(),
                    package: name(),
                },
                16,
            ),
        ] {
            assert_eq!(ManifestErrorKind::from(error).code(), code);
        }
    }

    #[test]
    fn the_file_a_hint_names_holds_the_module() {
        for name in [
            "",
            "a",
            "a.b",
            "main",
            "a.main",
            "main.a",
            "init",
            "a.init",
            "init.a",
            "init.init",
        ] {
            assert!(is_module_name(name), "{name:?}");
            let file = module_file(name);
            assert_eq!(module_name(&file).as_deref(), Some(name), "{file:?}");
        }
    }
}
