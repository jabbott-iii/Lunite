//! A folder for a unit test to write files in. The integration tests have a folder of Cargo's,
//! which it gives no unit test.

use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process;

/// An empty folder of one test's own, removed when the test ends.
#[derive(Debug)]
pub(crate) struct Scratch(PathBuf);

impl Scratch {
    /// Makes the folder of the test `name`, which no other test of the crate has.
    pub(crate) fn new(name: &str) -> Self {
        let folder = env::temp_dir().join(format!("lunite-cli-{}-{name}", process::id()));
        fs::create_dir_all(&folder).expect("the folder can be made");
        // On macOS, the system's folder for such files is behind a link, which Cargo follows.
        #[cfg(unix)]
        let folder = folder.canonicalize().expect("the folder has a path");
        Self(folder)
    }

    /// The folder.
    pub(crate) fn folder(&self) -> &Path {
        &self.0
    }

    /// The path of `path`, with `/` between its parts, in the folder.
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

    /// Makes `link` a link to the folder `target`, both in the folder: a symbolic link, or on
    /// Windows a junction, which needs no right that a user lacks by default.
    pub(crate) fn link_folder(&self, target: &str, link: &str) {
        let (target, link) = (self.path(target), self.path(link));
        #[cfg(unix)]
        std::os::unix::fs::symlink(target, link).expect("the link can be made");
        #[cfg(windows)]
        {
            let made = process::Command::new("cmd")
                .args(["/C", "mklink", "/J"])
                .arg(link)
                .arg(target)
                .output()
                .expect("cmd runs");
            assert!(made.status.success(), "{made:?}");
        }
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        // A folder left behind breaks no test, as the next run has another process ID.
        let _ = fs::remove_dir_all(&self.0);
    }
}
