//! Translates the dense syntax of `docs/specs/dense.md` to today's Lunite, so that M6.3 can
//! test it on AI models before the parser changes. M7.5 deletes this package.
//!
//! The translated script needs `library.lit`, which holds the maps, the types, and the functions
//! that today's Lunite lacks. The script starts by taking that file's table of globals as its own,
//! because no script changes the standard library. `README.md` says how to run one.

mod ast;
mod emit;
mod error;
mod parse;
mod scope;
mod token;

pub use emit::LIBRARY_NAMES;
pub use error::Error;

/// How a script spells the grammar: the syntax itself, or one of the variants that M6.3 tests.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Spelling {
    /// Bodies in braces, with or without the optional spaces.
    #[default]
    Braces,
    /// Bodies that a `:` starts and indentation holds.
    Indented,
    /// Symbols in place of the most common words.
    Symbols,
}

/// Translates a script to today's Lunite, with each statement on the line it had.
///
/// # Errors
///
/// Returns the first mistake that the grammar or the strict checks find.
pub fn translate(source: &str, spelling: Spelling) -> Result<String, Error> {
    let tokens = token::read(source, spelling)?;
    let script = parse::script(tokens, spelling)?;
    emit::script(&script)
}
