//! `lunite-fixture` is the script crate that the browser test harness runs: a Rust crate that also
//! holds Lunite modules (ADR-0081: packages are Rust crates).
//!
//! `lunite-webtest`, the harness's WebAssembly module, depends on it as any host depends on a
//! script crate, so Cargo compiles the crate's modules into the host, and a script there requires
//! them in a browser, which has no file system. The [quality document] describes the harness.
//!
//! [`PACKAGE`] holds the crate's modules:
//!
//! - `lunite_fixture`, the root module, whose function `greeting` greets a name;
//! - `lunite_fixture.shout`, which it exports, and which uses the root module;
//! - `lunite_fixture.words`, which only the crate's own modules can require.
//!
//! `lunite sync` writes `src/scripts.rs`, and a test of `lunite-cli` checks that it is up to date.
//!
//! [quality document]: https://github.com/jabbott-iii/Lunite/blob/main/docs/04-quality.md#lunite-webtest

mod scripts;

pub use scripts::PACKAGE;
