//! `cargo xtask apps`: builds the program that runs the website's web apps inside its front page, as
//! a WebAssembly module, and puts it at [`PLACE`], where `site/live.js` loads it. The
//! [quality document] says how the page and the module work together.
//!
//! Git ignores the module: `.github/workflows/pages.yml` runs this task each time it publishes the
//! site. Without the module, the page shows a picture of each app.
//!
//! [quality document]: https://github.com/jabbott-iii/Lunite/blob/main/docs/04-quality.md#the-website

use std::env;
use std::ffi::OsString;

use crate::cargo::{self, Module, Workspace};
use crate::error::Error;
use crate::record::save;

/// Where the website keeps the module, from the workspace's root.
const PLACE: &str = "site/apps/lunite.wasm";

/// Builds the module, and puts it in the website of the workspace that holds the current folder. It
/// returns the report: a line that says whether the file is new, changed, or unchanged, and how
/// large it is.
///
/// It runs Cargo from `CARGO`, which Cargo sets when it runs `xtask`, or finds `cargo` on the
/// `PATH`.
///
/// # Errors
///
/// Returns an error when the workspace can't be located, the errors of [`cargo::web_module`], and
/// [`Error::Save`] when the file can't be saved.
pub(crate) fn run() -> Result<String, Error> {
    let cargo = env::var_os("CARGO").unwrap_or_else(|| OsString::from("cargo"));
    let path = Workspace::locate(&cargo)?.root.join(PLACE);
    let module = cargo::web_module(&cargo, Module::Apps)?;
    let change = save(&path, &module).map_err(|source| Error::Save { path, source })?;
    Ok(format!("{PLACE}: {change}, {} bytes\n", module.len()))
}
