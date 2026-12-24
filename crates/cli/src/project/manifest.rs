//! Reads a script crate's `Cargo.toml`, and reports what is wrong with a crate at its place there.
//! Cargo gives the values but no positions, so [`report`] finds the place in the file with
//! `lunite-toml`.

use std::io;
use std::ops::Range;
use std::path::Path;

use lunite_package::{ManifestError, MetadataError};
use lunite_syntax::{Code, Diagnostic, LineMap, Severity, SourceId, Span, Tool};
use lunite_toml::{Item, Limits, Table, Toml};

use crate::project::shown;
use crate::{Report, Status, parse, text};

/// The name of the file that describes a crate to Cargo.
pub(crate) const FILE: &str = "Cargo.toml";

/// The keys that lead to the table that makes a crate a script crate.
pub(crate) const SCRIPTS: [&str; 3] = ["package", "metadata", "lunite"];

/// Reads the file at `path`, a `Cargo.toml`, up to one byte past the length that `lunite-toml`
/// reads, so that it refuses a longer one.
pub(crate) fn read(path: &Path) -> io::Result<Vec<u8>> {
    let limit = Limits::default().len;
    parse::read(path, u32::try_from(limit).unwrap_or(u32::MAX))
}

/// Returns whether the `Cargo.toml` in `folder` says that its crate isn't a script crate: it has no
/// `[package.metadata.lunite]`. A file that can't be read, or that `lunite-toml` refuses, says
/// nothing, because Cargo accepts some syntax that TOML 1.0.0 doesn't have.
pub(crate) fn has_no_scripts(folder: &Path) -> bool {
    read(&folder.join(FILE))
        .ok()
        .and_then(|source| lunite_toml::parse(&source, &Limits::default()).ok())
        .is_some_and(|table| value_at(&table, &SCRIPTS).is_none())
}

/// Returns the value that `keys` lead to from `table`, the root of a file.
pub(crate) fn value_at<'t>(table: &'t Table, keys: &[&str]) -> Option<&'t Toml> {
    let mut keys = keys.iter();
    let first = keys.next().and_then(|key| table.get(key));
    keys.fold(first, |found, key| {
        found
            .and_then(|item| item.value.as_table())
            .and_then(|table| table.get(key))
    })
    .map(|Item { value, .. }| value)
}

/// Returns the report of `error`, which kept a project's crates from making a graph, to a person in
/// `from`, the current folder: a diagnostic with its code for a crate that breaks a rule,
/// [`Status::Trouble`] for a file that can't be read or was refused, and the message alone for
/// output of Cargo's that this version of Lunite doesn't read.
pub(crate) fn report(error: &MetadataError, from: &Path) -> Report {
    match error {
        MetadataError::Manifest(error) => Report {
            status: Status::Failure,
            errors: render(error, from),
        },
        MetadataError::Files { path, error } => Report::trouble(format!(
            "lunite: cannot read '{}': {error}\n",
            shown(from, path).display()
        )),
        other => Report::refused(other, None),
    }
}

/// Returns `error` in the text format, at the closest key to its own that the crate's `Cargo.toml`
/// holds.
///
/// In a file that can't be read, or that `lunite-toml` refuses, the message names the key, and the
/// place is the start of the file.
fn render(error: &ManifestError, from: &Path) -> String {
    let path = error.manifest();
    let source = read(path).unwrap_or_default();
    let mut message = error.to_string();
    let span = match lunite_toml::parse(&source, &Limits::default()) {
        Ok(table) => closest(&table, error.key()),
        Err(_) => {
            if !error.key().is_empty() {
                message.push_str(&format!(" (at `{}`)", error.key().join(".")));
            }
            0..0
        }
    };
    let mut diagnostic = Diagnostic::new(
        Code::new(Tool::Manifest, error.code()),
        Severity::Error,
        message,
        Span {
            source: SourceId::new(0),
            start: offset(span.start),
            end: offset(span.end),
        },
    );
    diagnostic.notes.extend(error.hint());
    // A line map refuses only a source longer than `read` gives.
    LineMap::new(&source)
        .map(|lines| text::render(&shown(from, path), &source, &lines, &diagnostic))
        .unwrap_or_default()
}

/// Returns the span of the last of `keys`, a path from `table`, the root of a file, that the file
/// holds, or the start of the file when it holds none.
fn closest(table: &Table, keys: &[String]) -> Range<usize> {
    let mut span = 0..0;
    let mut table = Some(table);
    for key in keys {
        let found = table.and_then(|table| table.key_span(key).zip(table.get(key)));
        let Some((key, item)) = found else {
            break;
        };
        span = key;
        table = item.value.as_table();
    }
    span
}

/// Converts an offset in a `Cargo.toml` to a `u32`, which holds every offset of a file that
/// [`read`] gives.
fn offset(offset: usize) -> u32 {
    u32::try_from(offset).unwrap_or(u32::MAX)
}

#[cfg(test)]
mod tests {
    use std::io;
    use std::path::{Path, PathBuf};

    use lunite_package::{Files, Limits, MetadataError, ModuleGraph};

    use super::{has_no_scripts, report};
    use crate::scratch::Scratch;
    use crate::{Report, Status};

    /// A crate with one file, `src/init.lit`, which can't be read. Every other error of these tests
    /// is one that the graph finds before it reads the file.
    struct Unreadable;

    impl Files for Unreadable {
        fn list(&mut self, _: &Path) -> io::Result<Vec<String>> {
            Ok(vec!["init.lit".into()])
        }

        fn read(&mut self, _: &Path, _: &str) -> io::Result<Vec<u8>> {
            Err(io::Error::other("the disk is on fire"))
        }
    }

