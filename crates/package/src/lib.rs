//! `lunite-package` lets a Rust crate hold Lunite modules, so that Cargo manages Lunite libraries
//! and crates.io publishes them (ADR-0081: Lunite packages are Rust crates, managed by Cargo). Such
//! a crate is called a script crate.
//!
//! It is the one crate that every script crate depends on, so it depends only on `lunite-json`,
//! which reads JSON and itself needs nothing but the standard library: Lunite uses no third-party
//! code (ADR-0002). It holds the type a script crate exposes, the rules for names, and the graph
//! that says which module each name in `require` means. The `lunite` crate, with which a Rust
//! program embeds Lunite, installs the graph in a state, whose `require` then follows it. The
//! command-line tool builds the same graph from what Cargo says about a project, and its
//! `lunite sync` writes a script crate's package. Lunite's [design document] for the crate says why
//! it is built this way.
//!
//! # The parts
//!
//! - What a script crate exposes: a [`Package`], which holds each [`Module`] of the crate and each
//!   [`Dependency`] on another script crate. Their constructors are `const`, so a crate exposes
//!   its package as a `static`.
//! - Names: [`module_name`] gives the name of the module that a file holds, and
//!   [`Package::check_names`] refuses the names of the standard libraries, with a [`NameError`]
//!   whose hint says how to rename the crate or the dependency.
//! - The graph: [`ModuleGraph::of`] makes a [`ModuleGraph`] of the packages a host uses and all
//!   they depend on, under [`Limits`], or returns a [`GraphError`]. [`ModuleGraph::resolve`] gives
//!   the [`ModuleRef`] that a name means to the scripts of one crate, a [`PackageId`], and
//!   [`ModuleGraph::resolve_outside`] the one it means to any other code, or a [`RequireError`]
//!   with the message a script sees and a hint. [`ModuleGraph::check_host_module`] refuses a
//!   module of the host's that would hide a crate, since `require` finds the host's modules first.
//! - The graph in the tools: [`ModuleGraph::from_metadata`] makes the same graph of the crates that
//!   `cargo metadata` lists, reading their files through [`Files`], or returns a [`MetadataError`].
//!   One that a crate's author can fix is a [`ManifestError`], with an `M` code, a hint, and the
//!   place in the crate's `Cargo.toml`. [`ModuleGraph::resolve_in_tests`] gives the module that a
//!   name means to the scripts of a crate's tests, which see its dev-dependencies too.
//! - The generated file: [`ModuleGraph::scripts_file`] gives the text of a crate's
//!   `src/scripts.rs`, the Rust file that defines its [`Package`], and [`scripts_file`] that of a
//!   new crate, which Cargo doesn't list yet. [`ModuleGraph::package_in`] finds a crate by its
//!   folder.
//!
//! # Example
//!
//! ```
//! use lunite_package::{Module, ModuleGraph, Package, module_name};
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
//! # fn main() -> Result<(), Box<dyn std::error::Error>> {
//! let graph = ModuleGraph::of(&[&PACKAGE])?;
//! let root = graph.resolve_outside("game")?;
//! assert_eq!(root.source(), b"return { title = 'Tiles' }");
//!
//! // Only the crate's own modules can require its private ones.
//! assert!(graph.resolve_outside("game.ai.planner").is_err());
//! let planner = graph.resolve(root.package(), "game.ai.planner")?;
//! assert_eq!(module_name("ai/planner.lit").as_deref(), Some(planner.name()));
//! # Ok(())
//! # }
//! ```
//!
//! # What a caller must know
//!
//! [`Package::new`] checks nothing, because a `static` calls it while the crate compiles. A package
//! written by hand can therefore break any rule for names, and [`ModuleGraph::of`] refuses it. A
//! package is told from others by its address, so it is a `static`, never a `const`. Making a graph
//! takes time and memory in proportion to its modules and dependencies, and to the JSON when it
//! comes from Cargo. No set of packages and no JSON makes a function of the crate panic.
//!
//! [design document]: https://github.com/jabbott-iii/Lunite/blob/main/docs/specs/package.md

mod error;
mod graph;
mod limits;
mod metadata;
mod names;
mod package;
mod scripts;

pub use error::{GraphError, RequireError};
pub use graph::{ModuleGraph, ModuleRef, PackageId};
pub use limits::Limits;
pub use metadata::{Files, ManifestError, ManifestErrorKind, MetadataError};
pub use names::{NameError, module_name};
pub use package::{Dependency, Module, Package};
pub use scripts::scripts_file;
