//! The errors of the crate: [`Error`], which reading a document returns with the place of the
//! problem, and [`EditError`], which an edit of a [`Document`](crate::Document) returns.

use std::error;
use std::fmt;

/// Why a document was refused, with the byte offset, line, and column where the problem starts.
///
/// Lines and columns count from 1, and a column counts bytes, as the rest of Lunaferra's tools
/// count them, so in `é = 1` the `=` is in column 4.
///
/// # Examples
///
/// ```
/// use lunaferra_toml::{ErrorKind, Limits, parse};
///
/// let error = parse(b"a = 1\na = 2\n", &Limits::default()).unwrap_err();
/// assert_eq!(error.kind(), &ErrorKind::DuplicateKey { key: "a".into() });
/// assert_eq!((error.offset(), error.line(), error.column()), (6, 2, 1));
/// assert_eq!(error.to_string(), "line 2, column 1: the key `a` is defined twice");
/// ```
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Error {
    kind: ErrorKind,
    offset: usize,
    line: usize,
    column: usize,
}

impl Error {
    /// Makes the error `kind` at `offset` in `source`, working out its line and column.
    pub(crate) fn new(source: &[u8], offset: usize, kind: ErrorKind) -> Self {
        let before = source.get(..offset).unwrap_or(source);
        let line_start = before
            .iter()
            .rposition(|&byte| byte == b'\n')
            .map_or(0, |newline| newline + 1);
        Self {
            kind,
            offset,
            line: 1 + before.iter().filter(|&&byte| byte == b'\n').count(),
            column: 1 + offset - line_start,
        }
    }

    /// What went wrong.
    #[must_use]
    pub fn kind(&self) -> &ErrorKind {
        &self.kind
    }

    /// The offset of the byte where the problem starts, counted from 0.
    #[must_use]
    pub fn offset(&self) -> usize {
        self.offset
    }

    /// The line where the problem starts, counted from 1.
    #[must_use]
    pub fn line(&self) -> usize {
        self.line
    }

    /// The column where the problem starts, counted from 1 in bytes.
    #[must_use]
    pub fn column(&self) -> usize {
        self.column
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "line {}, column {}: {}",
            self.line, self.column, self.kind
        )
    }
}

impl error::Error for Error {}

/// What is wrong with a document.
///
/// A `key` names the key or table at fault by its whole path from the root, each part written as
/// a bare key when it can be and quoted otherwise, such as `dependencies."my lib"`. A path through
/// an array of tables names the array, not the table in it.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum ErrorKind {
    /// The document is longer than the [`Limits::len`](crate::Limits::len) it was read under. The
    /// error is at the first byte past the limit.
    TooLong {
        /// The document's length, in bytes.
        len: usize,
        /// The limit.
        limit: usize,
    },
    /// An array or a table nests deeper than the limit, as [`MAX_DEPTH`](crate::MAX_DEPTH)
    /// counts levels. The error is at the key or the bracket that opens the first level too
    /// deep.
    TooDeep {
        /// The limit: the smaller of [`Limits::depth`](crate::Limits::depth) and
        /// [`MAX_DEPTH`](crate::MAX_DEPTH).
        limit: u32,
    },
    /// The document isn't UTF-8. The error is at the first byte that isn't.
    NotUtf8,
    /// A control character other than a tab is in a string or a comment. Between tokens, one is
    /// an [`ErrorKind::Expected`] error.
    ControlCharacter {
        /// The character, from U+0000 to U+001F, or U+007F.
        character: char,
    },
    /// Something other than what the grammar allows comes next.
    Expected {
        /// What the grammar allows here.
        expected: Expected,
        /// What comes instead: a character, or `None` at the end of the document.
        found: Option<char>,
    },
    /// A string isn't closed before the end of its line, or, for a multi-line string, before the
    /// end of the document. The error is at its opening quote.
    UnterminatedString,
    /// A backslash in a basic string starts no escape TOML defines, or a `\u` or `\U` escape
    /// doesn't give four or eight hexadecimal digits of a Unicode scalar value.
    InvalidEscape,
    /// A decimal number's integer part has a leading zero, such as `01` or `-00.5`.
    LeadingZero,
    /// An integer is outside the range of a 64-bit signed integer.
    IntegerOutOfRange,
    /// A number is malformed in another way: an underscore not between two digits, a fraction or
    /// an exponent with no digits, a sign before a hexadecimal, octal, or binary integer, or a
    /// character no number may hold.
    InvalidNumber,
    /// A date or a time is malformed, or names a day, an hour, a minute, a second, or an offset
    /// that doesn't exist, such as `2023-02-29` or `24:00:00`.
    InvalidDatetime,
    /// A key is given a value twice. The error is at the second key.
    DuplicateKey {
        /// The key's path.
        key: String,
    },
    /// A table is defined twice: by a second header, by a header after dotted keys defined it,
    /// or by dotted keys after a header defined it. The error is at the key of the second
    /// definition.
    DuplicateTable {
        /// The table's path.
        key: String,
    },
    /// A header or a dotted key treats a key as a table, but it holds another value, or an array
    /// of tables where a header names it as one table.
    NotATable {
        /// The key's path.
        key: String,
    },
    /// An array-of-tables header names a key that holds a table or a value other than an array
    /// of tables.
    NotAnArrayOfTables {
        /// The key's path.
        key: String,
    },
    /// A header or a dotted key adds to an inline table or an array after it was closed.
    InlineValueExtended {
        /// The key's path.
        key: String,
    },
}

