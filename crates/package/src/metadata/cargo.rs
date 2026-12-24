//! What the JSON of `cargo metadata` says about each package. It is a module of its own so that one
//! place knows the shape of Cargo's output, which [`Listing`] reads into typed values.
//!
//! The [Cargo book] describes the format. A package's `dependencies` are those that its
//! `Cargo.toml` declares, with its optional ones, and its node under `resolve` holds those that
//! Cargo chose, each with the name the package's Rust code uses. Neither has everything the graph
//! needs, so [`Dependencies`] holds both. Every lookup goes through a map, because the JSON can
//! hold as many entries as its length allows.
//!
//! [Cargo book]: https://doc.rust-lang.org/cargo/commands/cargo-metadata.html

use std::borrow::Cow;
use std::collections::{HashMap, HashSet};
use std::path::Path;

use lunite_json::Json;

use super::error::{ManifestError, ManifestErrorKind, MetadataError};
use crate::error::GraphError;

/// The packages of the JSON, each found by the ID that Cargo gives it.
pub(super) struct Listing<'json> {
    packages: HashMap<&'json str, Listed<'json>>,
    /// The dependencies that Cargo chose for each package.
    resolved: HashMap<&'json str, &'json [Json]>,
    members: &'json [Json],
}

/// One package of the JSON.
#[derive(Clone, Copy)]
pub(super) struct Listed<'json> {
    pub(super) id: &'json str,
    /// The package's name, which can differ from its library's.
    pub(super) name: &'json str,
    pub(super) version: &'json str,
    /// The name of its Rust library, if it has one that other crates can link.
    pub(super) library: Option<&'json str>,
    /// Its `[package.metadata.lunite]` table, which makes it a script crate, or the value that
    /// stands in the table's place.
    pub(super) lunite: Option<&'json Json>,
    /// The path of its `Cargo.toml`.
    manifest: &'json str,
    declared: &'json [Json],
}

/// The dependencies of one package.
pub(super) struct Dependencies<'json> {
    declared: Vec<Declared<'json>>,
    pub(super) resolved: Vec<Resolved<'json>>,
}

/// A dependency as a `Cargo.toml` declares it.
pub(super) struct Declared<'json> {
    /// The name of the package depended on.
    name: &'json str,
    /// The dependency's own key, when the package's name is given with `package` instead.
    rename: Option<&'json str>,
    /// `None` for `[dependencies]`, and otherwise `dev` or `build`.
    kind: Option<&'json str>,
    /// The platforms it is limited to, as its table's header gives them.
    pub(super) target: Option<&'json str>,
    optional: bool,
}

/// A dependency that Cargo chose a package for.
pub(super) struct Resolved<'json> {
    /// The name that the dependent's Rust code uses.
    pub(super) name: &'json str,
    pub(super) package: Listed<'json>,
    /// Whether `[dependencies]` holds it, for some platform at least.
    pub(super) normal: bool,
    /// Whether `[dev-dependencies]` holds it, for some platform at least.
    pub(super) dev: bool,
    /// One of the platforms it is limited to, when no table without a limit holds it.
    pub(super) platform: Option<&'json str>,
}

/// The names under which a package declares a dependency: the name of the package depended on, and
/// the name of the dependency's key in Rust code, when it has a key of its own.
type Names<'json> = (&'json str, Option<Cow<'json, str>>);

impl<'json> Listing<'json> {
    /// Reads `json`, the whole output of `cargo metadata`.
    pub(super) fn read(json: &'json Json) -> Result<Self, MetadataError> {
        let mut packages = HashMap::new();
        for package in array(json, "packages")? {
            let package = Listed::read(package)?;
            packages.insert(package.id, package);
        }
        let mut resolved = HashMap::new();
        let resolve = json.get("resolve").unwrap_or(&Json::Null);
        for node in array(resolve, "nodes")? {
            resolved.insert(string(node, "id")?, array(node, "deps")?);
        }
        Ok(Self {
            packages,
            resolved,
            members: array(json, "workspace_members")?,
        })
    }

