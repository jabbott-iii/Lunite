//! Reads the modules of script crates from the file system. The crates a project depends on come
//! from other people, and one from a Git repository can hold a symbolic link to any file of the
//! user's. So [`Disk`] reads only regular files that lie inside their crate once every link is
//! followed, and the walk of a crate's folders has limits.

use std::fs::{self, DirEntry};
use std::io;
use std::path::{Path, PathBuf};

use lunite_package::{Files, module_name};

use crate::parse;

/// The most bytes of a file that a command reads from a crate, 16 MB, as many as a script can have.
pub(crate) const MAX_FILE_LEN: u32 = 16 * 1024 * 1024;

/// Why a file that isn't a regular one, such as a folder, a pipe, or a device, was refused.
pub(crate) const NOT_REGULAR: &str = "it isn't a regular file";

/// The files of script crates, as the file system holds them, under limits that a crate can't pass.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Disk {
    /// The most modules and folders in one crate.
    entries: usize,
    /// The length of the longest path under `src/`, in bytes. A symbolic link to a folder above it
    /// makes paths without end.
    path_len: usize,
    /// The length of the longest file, in bytes.
    file_len: u32,
}

impl Default for Disk {
    /// Returns limits of 50,000 modules and folders, paths of 1,024 bytes, and files of
    /// [`MAX_FILE_LEN`]. The first two are past what [`lunite_package::Limits`] allows, so a crate
    /// that breaks one of those gets an error with a code.
    fn default() -> Self {
        Self {
            entries: 50_000,
            path_len: 1_024,
            file_len: MAX_FILE_LEN,
        }
    }
}

impl Files for Disk {
    /// Returns the path of each file that holds a module by its name, whatever the file is.
    /// [`Disk::read`](Files::read) refuses one that isn't a regular file of the crate.
    ///
    /// It looks only in folders whose names can be part of a module's name.
    ///
    /// # Errors
    ///
    /// Returns an error when `src/` is missing or can't be read, when a symbolic link takes a
    /// folder outside the crate, and when the crate passes a limit.
    fn list(&mut self, folder: &Path) -> io::Result<Vec<String>> {
        let mut walk = Walk {
            limits: *self,
            root: fs::canonicalize(folder)?,
            modules: Vec::new(),
            waiting: Vec::new(),
            folders: 0,
        };
        walk.enter(String::new(), &folder.join("src"))?;
        while let Some((prefix, folder)) = walk.waiting.pop() {
            fs::read_dir(&folder).and_then(|mut entries| {
                entries.try_for_each(|entry| entry.and_then(|entry| walk.visit(&prefix, &entry)))
            })?;
        }
        Ok(walk.modules)
    }

    /// Returns what the file at `path`, under the `src/` of the crate in `folder`, holds.
    ///
    /// # Errors
    ///
    /// Returns an error when a symbolic link takes the file outside the crate, when it isn't a
    /// regular file or is longer than the limit, and when it can't be read.
    fn read(&mut self, folder: &Path, path: &str) -> io::Result<Vec<u8>> {
        let root = fs::canonicalize(folder)?;
        let real = fs::canonicalize(folder.join("src").join(path))?;
        if !real.starts_with(&root) {
            return Err(io::Error::other(
                "a symbolic link takes it outside its crate",
            ));
        }
        // A pipe is never opened, because that waits until a program writes to it.
        if !real.is_file() {
            return Err(io::Error::other(NOT_REGULAR));
        }
        let limit = self.file_len;
        parse::read(&real, limit).and_then(|source| {
            if source.len() > usize::try_from(limit).unwrap_or(usize::MAX) {
                return Err(io::Error::other(format!(
                    "the file is longer than the limit of {limit} bytes"
                )));
            }
            Ok(source)
        })
    }
}

/// A walk of the folders of one crate.
struct Walk {
    limits: Disk,
    /// The crate's folder, with every link followed.
    root: PathBuf,
    /// The path of each module found, relative to `src/`, with `/` between its parts.
    modules: Vec<String>,
    /// The folders to look in: what the path of each file in one starts with, and the folder with
    /// every link followed.
    waiting: Vec<(String, PathBuf)>,
    /// How many folders the walk has found.
    folders: usize,
}

