//! The graph of the crates that `cargo metadata` lists: [`ModuleGraph::from_metadata`], which reads
//! each crate's files through [`Files`]. It is a module of its own because only the tools build a
//! graph this way; a host's crates are compiled into it.
//!
//! [`cargo`] reads Cargo's JSON, and [`error`] holds what can be wrong with it, with a crate's
//! manifest, and with a crate's files. The names go through the checks of [`crate::graph`], so a
//! crate that makes a graph here makes the same one in a host.

mod cargo;
mod error;

use std::collections::HashSet;
use std::io;
use std::path::Path;

use lunite_json::Json;

use crate::graph::{Found, ModuleGraph, Namespaces, Node, give};
use crate::limits::Limits;
use crate::names::module_name;

use cargo::{Declared, Dependencies, Listed, Listing, Resolved};
pub use error::{ManifestError, ManifestErrorKind, MetadataError};

/// The name of this crate, which every script crate depends on, as Cargo gives it.
const LUNITE_PACKAGE: &str = "lunite-package";

/// The version of this crate, which is the version of Lunite that it is part of.
const VERSION: &str = env!("CARGO_PKG_VERSION");

/// The one key of `[package.metadata.lunite]`.
const EXPORTS: &str = "exports";

/// What the graph asks about the files of a crate. A command-line tool implements it with the file
/// system, and a test with files held in memory.
///
/// `folder` is the crate's folder, which holds its `Cargo.toml`, as `cargo metadata` gives it.
///
/// An implementation decides which files a crate may use. Crates come from other people, so one
/// that reads the file system should refuse a file or a folder that a symbolic link takes outside
/// `folder`, and a file longer than the program would load. The graph passes its error on.
pub trait Files {
    /// Returns the path of each file under the `src/` folder of the crate in `folder`, in any
    /// order. Each path is relative to `src/`, with `/` between its parts on every platform. It can
    /// leave out the files that aren't modules, as [`module_name`] tells them, such as one whose
    /// name isn't UTF-8.
    ///
    /// # Errors
    ///
    /// Returns an error when the files can't be listed, or when one of them is refused.
    fn list(&mut self, folder: &Path) -> io::Result<Vec<String>>;

    /// Returns the bytes of a file of the crate in `folder`, whose `path` [`Files::list`] gave.
    ///
    /// # Errors
    ///
    /// Returns an error when the file can't be read, or is refused.
    fn read(&mut self, folder: &Path, path: &str) -> io::Result<Vec<u8>>;
}

impl ModuleGraph {
    /// Makes the graph of the script crates in `json`, the output of
    /// `cargo metadata --format-version 1`, reading their modules through `files`.
    ///
    /// The crates given to the graph, which [`ModuleGraph::package`] finds, are the members of the
    /// workspace that are script crates. The graph also holds each script crate that they depend
    /// on, directly or through other script crates, and that they dev-depend on. A crate is a
    /// script crate when its `Cargo.toml` has a `[package.metadata.lunite]` table; `require` never
    /// finds any other crate.
    ///
    /// The graph is the one that [`ModuleGraph::of`] makes of the same crates in a host, with the
    /// dev-dependencies for [`ModuleGraph::resolve_in_tests`] besides.
    ///
    /// ```
    /// use std::io;
    /// use std::path::Path;
    ///
    /// use lunite_package::{Files, Limits, ModuleGraph};
    ///
    /// /// A crate held in memory, with one module.
    /// struct Memory;
    ///
    /// impl Files for Memory {
    ///     fn list(&mut self, _folder: &Path) -> io::Result<Vec<String>> {
    ///         Ok(vec!["lib.rs".into(), "init.lit".into()])
    ///     }
    ///     fn read(&mut self, folder: &Path, path: &str) -> io::Result<Vec<u8>> {
    ///         Ok(format!("return '{}/src/{path}'", folder.display()).into_bytes())
    ///     }
    /// }
    ///
    /// # fn main() -> Result<(), Box<dyn std::error::Error>> {
    /// // What `cargo metadata` prints, without the keys the graph doesn't read.
    /// let json = r#"{
    ///     "packages": [
    ///         {
    ///             "id": "game", "name": "example-game", "version": "0.3.1",
    ///             "manifest_path": "/game/Cargo.toml",
    ///             "metadata": { "lunite": { "exports": [] } },
    ///             "targets": [{ "kind": ["lib"], "name": "game" }],
    ///             "dependencies": [{ "name": "lunite-package" }]
    ///         },
    ///         {
    ///             "id": "lunite", "name": "lunite-package", "version": "VERSION",
    ///             "manifest_path": "/lunite-package/Cargo.toml", "metadata": null,
    ///             "targets": [{ "kind": ["lib"], "name": "lunite_package" }],
    ///             "dependencies": []
    ///         }
    ///     ],
    ///     "workspace_members": ["game"],
    ///     "resolve": { "nodes": [
    ///         { "id": "game", "deps": [
    ///             { "name": "lunite_package", "pkg": "lunite", "dep_kinds": [{ "kind": null }] }
    ///         ] },
    ///         { "id": "lunite", "deps": [] }
    ///     ] }
    /// }"#
    /// .replace("VERSION", env!("CARGO_PKG_VERSION"));
    ///
    /// let graph = ModuleGraph::from_metadata(json.as_bytes(), &mut Memory, &Limits::default())?;
    /// let root = graph.resolve_outside("game")?;
    /// assert_eq!(root.source(), b"return '/game/src/init.lit'");
    /// # Ok(())
    /// # }
    /// ```
    ///
    /// # Errors
    ///
    /// Returns [`MetadataError::Json`] when `json` isn't JSON or passes a limit of
    /// [`Limits::json`], [`MetadataError::Format`] when it isn't what `cargo metadata` prints,
    /// [`MetadataError::Manifest`] when a script crate breaks a rule or passes another limit, and
    /// [`MetadataError::Files`] when `files` returns an error.
    pub fn from_metadata(
        json: &[u8],
        files: &mut impl Files,
        limits: &Limits,
    ) -> Result<Self, MetadataError> {
        let json = lunite_json::parse(json, &limits.json)?;
        let listing = Listing::read(&json)?;
        let mut found = Found::new(limits);
        let mut given = Namespaces::new();
        for member in listing.members()? {
            if member.lunite.is_some() {
                let name = library(member)?;
                found
                    .id(member.id, member)
                    .and_then(|id| give(&mut given, name.to_owned().into(), id))
                    .map_err(|error| member.name_error(name, error))?;
            }
        }
        let mut nodes = Vec::new();
        while let Some((package, id)) = found.next(nodes.len()) {
            let dependencies = listing.dependencies(package)?;
            // First, because a later version of Lunite can change every other rule.
            check_version(package, &dependencies)?;
            let exports = exports(package)?;
            let name = library(package)?;
            let mut node = Node::new(name.to_owned().into(), id)
                .map_err(|error| package.name_error(name, error))?;
            add_dependencies(&mut node, package, &dependencies, &mut found)?;
            add_modules(&mut node, package, &exports, files, limits)?;
            nodes.push(node);
        }
        Ok(Self::new(nodes, given))
    }
}

