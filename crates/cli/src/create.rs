//! `lunite new <path>` and `lunite init`: make a script crate, a Rust crate that also holds Lunite
//! modules, as the [package spec] describes its layout. [`new`] makes one in a new folder, and
//! [`init`] makes the current folder one, without changing a file that is there, except for the
//! two entries it adds to a `Cargo.toml`.
//!
//! Neither runs Cargo, so both work with no network. Both write `Cargo.toml` last, so a failure
//! leaves no crate that is half made.
//!
//! [package spec]: https://github.com/jabbott-iii/Lunite/blob/main/docs/specs/package.md#script-crates-and-modules

use std::ffi::OsStr;
use std::fs::{self, File};
use std::io::{self, Write};
use std::path::Path;

use lunite_package::{Files, GraphError, scripts_file};
use lunite_toml::{Document, EditError, Limits, Toml};

use crate::args::CargoOptions;
use crate::project::disk::{Disk, MAX_FILE_LEN};
use crate::project::{manifest, say, shown, unreadable, write_file, write_scripts};
use crate::{Report, parse};

/// The version of `lunite-package` that a new crate depends on, which is this version of Lunite's.
const VERSION: &str = env!("CARGO_PKG_VERSION");

/// The Rust library of a crate, unless its `Cargo.toml` names another file.
const LIBRARY: &str = "src/lib.rs";

/// The line of a crate's library that names the file `lunite sync` writes.
const MODULE: &str = "mod scripts;";

/// The lines of a crate's library that expose its modules to the hosts and crates that use it.
const EXPOSE: &str = "mod scripts;\n\npub use scripts::PACKAGE;\n";

/// The crate's program in the template. Its variable has a fixed name, because one named after a
/// crate called `print` would hide the function.
const MAIN: &str = r#"-- The crate's program, which `lunite run` runs.

local greeting = require("LIBRARY").greeting

print(greeting("world"))
"#;

/// The crate's root module in the template.
const INIT: &str = r#"-- The crate's root module, which `require("LIBRARY")` returns.

local function greeting(name)
  return f"Hello, {name}!"
end

return { greeting = greeting }
"#;

/// What a folder without a `Cargo.toml` needs so that its name can be its crate's.
const FOLDER_NAME: &str = "a new crate takes its folder's name, which must be ASCII letters, \
                           digits, `_`, and `-`, start with a letter or `_`, and not be the name \
                           of a standard library";

/// What a crate with a `Cargo.toml` can do about a name that no script crate can have.
const LIBRARY_NAME: &str =
    "give the crate's library another name, with `name` under `[lib]` in its `Cargo.toml`";

/// Creates a script crate in the folder `path`, which must not exist, relative to `from`, the
/// current folder, and says so on `out`. The crate takes the folder's name.
///
/// # Errors
///
/// Returns the error of a write to `out` that fails.
pub(crate) fn new(path: &Path, from: &Path, out: &mut impl Write) -> io::Result<Report> {
    let folder = from.join(path);
    // A path such as `missing/..` names no new folder, and Windows, which drops both parts before it
    // looks, finds one there. So `make` refuses it on every system, for the name it doesn't give.
    let exists = folder.file_name().is_some() && fs::symlink_metadata(&folder).is_ok();
    let made = if exists {
        Err(Report::refused(
            format!("'{}' exists already", path.display()),
            Some("run `lunite init` in a folder to make it a script crate"),
        ))
    } else {
        make(&folder, from).map(|made| {
            format!(
                "created the script crate `{}`; `lunite run` in '{}' runs its program\n",
                made.library,
                path.display()
            )
        })
    };
    say(made, out)
}

/// Makes `from`, the current folder, a script crate, and says so on `out`. A folder without a
/// `Cargo.toml` becomes a crate as [`new`] makes one, around the files that are there.
///
/// # Errors
///
/// Returns the error of a write to `out` that fails.
pub(crate) fn init(from: &Path, out: &mut impl Write) -> io::Result<Report> {
    let path = from.join(manifest::FILE);
    let made = if fs::symlink_metadata(&path).is_ok() {
        adopt(from, &path)
    } else {
        make(from, from)
    };
    let text = made.map(|Made { library, note }| {
        format!("the current folder is now the script crate `{library}`\n{note}")
    });
    say(text, out)
}

