//! The limits that keep reading a document bounded: [`Limits`], which a caller sets, and
//! [`MAX_DEPTH`], which no caller can raise.
//!
//! They are a module of their own because [`parse`](crate::parse) and
//! [`Document`](crate::Document) both read them, and the package crate sets them from its own
//! limits.

/// The most levels of nesting any document may have. [`Limits::depth`] can lower it, but no
/// caller can raise it, because the parser calls itself for each array and inline table it
/// opens, and too deep a call stack would end the process instead of returning an error.
///
/// The root table is level 0, and each table or array inside another value is one level deeper,
/// so `a = [[1]]` reaches level 2 and `[a.b]` level 2. A table that a dotted key or a header
/// creates counts as well as one written inline, and each table of an array of tables is one level
/// below its array.
pub const MAX_DEPTH: u32 = 128;

/// The limits a caller sets on the documents it reads: the length of the longest one, and how
/// deep its arrays and tables may nest.
///
/// [`Limits::default`] gives 1 MiB and [`MAX_DEPTH`] levels. A document past either limit is an
/// error, never a stack overflow or an allocation the caller didn't allow: reading one takes
/// memory in proportion to its length.
///
/// # Examples
///
/// ```
/// use lunaferra_toml::{ErrorKind, Limits, parse};
///
/// let mut limits = Limits::default();
/// limits.depth = 1;
/// assert!(parse(b"a = [1]", &limits).is_ok());
/// let error = parse(b"a = [[1]]", &limits).unwrap_err();
/// assert_eq!(error.kind(), &ErrorKind::TooDeep { limit: 1 });
/// assert_eq!((error.line(), error.column()), (1, 6));
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub struct Limits {
    /// The length of the longest document, in bytes. A longer one is refused before it is read.
    pub len: usize,
    /// The most levels of nesting, counted as [`MAX_DEPTH`] describes. Above [`MAX_DEPTH`], it is
    /// [`MAX_DEPTH`].
    pub depth: u32,
}

impl Default for Limits {
    /// Returns a length of 1 MiB, 1,048,576 bytes, and a depth of [`MAX_DEPTH`] levels.
    fn default() -> Self {
        Self {
            len: 1024 * 1024,
            depth: MAX_DEPTH,
        }
    }
}