    /// Returns the members of the workspace, in the order the JSON lists them.
    pub(super) fn members(&self) -> Result<Vec<Listed<'json>>, MetadataError> {
        self.members
            .iter()
            .map(|id| self.package(id.as_str(), "workspace_members"))
            .collect()
    }

    /// Returns the package whose ID is `id`, which the value of `key` gave.
    fn package(&self, id: Option<&str>, key: &'static str) -> Result<Listed<'json>, MetadataError> {
        id.and_then(|id| self.packages.get(id))
            .copied()
            .ok_or(MetadataError::Format {
                key,
                expected: "the ID of a package in `packages`",
            })
    }

    /// Returns the dependencies of `package`.
    pub(super) fn dependencies(
        &self,
        package: Listed<'json>,
    ) -> Result<Dependencies<'json>, MetadataError> {
        let resolved = self.resolved.get(package.id).ok_or(MetadataError::Format {
            key: "nodes",
            expected: "an array with a node for each package",
        })?;
        Ok(Dependencies {
            declared: package
                .declared
                .iter()
                .map(Declared::read)
                .collect::<Result<_, _>>()?,
            resolved: resolved
                .iter()
                .map(|dependency| self.resolved(dependency))
                .collect::<Result<_, _>>()?,
        })
    }

    /// Reads one item of a node's `deps`.
    fn resolved(&self, json: &'json Json) -> Result<Resolved<'json>, MetadataError> {
        let kinds = array(json, "dep_kinds")?;
        let normal = || kinds.iter().filter(|kind| text(kind, "kind").is_none());
        let is_everywhere = normal().any(|kind| text(kind, "target").is_none());
        Ok(Resolved {
            name: string(json, "name")?,
            package: self.package(json.get("pkg").and_then(Json::as_str), "pkg")?,
            normal: normal().next().is_some(),
            dev: kinds.iter().any(|kind| text(kind, "kind") == Some("dev")),
            platform: normal()
                .find_map(|kind| text(kind, "target"))
                .filter(|_| !is_everywhere),
        })
    }
}

impl<'json> Listed<'json> {
    /// Reads one item of `packages`.
    fn read(json: &'json Json) -> Result<Self, MetadataError> {
        // Rust code can link these kinds of library, unlike a `cdylib` or a procedural macro.
        let is_library = |target: &&Json| {
            let kinds = target.get("kind").and_then(Json::as_array);
            kinds.unwrap_or_default().iter().any(|kind| {
                kind.as_str()
                    .is_some_and(|kind| ["lib", "rlib", "dylib"].contains(&kind))
            })
        };
        Ok(Self {
            id: string(json, "id")?,
            name: string(json, "name")?,
            version: string(json, "version")?,
            library: array(json, "targets")?
                .iter()
                .find(is_library)
                .map(|target| string(target, "name"))
                .transpose()?,
            lunite: json.get("metadata").and_then(|table| table.get("lunite")),
            manifest: string(json, "manifest_path")?,
            declared: array(json, "dependencies")?,
        })
    }

    /// The folder that holds the package's `Cargo.toml`.
    pub(super) fn folder(&self) -> &'json Path {
        Path::new(self.manifest).parent().unwrap_or(Path::new(""))
    }

    /// Makes the error of a problem in the package's `Cargo.toml`, at the value that `key` leads to
    /// from the file's root.
    pub(super) fn error(&self, key: &[&str], kind: impl Into<ManifestErrorKind>) -> MetadataError {
        let key = key.iter().map(|&part| part.to_owned()).collect();
        ManifestError::new(self.manifest.into(), key, kind.into()).into()
    }

    /// Makes the error of a problem with `name`, the name of the package's library. The library has
    /// the package's name, with `_` for each `-`, unless `[lib]` gives another.
    pub(super) fn name_error(&self, name: &str, error: GraphError) -> MetadataError {
        let table = if name == self.name.replace('-', "_") {
            "package"
        } else {
            "lib"
        };
        self.error(&[table, "name"], error)
    }
}