    /// The error of the graph of one crate, whose `Cargo.toml` is in `folder`, whose library is
    /// named `library`, and whose `[package.metadata.lunite]` is `table`, in JSON.
    fn error(folder: &Path, library: &str, table: &str) -> MetadataError {
        let version = env!("CARGO_PKG_VERSION");
        let path = folder.join("Cargo.toml");
        // Every character that a path needs escaped, Rust's `Debug` escapes as JSON does.
        let path = format!("{:?}", path.to_str().expect("the path is UTF-8"));
        let json = format!(
            r#"{{"packages": [
                {{"id": "game", "name": "game", "version": "0.1.0", "manifest_path": {path},
                  "targets": [{{"kind": ["lib"], "name": "{library}"}}],
                  "metadata": {{"lunite": {table}}},
                  "dependencies": [{{"name": "lunite-package"}}]}},
                {{"id": "lunite", "name": "lunite-package", "version": "{version}",
                  "manifest_path": "/lunite/Cargo.toml", "targets": [], "metadata": null,
                  "dependencies": []}}],
              "workspace_members": ["game"],
              "resolve": {{"nodes": [
                {{"id": "game", "deps": [{{"name": "lunite_package", "pkg": "lunite",
                  "dep_kinds": [{{"kind": null}}]}}]}},
                {{"id": "lunite", "deps": []}}]}}}}"#
        );
        ModuleGraph::from_metadata(json.as_bytes(), &mut Unreadable, &Limits::default())
            .expect_err("the crate breaks a rule")
    }

    /// The text that reports `error` to a person in `from`, which is a failure.
    fn failure(error: &MetadataError, from: &Path) -> String {
        let report = report(error, from);
        assert_eq!(report.status, Status::Failure);
        report.errors
    }

    #[test]
    fn shows_an_error_at_its_key() {
        let scratch = Scratch::new("at-key");
        scratch.write(
            "Cargo.toml",
            "[package]\nname = \"game\"\n\n[package.metadata.lunite]\nexport = []\n",
        );
        let error = error(scratch.folder(), "game", r#"{"export": []}"#);
        assert_eq!(
            failure(&error, scratch.folder()),
            "\
Cargo.toml:5:1: error[M0001]: unknown key `export` in `[package.metadata.lunite]`
5 | export = []
  | ^^^^^^
  = hint: the table's only key is `exports`
"
        );
    }

    #[test]
    fn shows_an_error_at_the_closest_key_that_the_file_holds() {
        let scratch = Scratch::new("closest-key");
        scratch.write("Cargo.toml", "package.metadata = 3\n");
        let error = error(scratch.folder(), "game", r#"{"export": []}"#);
        let shown = failure(&error, scratch.folder());
        assert!(
            shown.starts_with("Cargo.toml:1:9: error[M0001]: "),
            "{shown}"
        );
        assert!(shown.contains("\n  |         ^^^^^^^^\n"), "{shown}");
    }

    #[test]
    fn names_the_key_in_a_file_that_only_cargo_can_read() {
        let scratch = Scratch::new("only-cargo");
        scratch.write("Cargo.toml", "[package]\nmetadata = {\n  lunite = {} }\n");
        let error = error(scratch.folder(), "game", r#"{"export": []}"#);
        let shown = failure(&error, scratch.folder());
        let start = "\
Cargo.toml:1:1: error[M0001]: unknown key `export` in `[package.metadata.lunite]` \
(at `package.metadata.lunite.export`)
1 | [package]
  | ^
";
        assert!(shown.starts_with(start), "{shown}");
    }

    #[test]
    fn shows_an_error_without_a_key_at_the_start_of_the_file() {
        // There is no `Cargo.toml` to look in, as if it was removed since Cargo read it.
        let scratch = Scratch::new("no-key");
        let error = error(scratch.folder(), "string", r#"{"exports": []}"#);
        let other = scratch.path("other");
        let shown = failure(&error, &other);
        let path = scratch.path("Cargo.toml");
        let start = format!("{}:1:1: error[M0009]: ", path.display());
        assert!(shown.starts_with(&start), "{shown}");
    }

    #[test]
    fn reports_a_file_that_was_refused_as_trouble() {
        let folder = PathBuf::from("project");
        let error = error(&folder, "game", r#"{"exports": []}"#);
        let path = Path::new("src").join("init.lit");
        assert_eq!(
            report(&error, &folder),
            Report::trouble(format!(
                "lunite: cannot read '{}': the disk is on fire\n",
                path.display()
            ))
        );
    }

    #[test]
    fn reports_output_of_cargo_that_it_does_not_read() {
        let error = ModuleGraph::from_metadata(b"{}", &mut Unreadable, &Limits::default())
            .expect_err("the output lacks every key");
        assert_eq!(
            failure(&error, Path::new("project")),
            format!("lunite: {error}\n")
        );
    }

    #[test]
    fn tells_a_crate_without_scripts_from_one_that_may_have_them() {
        let scratch = Scratch::new("has-scripts");
        for (text, expected) in [
            ("", true),
            ("[package]\nname = \"game\"\n", true),
            ("[package]\nmetadata = 3\n", true),
            ("[package.metadata.docs.rs]\n", true),
            ("[package.metadata.lunite]\n", false),
            ("package.metadata.lunite.exports = []\n", false),
            // Cargo reads this one, and `lunite-toml` doesn't.
            ("[package]\nmetadata = {\n}\n", false),
        ] {
            scratch.write("Cargo.toml", text);
            assert_eq!(has_no_scripts(scratch.folder()), expected, "{text}");
        }
        assert!(!has_no_scripts(&scratch.path("missing")));
    }
}