/// A folder that became a script crate.
struct Made {
    /// The name of its Rust library, which is its name in `require`.
    library: String,
    /// What is left for the user to do, as whole lines, or nothing.
    note: String,
}

/// Makes a crate in `folder`, which has no `Cargo.toml` and may not exist, for a person in `from`.
fn make(folder: &Path, from: &Path) -> Result<Made, Report> {
    // Cargo refuses a package's name that starts with `-`, which the library's name, with `_` in
    // its place, would hide. A path such as `a/..` has no name at its end.
    let name = folder.file_name().and_then(OsStr::to_str);
    let Some(package) = name.filter(|name| !name.starts_with('-')) else {
        return Err(Report::refused(
            format!("'{}' gives a crate no name", folder.display()),
            Some(FOLDER_NAME),
        ));
    };
    let library = package.replace('-', "_");
    let text = format!(
        "\
[package]
name = \"{package}\"
version = \"0.1.0\"
edition = \"2024\"

# `exports` names the modules that other crates can require besides `src/init.lit`, such as
# \"rules\" for `src/rules.lit`.
[package.metadata.lunite]
exports = []

[dependencies]
lunite-package = \"{VERSION}\"
"
    );
    Sources::plan(folder, &library, FOLDER_NAME, from)?
        .write(&library, LIBRARY, from)
        .and_then(|note| {
            create(&folder.join(manifest::FILE), &text, from).map(|()| Made { library, note })
        })
}

/// Makes the crate of `path`, the `Cargo.toml` in `from`, the current folder, a script crate: adds
/// `[package.metadata.lunite]` and the dependency on `lunite-package` to the file, and leaves every
/// other byte of it as it is.
fn adopt(from: &Path, path: &Path) -> Result<Made, Report> {
    let source =
        manifest::read(path).map_err(|error| unreadable(Path::new(manifest::FILE), &error))?;
    let mut document = Document::parse(&source, &Limits::default()).map_err(|error| {
        Report::refused(
            format!("cannot edit 'Cargo.toml': {error}"),
            Some(
                "add `exports = []` under `[package.metadata.lunite]`, and `lunite-package` under \
                 `[dependencies]`, by hand, and then run `lunite sync`",
            ),
        )
    })?;
    let text = |keys: &[&str]| {
        manifest::value_at(document.table(), keys)
            .and_then(Toml::as_str)
            .map(str::to_owned)
    };
    let Some(package) = text(&["package", "name"]) else {
        return Err(Report::refused(
            "'Cargo.toml' names no package",
            Some("run `lunite init` in the folder of one package, not of a workspace of them"),
        ));
    };
    let library = text(&["lib", "name"]).unwrap_or_else(|| package.replace('-', "_"));
    let root = text(&["lib", "path"]).unwrap_or_else(|| LIBRARY.into());
    if manifest::value_at(document.table(), &manifest::SCRIPTS).is_some() {
        return Err(Report::refused(
            "the current folder is a script crate already",
            Some("`lunite sync` brings its 'src/scripts.rs' up to date"),
        ));
    }
    add_keys(&mut document)
        .map_err(|error| Report::refused(format!("cannot edit 'Cargo.toml': {error}"), None))?;
    Sources::plan(from, &library, LIBRARY_NAME, from)?
        .write(&library, &root, from)
        .and_then(|note| {
            write_file(path, from, fs::write(path, document.as_str()))
                .map(|()| Made { library, note })
        })
}

/// Adds to `document`, a `Cargo.toml`, the table that makes its crate a script crate, and the
/// dependency that its Rust library needs, unless the file has it.
fn add_keys(document: &mut Document) -> Result<(), EditError> {
    let dependency = ["dependencies", "lunite-package"];
    let is_there = manifest::value_at(document.table(), &dependency).is_some();
    let [package, metadata, lunite] = manifest::SCRIPTS;
    document
        .set(
            &[package, metadata, lunite, "exports"],
            Toml::Array(Vec::new()),
        )
        .and_then(|()| {
            if is_there {
                Ok(())
            } else {
                document.set(&dependency, VERSION)
            }
        })
}