impl<'json> Dependencies<'json> {
    /// The names of the optional dependencies in `[dependencies]`.
    pub(super) fn optional(&self) -> HashSet<Names<'json>> {
        self.declared
            .iter()
            .filter(|declared| declared.is_optional())
            .map(Declared::names)
            .collect()
    }

    /// Returns the path of keys, from the root of `Cargo.toml`, of the first declaration of
    /// `dependency` that `is_wanted` accepts.
    pub(super) fn key(
        &self,
        dependency: &Resolved<'json>,
        is_wanted: impl Fn(&Declared<'json>) -> bool,
    ) -> Vec<&'json str> {
        let is_declared = |declared: &&Declared<'json>| {
            dependency.is_in(&HashSet::from([declared.names()])) && is_wanted(declared)
        };
        // Cargo declares every dependency that it chooses a package for.
        self.declared
            .iter()
            .find(is_declared)
            .map_or_else(|| vec!["dependencies", dependency.name], Declared::key)
    }
}

impl<'json> Declared<'json> {
    /// Reads one item of a package's `dependencies`.
    fn read(json: &'json Json) -> Result<Self, MetadataError> {
        Ok(Self {
            name: string(json, "name")?,
            rename: text(json, "rename"),
            kind: text(json, "kind"),
            target: text(json, "target"),
            optional: json.get("optional") == Some(&Json::Bool(true)),
        })
    }

    /// Whether `[dependencies]` holds it, for some platform at least.
    pub(super) fn is_normal(&self) -> bool {
        self.kind.is_none()
    }

    /// Whether `[dependencies]` holds it as an optional one.
    pub(super) fn is_optional(&self) -> bool {
        self.is_normal() && self.optional
    }

    /// Whether `[dev-dependencies]` holds it, for some platform at least.
    pub(super) fn is_dev(&self) -> bool {
        self.kind == Some("dev")
    }

    fn names(&self) -> Names<'json> {
        // Rust code writes `_` for each `-` of a key.
        let rename = self.rename.map(|key| {
            if key.contains('-') {
                Cow::Owned(key.replace('-', "_"))
            } else {
                Cow::Borrowed(key)
            }
        });
        (self.name, rename)
    }

    /// The path of its key from the root of `Cargo.toml`.
    fn key(&self) -> Vec<&'json str> {
        let table = if self.is_dev() {
            "dev-dependencies"
        } else {
            "dependencies"
        };
        let mut key = self
            .target
            .map_or_else(Vec::new, |target| vec!["target", target]);
        key.extend([table, self.rename.unwrap_or(self.name)]);
        key
    }
}

impl<'json> Resolved<'json> {
    /// Whether one of `declared` declares this dependency. Without a key of its own, a dependency
    /// has the name of its package's library.
    pub(super) fn is_in(&self, declared: &HashSet<Names<'json>>) -> bool {
        let package = self.package.name;
        declared.contains(&(package, Some(self.name.into())))
            || (self.package.library == Some(self.name) && declared.contains(&(package, None)))
    }
}

/// Returns the array under `key` in `json`.
fn array<'json>(json: &'json Json, key: &'static str) -> Result<&'json [Json], MetadataError> {
    json.get(key)
        .and_then(Json::as_array)
        .ok_or(MetadataError::Format {
            key,
            expected: "an array",
        })
}

/// Returns the string under `key` in `json`.
fn string<'json>(json: &'json Json, key: &'static str) -> Result<&'json str, MetadataError> {
    text(json, key).ok_or(MetadataError::Format {
        key,
        expected: "a string",
    })
}

/// Returns the string under `key` in `json`, or `None` when it is null or missing.
fn text<'json>(json: &'json Json, key: &str) -> Option<&'json str> {
    json.get(key).and_then(Json::as_str)
}
