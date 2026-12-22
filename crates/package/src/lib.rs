//! `lunite-package` will let a Rust crate hold Lunite modules, so that Cargo manages Lunite
//! libraries and crates.io publishes them: it will hold the type with which such a crate exposes its
//! modules, and build the module graph that `require` follows, as the [package spec] describes.
//!
//! The crate holds no code yet. Task M14.1 of the [roadmap], which builds the type, starts it.
//!
//! [package spec]: https://github.com/jabbott-iii/Lunite/blob/main/docs/specs/package.md
//! [roadmap]: https://github.com/jabbott-iii/Lunite/blob/main/docs/roadmap.md
