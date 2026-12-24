//! `lunite-json` reads and writes JSON, as [RFC 8259](https://www.rfc-editor.org/rfc/rfc8259)
//! defines it.
//!
//! It depends on nothing but the standard library, because Lunite uses no third-party code
//! (ADR-0002). `lunite-package` reads the output of `cargo metadata` with it, and the command line
//! will write its errors with it, from M15.5. It will also frame the messages of the Language
//! Server Protocol and the Debug Adapter Protocol, from M9.1. Lunite's [design document] for the
//! crate says why it is built this way.
//!
//! # The parts
//!
//! - Values: [`Json`] is a value of any kind. An object keeps its keys in order, and [`Json::get`]
//!   finds the value of one.
//! - Reading: [`parse`] reads a document under [`Limits`], or returns an [`Error`] that says what
//!   is wrong, as an [`ErrorKind`], and at which byte.
//! - Writing: [`write`](fn@write) writes a value on one line, the same on every platform.
//!
//! # Example
//!
//! ```
//! use lunite_json::{Json, Limits, parse, write};
//!
//! let value = parse(br#"{ "line": 3, "hint": null }"#, &Limits::default())?;
//! assert_eq!(
//!     value,
//!     Json::Object(vec![
//!         ("line".to_owned(), Json::Number(3.0)),
//!         ("hint".to_owned(), Json::Null),
//!     ])
//! );
//! assert_eq!(write(&value), r#"{"line":3,"hint":null}"#);
//! # Ok::<(), lunite_json::Error>(())
//! ```
//!
//! # Limits
//!
//! The documents it reads come from other programs, so the parser bounds what it reads: a document
//! longer than [`Limits::len`], 64 MB by default, is refused before it is read, and arrays and
//! objects nested deeper than [`Limits::depth`], at most [`MAX_DEPTH`], are an error rather than a
//! stack overflow. Reading a document takes time and memory in proportion to its length, and no
//! input makes [`parse`] panic.
//!
//! [design document]: https://github.com/jabbott-iii/Lunite/blob/main/docs/specs/json.md

mod error;
mod limits;
mod parser;
mod value;
mod writer;

pub use error::{Error, ErrorKind, Expected};
pub use limits::{Limits, MAX_DEPTH};
pub use parser::parse;
pub use value::Json;
pub use writer::write;
