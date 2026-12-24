//! The limits that keep reading a document bounded: [`Limits`], which a caller sets, and
//! [`MAX_DEPTH`], which no caller can raise.

/// The most levels of nesting any document may have. [`Limits::depth`] can lower it, but no
/// caller can raise it, because the parser calls itself for each array and object it opens, and too
/// deep a call stack would end the process instead of returning an error.
///
/// Each array and each object is one level, so `1` has none, `[1]` one, and `[{"a": 1}]` two.
pub const MAX_DEPTH: u32 = 128;

/// The limits a caller sets on the documents it reads: the length of the longest one, and how
/// deep its arrays and objects may nest.
///
/// [`Limits::default`] gives 64 MB and [`MAX_DEPTH`] levels. A document past either limit is an
/// error, never a stack overflow or an allocation the caller didn't allow: reading one takes
/// memory in proportion to its length.
///
/// # Examples
///
/// ```
/// use lunite_json::{ErrorKind, Limits, parse};
///
/// let mut limits = Limits::default();
/// limits.depth = 1;
/// assert!(parse(b"[1]", &limits).is_ok());
/// let error = parse(b"[[1]]", &limits).unwrap_err();
/// assert_eq!((error.kind(), error.offset()), (&ErrorKind::TooDeep { limit: 1 }, 1));
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub struct Limits {
    /// The length of the longest document, in bytes. A longer one is refused before it is read.
    ///
    /// The value of a document can take much more memory than its text: up to 28 bytes for each
    /// byte, in the shapes measured on x86-64 Linux, or about 1.8 GB at the default limit. A caller
    /// that can't afford that sets a lower one.
    pub len: usize,
    /// The most levels of nesting, counted as [`MAX_DEPTH`] describes. Above [`MAX_DEPTH`], it is
    /// [`MAX_DEPTH`].
    pub depth: u32,
}

impl Default for Limits {
    /// Returns a length of 64 MB, 67,108,864 bytes, and a depth of [`MAX_DEPTH`] levels.
    fn default() -> Self {
        Self {
            len: 64 * 1024 * 1024,
            depth: MAX_DEPTH,
        }
    }
}
