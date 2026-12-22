//! `lunite-package` lets a Rust crate hold Lunite modules, so that Cargo manages Lunite libraries
//! and crates.io publishes them (ADR-0081: Lunite packages are Rust crates, managed by Cargo). Such
//! a crate is called a script crate.
//!
//! It depends on nothing but the standard library, because Lunite uses no third-party code
//! (ADR-0002), and it is the one crate that every script crate depends on. It holds the type a
//! script crate exposes and the rules for names. The module graph that `require` follows lands in
//! M14.4, the states that use it in M14.5, and `lunite sync`, which writes a script crate's
//! package, in M14.6, so nothing loads a package yet. Lunite's [design document] for the crate says
//! why it is built this way.
//!
//! # The parts
//!
//! - What a script crate exposes: a [`Package`], which holds each [`Module`] of the crate and each
//!   [`Dependency`] on another script crate. Their constructors are `const`, so a crate exposes
//!   its package as a `static`.
//! - Names: [`module_name`] gives the name of the module that a file holds, and
//!   [`Package::check_names`] refuses the names of the standard libraries, with a [`NameError`]
//!   whose hint says how to rename the crate or the dependency.
//!
//! # Example
//!
//! ```
//! use lunite_package::{Module, Package, module_name};
//!
//! /// The Lunite modules of this crate.
//! pub static PACKAGE: Package = Package::new(
//!     "game",
//!     env!("CARGO_PKG_VERSION"),
//!     &[
//!         Module::exported("", b"return { title = 'Tiles' }"),
//!         Module::private("ai.planner", b"return {}"),
//!     ],
//!     &[],
//! );
//!
//! PACKAGE.check_names()?;
//! let planner = PACKAGE.modules()[1];
//! assert_eq!(module_name("ai/planner.lua").as_deref(), Some(planner.name()));
//! assert!(!planner.is_exported());
//! # Ok::<(), lunite_package::NameError>(())
//! ```
//!
//! # What a caller must know
//!
//! [`Package::new`] checks nothing, because a `static` calls it while the crate compiles. A package
//! written by hand can therefore hold any names, and [`Package::check_names`] checks only for those
//! of the standard libraries. No function of the crate panics.
//!
//! [design document]: https://github.com/jabbott-iii/Lunite/blob/main/docs/specs/package.md

mod names;
mod package;

pub use names::{NameError, module_name};
pub use package::{Dependency, Module, Package};
