//! The one error of the translator: a mistake in a script.

use std::fmt;

/// The message for nesting past the limits.
pub(crate) const TOO_DEEP: &str = "the script nests too deeply";

/// A mistake in a script, with its line and, for a common one, what to write instead.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Error {
    /// The line of the mistake, from 1.
    pub line: u32,
    /// What is wrong.
    pub message: String,
    /// What to write instead.
    pub hint: Option<&'static str>,
}

impl Error {
    pub(crate) fn new(line: u32, message: impl Into<String>) -> Self {
        Self {
            line,
            message: message.into(),
            hint: None,
        }
    }

    pub(crate) fn hint(mut self, hint: &'static str) -> Self {
        self.hint = Some(hint);
        self
    }

    /// Adds what `{` means in a string to a mistake in a field, because a `{` that was meant as
    /// text starts a field too. A mistake that has a hint keeps it.
    pub(crate) fn in_field(self) -> Self {
        match self.hint {
            None if self.message != TOO_DEEP => {
                self.hint("a `{` in a string starts a field: write a brace of the text as `\\{`")
            }
            _ => self,
        }
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.line, self.message)?;
        match self.hint {
            Some(hint) => write!(f, "\n  = hint: {hint}"),
            None => Ok(()),
        }
    }
}

impl std::error::Error for Error {}