/// Returns the name of the library of `package`, a script crate, which is its own name in
/// `require`.
fn library<'json>(package: Listed<'json>) -> Result<&'json str, MetadataError> {
    package.library.ok_or_else(|| {
        let kind = ManifestErrorKind::NoLibrary {
            package: package.name.into(),
        };
        package.error(&["package", "name"], kind)
    })
}

/// Checks that `package`, a script crate, depends on a version of this crate that is compatible
/// with this one.
fn check_version(
    package: Listed<'_>,
    dependencies: &Dependencies<'_>,
) -> Result<(), MetadataError> {
    let mut known = false;
    for dependency in &dependencies.resolved {
        if dependency.normal && dependency.package.name == LUNITE_PACKAGE {
            let version = dependency.package.version;
            let expected = "a version";
            let series = series(version).ok_or(MetadataError::Format {
                key: "version",
                expected,
            })?;
            if Some(series) != self::series(VERSION) {
                let kind = ManifestErrorKind::IncompatibleLunitePackage {
                    package: package.name.into(),
                    version: version.into(),
                    lunite: VERSION.into(),
                };
                return Err(package.error(&dependencies.key(dependency, Declared::is_normal), kind));
            }
            known = true;
        }
    }
    if known {
        return Ok(());
    }
    let kind = ManifestErrorKind::MissingLunitePackage {
        package: package.name.into(),
    };
    Err(package.error(&["dependencies"], kind))
}

/// Returns the part of `version` that two versions share when Cargo takes them as compatible: the
/// first of its three numbers that isn't zero, with zeros after it. A pre-release or build tag, as
/// in `1.0.0-beta.1`, changes nothing.
fn series(version: &str) -> Option<[u64; 3]> {
    let numbers = version
        .split_once(['-', '+'])
        .map_or(version, |(numbers, _)| numbers);
    // A fourth part, which holds the rest of the text, is one too many.
    let parts = numbers.splitn(4, '.').map(|part| part.parse().ok());
    match parts.collect::<Option<Vec<u64>>>()?[..] {
        [0, 0, patch] => Some([0, 0, patch]),
        [0, minor, _] => Some([0, minor, 0]),
        [major, _, _] => Some([major, 0, 0]),
        _ => None,
    }
}

/// Checks the `[package.metadata.lunite]` table of `package`, and returns the names in its
/// `exports`, none when it has no such key.
fn exports<'json>(package: Listed<'json>) -> Result<Vec<&'json str>, MetadataError> {
    let table = ["package", "metadata", "lunite"];
    let entries = match package.lunite {
        Some(Json::Object(entries)) => entries,
        _ => {
            let kind = ManifestErrorKind::WrongType {
                key: "[package.metadata.lunite]",
                expected: "a table",
            };
            return Err(package.error(&table, kind));
        }
    };
    let mut exports = Vec::new();
    for (key, value) in entries {
        let place = [&table[..], &[key]].concat();
        if key != EXPORTS {
            let kind = ManifestErrorKind::UnknownKey { key: key.clone() };
            return Err(package.error(&place, kind));
        }
        let names = value
            .as_array()
            .and_then(|names| names.iter().map(Json::as_str).collect::<Option<Vec<_>>>());
        exports = names.ok_or_else(|| {
            let kind = ManifestErrorKind::WrongType {
                key: EXPORTS,
                expected: "an array of module names",
            };
            package.error(&place, kind)
        })?;
    }
    Ok(exports)
}

