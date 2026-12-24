//! The names that a Python programmer expects to be defined, such as `len`, and what Lunite has in
//! place of each: [`PythonName`] (ADR-0083: Python's names get a hint of their own, beside a
//! message that doesn't change). A module of its own because the parser never reads it: these are
//! ordinary names, so only a tool that has found one undefined looks it up. It is in this crate so
//! that both the VM, for its runtime errors, and the compiler, which doesn't depend on the VM, can
//! read it.

/// A name that Python defines and Lunite doesn't, for which the closest name that Lunite defines
/// would mislead: `len` is two edits from `set`.
///
/// These are ordinary names in Lunite, which a script may define, so look one up only once it is
/// known to be undefined.
///
/// # Examples
///
/// ```
/// use lunite_syntax::PythonName;
///
/// let name = PythonName::from_name("len");
/// assert_eq!(name, Some(PythonName::Len));
/// assert_eq!(name.map(PythonName::hint), Some("use `#x` for the length of `x`"));
/// assert_eq!(PythonName::from_name("print"), None);
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum PythonName {
    /// `True`, for `true`.
    True,
    /// `False`, for `false`.
    False,
    /// `None`, for `nil`.
    None,
    /// `len`, for the operator `#`.
    Len,
    /// `str`, for `tostring`.
    Str,
    /// `range`, for a numeric `for` loop.
    Range,
}

impl PythonName {
    /// Returns the Python name that `name` is, matching case, if it is one of them.
    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        match name {
            "True" => Some(Self::True),
            "False" => Some(Self::False),
            "None" => Some(Self::None),
            "len" => Some(Self::Len),
            "str" => Some(Self::Str),
            "range" => Some(Self::Range),
            _ => None,
        }
    }

    /// Returns the hint that says what to write instead, such as "did you mean `true`?".
    #[must_use]
    pub const fn hint(self) -> &'static str {
        match self {
            Self::True => "did you mean `true`?",
            Self::False => "did you mean `false`?",
            Self::None => "did you mean `nil`?",
            Self::Len => "use `#x` for the length of `x`",
            Self::Str => "did you mean `tostring`?",
            Self::Range => "use `for i = 0, n do`",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_of_pythons_names_has_its_hint() {
        let hints = ["True", "False", "None", "len", "str", "range"]
            .map(|name| PythonName::from_name(name).map(|name| (name, name.hint())));
        assert_eq!(
            hints,
            [
                Some((PythonName::True, "did you mean `true`?")),
                Some((PythonName::False, "did you mean `false`?")),
                Some((PythonName::None, "did you mean `nil`?")),
                Some((PythonName::Len, "use `#x` for the length of `x`")),
                Some((PythonName::Str, "did you mean `tostring`?")),
                Some((PythonName::Range, "use `for i = 0, n do`")),
            ]
        );
    }

    #[test]
    fn a_name_that_only_resembles_one_of_pythons_is_none_of_them() {
        for name in [
            "", "true", "TRUE", "false", "none", "nil", "Len", "lens", "le", "string", "Range",
            "ranges", " len",
        ] {
            assert_eq!(PythonName::from_name(name), None, "{name:?}");
        }
    }
}
