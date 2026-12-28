//! Translates a script and runs the result.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU32, Ordering};
use std::{env, fs};

use lunite_dense::{Spelling, translate};

/// What a script printed, and the error that stopped it, or an empty text.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Outcome {
    pub(crate) printed: String,
    pub(crate) error: String,
}

/// The folder of this package.
pub(crate) fn package() -> &'static Path {
    Path::new(env!("CARGO_MANIFEST_DIR"))
}

/// The root of the repository.
pub(crate) fn repository() -> PathBuf {
    package().join("../..").canonicalize().unwrap()
}

/// Reads a file, whose path starts at the root of the repository.
pub(crate) fn read(path: &str) -> String {
    let path = repository().join(path);
    fs::read_to_string(&path).unwrap_or_else(|error| panic!("{}: {error}", path.display()))
}

/// The `lunite` of the workspace, which the first call builds.
fn lunite() -> &'static Path {
    static BUILT: OnceLock<PathBuf> = OnceLock::new();
    BUILT.get_or_init(|| {
        let target = repository().join("target");
        let status = Command::new(env!("CARGO"))
            .args([
                "build",
                "--quiet",
                "--locked",
                "--package",
                "lunite-cli",
                "--target-dir",
            ])
            .arg(&target)
            .current_dir(repository())
            .status()
            .unwrap();
        assert!(status.success(), "failed to build lunite");
        target
            .join("debug")
            .join(format!("lunite{}", env::consts::EXE_SUFFIX))
    })
}

/// Runs a script in today's syntax with today's library.
pub(crate) fn run_today(script: &str) -> Outcome {
    run_after("", script)
}

/// Runs a script in today's syntax under the name `demo.lit`, in a folder of its own, after the
/// code of `init`.
fn run_after(init: &str, script: &str) -> Outcome {
    static FOLDERS: AtomicU32 = AtomicU32::new(0);
    let number = FOLDERS.fetch_add(1, Ordering::Relaxed);
    let folder = Path::new(env!("CARGO_TARGET_TMPDIR")).join(number.to_string());
    fs::create_dir_all(&folder).unwrap();
    fs::write(folder.join("demo.lit"), script).unwrap();
    let output = Command::new(lunite())
        .args(["run", "demo.lit"])
        .env("LUNITE_INIT", init)
        .current_dir(&folder)
        .output()
        .unwrap();
    let errors = String::from_utf8(output.stderr).unwrap();
    let error = errors.lines().next().unwrap_or_default();
    assert_eq!(output.status.success(), error.is_empty(), "{errors}");
    Outcome {
        printed: String::from_utf8(output.stdout).unwrap(),
        error: error.strip_prefix("lunite: ").unwrap_or(error).to_owned(),
    }
}

/// Translates a script and runs it. A script that the translator refuses fails the test.
pub(crate) fn run(source: &str, spelling: Spelling) -> Outcome {
    let library = format!("@{}", package().join("library.lit").display());
    match translate(source, spelling) {
        Ok(script) => run_after(&library, &script),
        Err(error) => panic!("the translator refused this script at {error}\n{source}"),
    }
}