/// Adds the script crates that `package` depends on to its `node`, and to `found`.
fn add_dependencies<'json>(
    node: &mut Node,
    package: Listed<'json>,
    dependencies: &Dependencies<'json>,
    found: &mut Found<&'json str, Listed<'json>>,
) -> Result<(), MetadataError> {
    let is_script = |dependency: &&Resolved<'_>| dependency.package.lunite.is_some();
    let optional = dependencies.optional();
    for dependency in dependencies.resolved.iter().filter(is_script) {
        // A dev-dependency can be an optional dependency too, which Cargo then leaves out of the
        // crates the package uses.
        if dependency.is_in(&optional) {
            let kind = ManifestErrorKind::OptionalDependency {
                name: dependency.name.into(),
                dependent: node.name().into(),
            };
            let key = dependencies.key(dependency, Declared::is_optional);
            return Err(package.error(&key, kind));
        }
        if let Some(platform) = dependency.platform {
            let kind = ManifestErrorKind::PlatformDependency {
                name: dependency.name.into(),
                dependent: node.name().into(),
                platform: platform.into(),
            };
            let key = dependencies.key(dependency, |declared| declared.target == Some(platform));
            return Err(package.error(&key, kind));
        }
        if dependency.normal {
            found
                .id(dependency.package.id, dependency.package)
                .and_then(|id| node.add_dependency(dependency.name.to_owned().into(), id))
                .map_err(|error| {
                    package.error(&dependencies.key(dependency, Declared::is_normal), error)
                })?;
        }
    }
    // The dependencies come first, since a crate can be both.
    for dependency in dependencies.resolved.iter().filter(is_script) {
        if dependency.dev {
            found
                .id(dependency.package.id, dependency.package)
                .and_then(|id| node.add_dev_dependency(dependency.name.to_owned().into(), id))
                .map_err(|error| {
                    package.error(&dependencies.key(dependency, Declared::is_dev), error)
                })?;
        }
    }
    Ok(())
}

/// Reads the modules of `package` through `files` into its `node`, and checks that each name in
/// `exports` is one of them.
fn add_modules(
    node: &mut Node,
    package: Listed<'_>,
    exports: &[&str],
    files: &mut impl Files,
    limits: &Limits,
) -> Result<(), MetadataError> {
    let folder = package.folder();
    let src = folder.join("src");
    let paths = files.list(folder).map_err(|error| MetadataError::Files {
        path: src.clone(),
        error,
    })?;
    let mut modules: Vec<(String, String)> = paths
        .into_iter()
        .filter_map(|path| Some((module_name(&path)?, path)))
        .collect();
    // Sorted, so that the same files give the same error whatever order they are listed in.
    modules.sort_unstable();
    node.reserve_modules(modules.len(), limits)
        .map_err(|error| package.error(&[], error))?;
    let exported: HashSet<&str> = exports.iter().copied().collect();
    for (name, path) in modules {
        let source = files
            .read(folder, &path)
            .map_err(|error| MetadataError::Files {
                path: src.join(&path),
                error,
            })?;
        let exported = name.is_empty() || exported.contains(name.as_str());
        node.add_module(name.into(), source.into(), exported, limits)
            .map_err(|error| package.error(&[], error))?;
    }
    for name in exports {
        if !node.has_module(name) {
            let kind = ManifestErrorKind::UnknownExport {
                name: (*name).into(),
                package: node.name().into(),
            };
            let key = ["package", "metadata", "lunite", EXPORTS];
            return Err(package.error(&key, kind));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::series;

    #[test]
    fn versions_share_a_series_when_cargo_takes_them_as_compatible() {
        for (one, other) in [
            ("1.2.0", "1.9.3"),
            ("0.4.1", "0.4.9"),
            ("0.0.3", "0.0.3"),
            ("1.0.0-beta.1", "1.3.0"),
            ("0.2.0+build.5", "0.2.1"),
        ] {
            assert_eq!(series(one), series(other), "{one} and {other}");
            assert!(series(one).is_some(), "{one}");
        }
    }

    #[test]
    fn versions_of_different_series_are_not_compatible() {
        for (one, other) in [
            ("0.4.1", "0.5.0"),
            ("1.2.0", "2.0.0"),
            ("0.0.3", "0.0.4"),
            ("0.1.0", "1.0.0"),
            ("0.0.1", "0.1.0"),
        ] {
            assert_ne!(series(one), series(other), "{one} and {other}");
        }
    }

    #[test]
    fn text_that_is_not_a_version_has_no_series() {
        for text in [
            "",
            "1",
            "1.2",
            "1.2.3.4",
            "1.x.3",
            "1.2.",
            "-1.2.3",
            "99999999999999999999.0.0",
        ] {
            assert_eq!(series(text), None, "{text:?}");
        }
    }
}