impl Walk {
    /// Adds the folder at `path` to those to look in, whose files have paths that start with
    /// `prefix`.
    fn enter(&mut self, prefix: String, path: &Path) -> io::Result<()> {
        let real = fs::canonicalize(path)?;
        if !real.starts_with(&self.root) {
            return Err(io::Error::other(format!(
                "a symbolic link takes the folder 'src/{}' outside its crate",
                prefix.trim_end_matches('/')
            )));
        }
        self.folders += 1;
        self.waiting.push((prefix, real));
        Ok(())
    }

    /// Takes one `entry` of a folder whose files have paths that start with `prefix`: keeps the
    /// path of a module, and enters a folder that can hold one.
    fn visit(&mut self, prefix: &str, entry: &DirEntry) -> io::Result<()> {
        // A name that isn't UTF-8 is no module's, because each part of a module's name is ASCII.
        let path = format!("{prefix}{}", entry.file_name().to_string_lossy());
        if path.len() > self.limits.path_len {
            return Err(io::Error::other(format!(
                "it holds a path longer than the limit of {} bytes, '{path}'",
                self.limits.path_len
            )));
        }
        if module_name(&path).is_some() {
            self.modules.push(path);
        } else if module_name(&format!("{path}/init.lit")).is_some() && entry.path().is_dir() {
            self.enter(format!("{path}/"), &entry.path())?;
        }
        if self.modules.len() + self.folders > self.limits.entries {
            return Err(io::Error::other(format!(
                "it holds more modules and folders than the limit of {}",
                self.limits.entries
            )));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use std::io;

    use lunite_package::Files;

    use super::Disk;
    use crate::scratch::Scratch;

    /// A crate with the files at `paths`, under its `src/`, each holding its own path.
    fn package(name: &str, paths: &[&str]) -> Scratch {
        let package = Scratch::new(name);
        for path in paths {
            package.write(&format!("src/{path}"), path);
        }
        package
    }

    /// The modules that `disk` lists for `package`, sorted, or the error's message.
    fn list(mut disk: Disk, package: &Scratch) -> Result<Vec<String>, String> {
        let listed = disk.list(package.folder());
        listed.map_err(message).map(|mut paths| {
            paths.sort_unstable();
            paths
        })
    }

    /// What `disk` reads from the file at `path` of `package`, or the error's message.
    fn read(mut disk: Disk, package: &Scratch, path: &str) -> Result<String, String> {
        disk.read(package.folder(), path)
            .map(|source| String::from_utf8_lossy(&source).into_owned())
            .map_err(message)
    }

    fn message(error: io::Error) -> String {
        error.to_string()
    }

    #[test]
    fn lists_the_modules_of_a_crate_and_reads_each() {
        let package = package(
            "modules",
            &[
                "init.lit",
                "main.lit",
                "lib.rs",
                "a/b/c.lit",
                "a/init.lit",
                "a/notes.txt",
                "my-files/d.lit",
                "e.lit.d/f.lit",
            ],
        );
        let disk = Disk::default();
        let modules = list(disk, &package).expect("the crate is right");
        assert_eq!(modules, ["a/b/c.lit", "a/init.lit", "init.lit"]);
        for path in &modules {
            assert_eq!(read(disk, &package, path).as_ref(), Ok(path));
        }
    }

    #[test]
    fn fails_for_a_crate_that_is_missing_or_has_no_source_folder() {
        let empty = Scratch::new("no-source");
        assert!(list(Disk::default(), &empty).is_err());
        let path = empty.path("missing");
        assert!(Disk::default().list(&path).is_err());
        assert!(Disk::default().read(&path, "init.lit").is_err());
        assert!(Disk::default().read(empty.folder(), "init.lit").is_err());
    }

    #[test]
    fn refuses_a_folder_that_a_link_takes_outside_the_crate() {
        let scratch = Scratch::new("folder-outside");
        scratch.write("secrets/key.lit", "secret");
        scratch.write("game/src/a/init.lit", "a");
        scratch.link_folder("secrets", "game/src/a/b");
        let mut disk = Disk::default();
        let game = scratch.path("game");
        assert_eq!(
            disk.list(&game).map_err(message),
            Err("a symbolic link takes the folder 'src/a/b' outside its crate".into())
        );
        assert_eq!(
            disk.read(&game, "a/b/key.lit").map_err(message),
            Err("a symbolic link takes it outside its crate".into())
        );
    }

    #[test]
    fn refuses_a_source_folder_that_is_outside_the_crate() {
        let scratch = Scratch::new("source-outside");
        scratch.write("secrets/key.lit", "secret");
        scratch.write("game/Cargo.toml", "");
        scratch.link_folder("secrets", "game/src");
        assert_eq!(
            Disk::default().list(&scratch.path("game")).map_err(message),
            Err("a symbolic link takes the folder 'src/' outside its crate".into())
        );
    }

    #[test]
    fn follows_a_link_that_stays_in_the_crate() {
        let package = package("folder-inside", &["a/x.lit"]);
        package.write("shared/y.lit", "y");
        package.link_folder("shared", "src/b");
        let disk = Disk::default();
        assert_eq!(
            list(disk, &package),
            Ok(vec!["a/x.lit".into(), "b/y.lit".into()])
        );
        assert_eq!(read(disk, &package, "b/y.lit"), Ok("y".into()));
    }

    #[test]
    fn stops_at_the_limit_on_a_path_in_folders_that_a_link_repeats() {
        let package = package("loop", &["init.lit"]);
        package.link_folder("src", "src/a");
        package.link_folder("src", "src/b");
        let disk = Disk {
            path_len: 8,
            ..Disk::default()
        };
        // Which link the walk takes first depends on the order in which the system lists them.
        let error = list(disk, &package).expect_err("the paths have no end");
        let start = "it holds a path longer than the limit of 8 bytes, '";
        assert!(error.starts_with(start), "{error}");
        assert!(list(Disk::default(), &package).is_err());
    }

    #[test]
    fn takes_a_path_as_long_as_the_limit() {
        let package = package("path-length", &["a/b.lit"]);
        let with = |path_len| Disk {
            path_len,
            ..Disk::default()
        };
        assert_eq!(list(with(7), &package), Ok(vec!["a/b.lit".into()]));
        assert_eq!(
            list(with(6), &package),
            Err("it holds a path longer than the limit of 6 bytes, 'a/b.lit'".into())
        );
    }

    #[test]
    fn counts_modules_and_folders_against_the_limit() {
        // Two modules, and the folders `src` and `src/a`.
        let package = package("entries", &["a/b.lit", "init.lit", "lib.rs"]);
        let with = |entries| Disk {
            entries,
            ..Disk::default()
        };
        assert!(list(with(4), &package).is_ok());
        assert_eq!(
            list(with(3), &package),
            Err("it holds more modules and folders than the limit of 3".into())
        );
    }

    #[test]
    fn refuses_a_file_longer_than_the_limit() {
        let package = package("file-length", &["a.lit"]);
        let with = |file_len| Disk {
            file_len,
            ..Disk::default()
        };
        assert_eq!(read(with(5), &package, "a.lit"), Ok("a.lit".into()));
        assert_eq!(
            read(with(4), &package, "a.lit"),
            Err("the file is longer than the limit of 4 bytes".into())
        );
    }

    #[test]
    fn refuses_a_module_that_is_a_folder() {
        let package = package("module-folder", &["a.lit/b.txt"]);
        assert_eq!(list(Disk::default(), &package), Ok(vec!["a.lit".into()]));
        assert_eq!(
            read(Disk::default(), &package, "a.lit"),
            Err("it isn't a regular file".into())
        );
    }

    // Windows and macOS have no such names.
    #[cfg(target_os = "linux")]
    #[test]
    fn leaves_out_a_file_whose_name_is_not_utf8() {
        use std::ffi::OsStr;
        use std::fs;
        use std::os::unix::ffi::OsStrExt;

        let package = package("not-utf8", &["a.lit"]);
        let name = OsStr::from_bytes(b"b\xff.lit");
        fs::write(package.path("src").join(name), "").expect("the file can be written");
        assert_eq!(list(Disk::default(), &package), Ok(vec!["a.lit".into()]));
    }
}
