//! Runs `lunite explain`, which prints the page of one diagnostic code, as `rustc --explain` does:
//! what the code means, code that gives it, and that code fixed. The pages are the Markdown files
//! of `pages/codes/`, which this module builds into the binary, so that they need no network and
//! match the version that prints them (ADR-0085).

use std::ffi::OsStr;
use std::io::{self, Write};

use crate::Report;
use crate::args::Usage;

/// Builds the page of each code into the binary, from the file in `pages/codes/` with its name.
macro_rules! pages {
    ($($code:literal)*) => {
        &[$(($code, include_str!(concat!("../pages/codes/", $code, ".md")))),*]
    };
}

/// Each code in the registry of the [diagnostics spec], in its order, with its page.
///
/// [diagnostics spec]: https://github.com/jabbott-iii/Lunite/blob/main/docs/specs/diagnostics.md#registry
const PAGES: &[(&str, &str)] = pages! {
    "P0001" "P0002" "P0003" "P0004" "P0005" "P0006" "P0007" "P0008" "P0009" "P0010"
    "P0011" "P0012" "P0013" "P0014" "P0015" "P0016" "P0017" "P0018" "P0019" "P0020"
    "P0021" "P0022" "P0023" "P0024" "P0025" "P0026" "P0027" "P0028"
    "M0001" "M0002" "M0003" "M0004" "M0005" "M0006" "M0007" "M0008" "M0009" "M0010"
    "M0011" "M0012" "M0013" "M0014" "M0015" "M0016" "M0017" "M0018"
};

/// Writes the page of `code` to `out`. The report is a usage error when no code has that name.
///
/// # Errors
///
/// Returns the error of a write to `out` that fails.
pub(crate) fn run(code: &OsStr, out: &mut impl Write) -> io::Result<Report> {
    match page(code) {
        Some(page) => out.write_all(page.as_bytes()).map(|()| Report::success()),
        None => Ok(Report::usage(&Usage::UnknownCode(code.to_owned()))),
    }
}

/// Returns the page of `code`, whose letter can be of either case, as `rustc --explain` takes its
/// codes.
fn page(code: &OsStr) -> Option<&'static str> {
    PAGES
        .iter()
        .find(|(name, _)| code.eq_ignore_ascii_case(name))
        .map(|(_, page)| *page)
}

#[cfg(test)]
mod tests {
    use std::ffi::OsStr;
    use std::path::Path;

    use lunite_package::{Limits, ModuleGraph};

    use super::page;
    use crate::project::disk::Disk;
    use crate::project::manifest;
    use crate::scratch::Scratch;
    use crate::{Report, Status};

    /// The JSON of `cargo metadata` for the crate `game` in `folder`, which depends on `count`
    /// script crates named `level0`, `level1`, and so on.
    fn metadata(folder: &Path, count: usize) -> String {
        // Rust's `Debug` escapes the quotes and the backslashes of a path as JSON does.
        let manifest = folder.join("Cargo.toml");
        let manifest = format!("{:?}", manifest.to_str().expect("the path is UTF-8"));
        let version = env!("CARGO_PKG_VERSION");
        let mut packages = format!(
            r#"{{"id": "lunite", "name": "lunite-package", "version": "{version}",
                "manifest_path": "/lunite/Cargo.toml", "targets": [], "metadata": null,
                "dependencies": []}}"#
        );
        let mut declared = String::from(r#"{"name": "lunite-package"}"#);
        let mut resolved = String::from(
            r#"{"name": "lunite_package", "pkg": "lunite", "dep_kinds": [{"kind": null}]}"#,
        );
        for level in 0..count {
            packages.push_str(&format!(
                r#", {{"id": "level{level}", "name": "level{level}", "version": "0.1.0",
                    "manifest_path": "/level{level}/Cargo.toml",
                    "targets": [{{"kind": ["lib"], "name": "level{level}"}}],
                    "metadata": {{"lunite": {{}}}}, "dependencies": []}}"#
            ));
            declared.push_str(&format!(r#", {{"name": "level{level}"}}"#));
            resolved.push_str(&format!(
                r#", {{"name": "level{level}", "pkg": "level{level}",
                    "dep_kinds": [{{"kind": null}}]}}"#
            ));
        }
        format!(
            r#"{{"packages": [{packages},
                {{"id": "game", "name": "game", "version": "0.1.0", "manifest_path": {manifest},
                  "targets": [{{"kind": ["lib"], "name": "game"}}],
                  "metadata": {{"lunite": {{}}}}, "dependencies": [{declared}]}}],
              "workspace_members": ["game"],
              "resolve": {{"nodes": [{{"id": "game", "deps": [{resolved}]}}]}}}}"#
        )
    }

    #[test]
    fn the_page_of_too_many_crates_shows_what_10_000_dependencies_give() {
        // `tests/explain.rs` checks every other page with crates on the disk, which would take tens
        // of thousands of files here. This test writes what Cargo would print about them instead.
        let page = page(OsStr::new("M0018")).expect("the code has a page");
        let level = |level: usize| format!("level{level} = {{ path = \"../level{level}\" }}\n");
        let shown = format!(
            "```toml\n[dependencies]\n{}{}# …\n{}```\n",
            level(0),
            level(1),
            level(9_999)
        );
        assert!(page.contains(&shown), "{page}");

        let scratch = Scratch::new("too-many-crates");
        let levels: String = (0..10_000).map(level).collect();
        scratch.write("Cargo.toml", &format!("[dependencies]\n{levels}"));
        let json = metadata(scratch.folder(), 10_000);
        let error =
            ModuleGraph::from_metadata(json.as_bytes(), &mut Disk::default(), &Limits::default())
                .expect_err("the crates pass the limit");
        let Report { status, errors } = manifest::report(&error, scratch.folder());
        assert_eq!(status, Status::Failure);
        assert!(
            page.contains(&format!("```text\n{errors}```\n")),
            "{errors}"
        );
    }
}
