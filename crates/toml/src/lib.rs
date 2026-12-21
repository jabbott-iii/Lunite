//! `lunaferra-toml` reads, edits, and writes [TOML 1.0.0](https://toml.io/en/v1.0.0), the format
//! of Lunaferra's package manifest `Lunaferra.toml`, its lock file `Lunaferra.lock`, and the
//! `config.toml` files of its package commands, as Cargo uses TOML for `Cargo.toml`.
//!
//! It depends on nothing but the standard library, because Lunaferra uses no third-party code
//! (ADR-0002). `lunaferra-package` will read and write the package files with it, from M14.1, and
//! the fuzzer's `toml` target feeds it hostile input. Lunaferra's [design document] for the crate
//! says why it is built this way.
//!
//! # The parts
//!
//! - Reading: [`parse`] reads a document into a [`Table`] under [`Limits`], or returns an
//!   [`Error`] that says what is wrong, as an [`ErrorKind`], and where, by line and column.
//! - Values: [`Toml`] is a value, [`Item`] a value with the span it came from, and [`Table`] a
//!   table that keeps its keys in order. Dates and times are [`Datetime`], [`Date`], [`Time`], and
//!   [`Offset`].
//! - Editing: [`Document`] keeps a document's text, and its edits, [`Document::set`] and
//!   [`Document::remove`], change only the bytes they must, or fail with an [`EditError`].
//! - Writing: [`write`](fn@write) writes a [`Table`] in one fixed layout, the same on every
//!   platform.
//!
//! # Example
//!
//! ```
//! use lunaferra_toml::{Document, Limits, Toml, parse, write};
//!
//! let source = b"# The game's manifest\n[package]\nname = 'game'\nversion = \"0.3.1\"\n";
//! let table = parse(source, &Limits::default())?;
//! let package = table.get("package").and_then(|item| item.value.as_table());
//! let version = package.and_then(|package| package.get("version"));
//! // The span points at the value, so a message can show where it is.
//! assert_eq!(version.map(|item| item.span.clone()), Some(56..63));
//!
//! // A document keeps the comment and the quotes as they are.
//! let mut document = Document::parse(source, &Limits::default())?;
//! document.set(&["package", "version"], "0.4.0")?;
//! assert_eq!(
//!     document.as_str(),
//!     "# The game's manifest\n[package]\nname = 'game'\nversion = \"0.4.0\"\n"
//! );
//!
//! // The writer lays out a table its own way.
//! assert_eq!(write(document.table()), "[package]\nname = \"game\"\nversion = \"0.4.0\"\n");
//! # Ok::<(), Box<dyn std::error::Error>>(())
//! ```
//!
//! # Limits
//!
//! Package files come from other people, so the parser bounds what it reads: a document longer
//! than [`Limits::len`], 1 MiB by default, is refused before it is read, and arrays and tables
//! nested deeper than [`Limits::depth`], at most [`MAX_DEPTH`], are an error rather than a stack
//! overflow. Reading a document takes time and memory in proportion to its length, and no input
//! makes any function of the crate panic.
//!
//! [design document]: https://github.com/jabbott-iii/Lunaferra/blob/main/docs/specs/toml.md

mod datetime;
mod document;
mod error;
mod limits;
mod parser;
mod value;
mod writer;

pub use datetime::{Date, Datetime, Offset, Time};
pub use document::Document;
pub use error::{EditError, Error, ErrorKind, Expected};
pub use limits::{Limits, MAX_DEPTH};
pub use parser::parse;
pub use value::{Item, Iter, Table, Toml};
pub use writer::write;