impl fmt::Display for ErrorKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::TooLong { len, limit } => {
                write!(
                    f,
                    "the document is {len} bytes, more than the limit of {limit}"
                )
            }
            Self::TooDeep { limit } => {
                write!(f, "arrays and tables nest past the depth limit of {limit}")
            }
            Self::NotUtf8 => f.write_str("the document isn't valid UTF-8"),
            Self::ControlCharacter { character } => write!(
                f,
                "the control character U+{:04X} isn't allowed here",
                u32::from(*character)
            ),
            Self::Expected { expected, found } => {
                let found = match found {
                    None => String::from("the end of the document"),
                    Some('\n') => String::from("the end of the line"),
                    Some(character) if character.is_control() => {
                        format!("U+{:04X}", u32::from(*character))
                    }
                    Some(character) => format!("`{character}`"),
                };
                write!(f, "expected {expected}, found {found}")
            }
            Self::UnterminatedString => f.write_str("the string isn't closed"),
            Self::InvalidEscape => f.write_str("the escape sequence isn't valid"),
            Self::LeadingZero => f.write_str("a decimal number can't have a leading zero"),
            Self::IntegerOutOfRange => f.write_str("the integer doesn't fit in 64 bits"),
            Self::InvalidNumber => f.write_str("the number isn't valid"),
            Self::InvalidDatetime => f.write_str("the date or time isn't valid"),
            Self::DuplicateKey { key } => write!(f, "the key `{key}` is defined twice"),
            Self::DuplicateTable { key } => write!(f, "the table `{key}` is defined twice"),
            Self::NotATable { key } => write!(f, "`{key}` isn't a table"),
            Self::NotAnArrayOfTables { key } => write!(f, "`{key}` isn't an array of tables"),
            Self::InlineValueExtended { key } => {
                write!(f, "`{key}` was written inline and can't be added to")
            }
        }
    }
}

/// What the grammar allows where an [`ErrorKind::Expected`] error is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Expected {
    /// A key: a bare key, or a basic or literal string.
    Key,
    /// The `=` after a key.
    Equals,
    /// A value.
    Value,
    /// The end of the line, after a key and its value or a header, with only a comment between.
    LineEnd,
    /// The `]` that closes a table header.
    Bracket,
    /// The `]]` that closes an array-of-tables header.
    DoubleBracket,
    /// A `,` or the `]` that closes an array.
    CommaOrBracket,
    /// A `,` or the `}` that closes an inline table.
    CommaOrBrace,
}

impl fmt::Display for Expected {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Key => "a key",
            Self::Equals => "`=`",
            Self::Value => "a value",
            Self::LineEnd => "the end of the line",
            Self::Bracket => "`]`",
            Self::DoubleBracket => "`]]`",
            Self::CommaOrBracket => "`,` or `]`",
            Self::CommaOrBrace => "`,` or `}`",
        })
    }
}

/// Why an edit of a [`Document`](crate::Document) failed. A failed edit leaves the document as it
/// was.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum EditError {
    /// The path names no key, because it is empty.
    EmptyPath,
    /// A key on the path holds a value that isn't a table, such as an integer or an array.
    NotATable {
        /// The path up to that key.
        key: String,
    },
    /// The key holds a table written as a header, or made by dotted keys or headers, so it has no
    /// value to replace. Remove it first.
    NotAValue {
        /// The key's path.
        key: String,
    },
    /// The edited document doesn't parse under the document's limits, because it is too long or
    /// nests too deep.
    Parse(Error),
}

impl fmt::Display for EditError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::EmptyPath => f.write_str("the path is empty"),
            Self::NotATable { key } => write!(f, "`{key}` isn't a table"),
            Self::NotAValue { key } => write!(f, "`{key}` is a table, not a value"),
            Self::Parse(_) => f.write_str("the edited document isn't valid"),
        }
    }
}

impl error::Error for EditError {
    fn source(&self) -> Option<&(dyn error::Error + 'static)> {
        match self {
            Self::Parse(error) => Some(error),
            Self::EmptyPath | Self::NotATable { .. } | Self::NotAValue { .. } => None,
        }
    }
}
