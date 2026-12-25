//! Runs `lunite primer`, which prints one page for a reader who knows Lua or Python, a coding
//! agent included: what differs from Lua, then what differs from Python, with the exact output or
//! error of each example. The page is `pages/primer.md`, which this module builds into the binary,
//! so that it needs no network and matches the version that prints it (ADR-0085).

use std::io::{self, Write};

use crate::Report;

/// The page, as the terminal shows it: its Markdown.
const PAGE: &str = include_str!("../pages/primer.md");

/// Writes the page to `out`.
///
/// # Errors
///
/// Returns the error of a write to `out` that fails.
pub(crate) fn run(out: &mut impl Write) -> io::Result<Report> {
    out.write_all(PAGE.as_bytes()).map(|()| Report::success())
}
