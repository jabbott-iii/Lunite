//! The error of the crate, [`Error`], which reading a document returns with the byte where the
//! problem is.

use std::error;
use std::fmt;

/// Why a document was refused, with the offset of the byte where the problem is.
///
/// It gives no line, because most JSON that programs send each other is on one line.
///
/// # Examples
///
/// ```
/// use lunite_json::{ErrorKind, Expected, Limits, parse};
///
/// let error = parse(b"[1, 2,]", &Limits::default()).unwrap_err();
/// let expected = Expected::Value;
/// assert_eq!(error.kind(), &ErrorKind::Expected { expected, found: Some(']') });
/// assert_eq!(error.offset(), 6);
/// assert_eq!(error.to_string(), "byte 6: expected a value, found `]`");
/// ```
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Error {
    kind: ErrorKind,
    offset: usize,
}

impl Error {
    pub(crate) fn new(offset: usize, kind: ErrorKind) -> Self {
        Self { kind, offset }
    }

    /// What went wrong.
    #[must_use]
    pub fn kind(&self) -> &ErrorKind {
        &self.kind
    }

    /// The offset of the byte where the problem is, counted from 0. It is the document's length
    /// when the document ends too soon.
    #[must_use]
    pub fn offset(&self) -> usize {
        self.offset
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "byte {}: {}", self.offset, self.kind)
    }
}

impl error::Error for Error {}

/// What is wrong with a document.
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
    /// An array or an object nests deeper than the limit, as [`MAX_DEPTH`](crate::MAX_DEPTH)
    /// counts levels. The error is at the bracket or brace that opens the first level too deep.
    TooDeep {
        /// The limit: the smaller of [`Limits::depth`](crate::Limits::depth) and
        /// [`MAX_DEPTH`](crate::MAX_DEPTH).
        limit: u32,
    },
    /// The document isn't UTF-8. The error is at the first byte that isn't.
    NotUtf8,
    /// Something other than what the grammar allows comes next.
    Expected {
        /// What the grammar allows here.
        expected: Expected,
        /// What comes instead: a character, or `None` at the end of the document.
        found: Option<char>,
    },
    /// A string isn't closed before the document ends. The error is at its opening quote.
    UnterminatedString,
    /// A control character, such as a line break, is in a string without an escape.
    ControlCharacter {
        /// The character, from U+0000 to U+001F.
        character: char,
    },
    /// A backslash starts no escape that JSON defines, or a `\u` escape doesn't have four
    /// hexadecimal digits. The error is at the backslash.
    InvalidEscape,
    /// A `\u` escape gives one half of a surrogate pair (the two 16-bit units that stand for one
    /// character above U+FFFF) without the other, so it stands for no character. The error is at
    /// its backslash.
    UnpairedSurrogate,
    /// A number has a zero before its other digits, such as `01`. The error is at the zero.
    LeadingZero,
    /// A number is too large for an `f64`, such as `1e999`. The error is at its first byte.
    NumberOutOfRange,
    /// An object has the same key twice. The error is at the second one. An object's keys are
    /// compared once it closes, so any other mistake inside it is reported first.
    DuplicateKey {
        /// The key.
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
                write!(f, "arrays and objects nest past the depth limit of {limit}")
            }
            Self::NotUtf8 => f.write_str("the document isn't valid UTF-8"),
            Self::Expected { expected, found } => {
                let found = match found {
                    None => String::from("the end of the document"),
                    Some(character) if character.is_control() => {
                        format!("U+{:04X}", u32::from(*character))
                    }
                    Some(character) => format!("`{character}`"),
                };
                write!(f, "expected {expected}, found {found}")
            }
            Self::UnterminatedString => f.write_str("the string isn't closed"),
            Self::ControlCharacter { character } => write!(
                f,
                "the control character U+{:04X} must be escaped in a string",
                u32::from(*character)
            ),
            Self::InvalidEscape => f.write_str("the escape sequence isn't valid"),
            Self::UnpairedSurrogate => {
                f.write_str("the escape sequence is half of a surrogate pair")
            }
            Self::LeadingZero => f.write_str("a number can't have a leading zero"),
            Self::NumberOutOfRange => f.write_str("the number is too large for 64 bits"),
            Self::DuplicateKey { key } => write!(f, "the key {key:?} is in the object twice"),
        }
    }
}

/// What the grammar allows where an [`ErrorKind::Expected`] error is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Expected {
    /// A value.
    Value,
    /// An object's key, which is a string.
    Key,
    /// The `:` after a key.
    Colon,
    /// A `,` or the `]` that closes an array.
    CommaOrBracket,
    /// A `,` or the `}` that closes an object.
    CommaOrBrace,
    /// A digit of a number: the first of its integer part, its fraction, or its exponent.
    Digit,
    /// The end of the document, after its one value.
    End,
}

impl fmt::Display for Expected {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Value => "a value",
            Self::Key => "a key in double quotes",
            Self::Colon => "`:`",
            Self::CommaOrBracket => "`,` or `]`",
            Self::CommaOrBrace => "`,` or `}`",
            Self::Digit => "a digit",
            Self::End => "the end of the document",
        })
    }
}
