//! A folder that holds script crates, for the tests that run `lunite` and Cargo on them.
//!
//! The crates need `lunite-package`, which Cargo takes from this repository instead of crates.io,
//! as the workspace's `.cargo/config.toml` says. The file also keeps Cargo off the network, and
//! Cargo's home folder is an empty one of the workspace's own, so no test depends on what the
//! machine has fetched, or waits for another test's Cargo.
//!
//! The folder is outside this repository, because Cargo looks for the workspace of a crate in the
//! folders above it, and would find Lunite's own there.

use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{self, Command, Output, Stdio};

/// A folder of one test's own, removed when the test ends.
pub(crate) struct Workspace(PathBuf);

impl Drop for Workspace {
    fn drop(&mut self) {
        // A folder left behind breaks no test, as the next run has another process ID.
        let _ = fs::remove_dir_all(&self.0);
    }
}

impl Workspace {
    /// Makes the empty workspace `name`, which no other test of the same program has.
    pub(crate) fn new(name: &str) -> Self {
        let folder = env::temp_dir().join(format!("lunite-crates-{}-{name}", process::id()));
        fs::create_dir_all(&folder).expect("the folder can be made");
        // On macOS, the system's folder for such files is behind a link, which Cargo follows.
        #[cfg(unix)]
        let folder = folder.canonicalize().expect("the folder has a path");
        let workspace = Self(folder);
        workspace.write(
            ".cargo/config.toml",
            &format!("{}[net]\noffline = true\n", patch()),
        );
        fs::create_dir(workspace.path("home")).expect("the folder can be made");
        workspace
    }

    /// The path of `path`, with `/` between its parts, in the workspace.
    pub(crate) fn path(&self, path: &str) -> PathBuf {
        self.0.join(path.split('/').collect::<PathBuf>())
    }

    /// Writes `text` to the file at `path`, in a folder made for it.
    pub(crate) fn write(&self, path: &str, text: &str) {
        let path = self.path(path);
        fs::create_dir_all(path.parent().expect("a file is in a folder"))
            .expect("the folder can be made");
        fs::write(path, text).expect("the file can be written");
    }

    /// What the file at `path` holds.
    pub(crate) fn read(&self, path: &str) -> String {
        fs::read_to_string(self.path(path)).expect("the file can be read")
    }

    /// Writes the script crate `name` in the folder `folder`, with `exports` and `dependencies` as
    /// its `Cargo.toml` writes them, and with its Rust library. The library compiles once
    /// `lunite sync` has written `src/scripts.rs`.
    pub(crate) fn add_crate(&self, folder: &str, name: &str, exports: &str, dependencies: &str) {
        self.write(
            &format!("{folder}/Cargo.toml"),
            &format!(
                "\
[package]
name = \"{name}\"
version = \"0.1.0\"
edition = \"2024\"

[package.metadata.lunite]
exports = {exports}

[dependencies]
lunite-package = \"{}\"
{dependencies}",
                env!("CARGO_PKG_VERSION")
            ),
        );
        self.write(
            &format!("{folder}/src/lib.rs"),
            "//! A script crate.\n\nmod scripts;\n\npub use scripts::PACKAGE;\n",
        );
    }

    /// A command that runs `lunite` with `args` in `folder`, with no input, and without the
    /// `LUNITE_INIT` of the environment the tests run in.
    pub(crate) fn command(&self, folder: &str, args: &[&str]) -> Command {
        let mut command = Command::new(env!("CARGO_BIN_EXE_lunite"));
        command
            .args(args)
            .current_dir(self.path(folder))
            .env("CARGO_HOME", self.path("home"))
            .env_remove("LUNITE_INIT")
            .stdin(Stdio::null());
        command
    }

    /// Runs `lunite` with `args` in `folder`.
    pub(crate) fn lunite(&self, folder: &str, args: &[&str]) -> Ran {
        Ran::of(&mut self.command(folder, args))
    }

    /// Runs Cargo with `args` in `folder`, where it treats each warning of the compiler as an
    /// error, and builds into the workspace. The programs it builds aren't Lunite's, so a
    /// measurement of coverage leaves them out.
    pub(crate) fn cargo(&self, folder: &str, args: &[&str]) -> Ran {
        Ran::of(
            Command::new("cargo")
                .args(args)
                .current_dir(self.path(folder))
                .env("CARGO_HOME", self.path("home"))
                .env("CARGO_TARGET_DIR", self.path("target"))
                .env("RUSTFLAGS", "-D warnings")
                .env_remove("CARGO_ENCODED_RUSTFLAGS")
                .env_remove("LLVM_PROFILE_FILE")
                .stdin(Stdio::null()),
        )
    }
}

/// The settings that make Cargo take `lunite-package` from this repository.
pub(crate) fn patch() -> String {
    let package = Path::new(env!("CARGO_MANIFEST_DIR"))
        .with_file_name("package")
        .display()
        .to_string();
    format!("[patch.crates-io]\nlunite-package = {{ path = '{package}' }}\n")
}

/// What a program that ended printed, and the status it exited with.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Ran {
    pub(crate) status: Option<i32>,
    pub(crate) stdout: String,
    pub(crate) stderr: String,
}

impl Ran {
    /// Runs `command` to its end.
    pub(crate) fn of(command: &mut Command) -> Self {
        let Output {
            status,
            stdout,
            stderr,
        } = command.output().expect("the program runs");
        let text = |bytes| String::from_utf8(bytes).expect("the output is UTF-8");
        Self {
            status: status.code(),
            stdout: text(stdout),
            stderr: text(stderr),
        }
    }

    /// Checks that the program succeeded, and returns what it wrote to standard output.
    pub(crate) fn printed(self) -> String {
        assert_eq!(self.status, Some(0), "{self:?}");
        self.stdout
    }

    /// Checks that the program failed with `status` and printed nothing, and returns what it wrote
    /// to standard error.
    pub(crate) fn refused(self, status: i32) -> String {
        assert_eq!(self.status, Some(status), "{self:?}");
        assert_eq!(self.stdout, "", "{self:?}");
        self.stderr
    }
}

/// `path`, with `/` between its parts, as the system writes it in a message.
pub(crate) fn native(path: &str) -> String {
    path.split('/').collect::<PathBuf>().display().to_string()
}