/// The files that a new script crate needs under its folder, which [`Sources::plan`] works out
/// before [`Sources::write`] changes anything.
struct Sources<'a> {
    /// The crate's folder.
    folder: &'a Path,
    /// The Lunite files of the template, by their paths under `src/`, or none for a crate that
    /// holds a Lunite file already.
    template: Vec<(&'static str, String)>,
    /// What `src/scripts.rs` must hold.
    scripts: String,
}

impl<'a> Sources<'a> {
    /// Works out the files of the crate in `folder`, whose library is named `library`. `rename`
    /// says how to change a name that no script crate can have.
    ///
    /// The template goes only in a crate without a module and without a program. The crate's
    /// dependencies on other script crates aren't in `scripts`, because only Cargo can say which
    /// ones are script crates: the next `lunite run` or `sync` adds them.
    fn plan(folder: &'a Path, library: &str, rename: &str, from: &Path) -> Result<Self, Report> {
        let src = folder.join("src");
        let mut modules = if src.exists() {
            Disk::default()
                .list(folder)
                .map_err(|error| unreadable(&shown(from, &src), &error))?
        } else {
            Vec::new()
        };
        let template = if modules.is_empty() && !src.join("main.lit").exists() {
            modules.push("init.lit".into());
            let fill = |text: &str| text.replace("LIBRARY", library);
            vec![("init.lit", fill(INIT)), ("main.lit", fill(MAIN))]
        } else {
            Vec::new()
        };
        let scripts = scripts_file(library, &modules).map_err(|error| {
            let is_name = matches!(
                error,
                GraphError::Name(_) | GraphError::InvalidCrateName { .. }
            );
            Report::refused(&error, is_name.then_some(rename))
        })?;
        Ok(Self {
            folder,
            template,
            scripts,
        })
    }

    /// Writes the files, with a Rust library that exposes the modules of `library` when the crate
    /// has none at `root`, the path that its `Cargo.toml` gives. It returns what is left for the
    /// user to do, as whole lines.
    ///
    /// `src/scripts.rs` comes first, because the one that is there may be a file that Lunite
    /// didn't write, which stops the rest.
    fn write(&self, library: &str, root: &str, from: &Path) -> Result<String, Report> {
        let src = self.folder.join("src");
        write_file(&src, from, fs::create_dir_all(&src))
            .and_then(|()| write_scripts(self.folder, &self.scripts, from, CargoOptions::default()))
            .and_then(|_| {
                self.template
                    .iter()
                    .try_for_each(|(name, text)| create(&src.join(name), text, from))
            })
            .and_then(|()| self.expose(library, root, from))
    }

    /// Creates the Rust library `src/lib.rs` when it is the crate's and is missing. It never
    /// changes one that is there, so it returns the lines that the library lacks.
    fn expose(&self, library: &str, root: &str, from: &Path) -> Result<String, Report> {
        let path = self.folder.join(root);
        if root == LIBRARY && fs::symlink_metadata(&path).is_err() {
            let text = format!(
                "\
//! The Lunite modules of the crate `{library}`.

{EXPOSE}"
            );
            return create(&path, &text, from).map(|()| String::new());
        }
        let held = parse::read(&path, MAX_FILE_LEN).unwrap_or_default();
        Ok(if String::from_utf8_lossy(&held).contains(MODULE) {
            String::new()
        } else {
            format!("add these lines to '{root}', so that other crates can use it:\n\n{EXPOSE}")
        })
    }
}

/// Writes `text` to a new file at `path`. It never follows a symbolic link there or changes a file
/// that another program made in the meantime.
fn create(path: &Path, text: &str, from: &Path) -> Result<(), Report> {
    let written = File::create_new(path).and_then(|mut file| file.write_all(text.as_bytes()));
    write_file(path, from, written)
}
