//! The value type, [`Json`], in a module of its own because the parser makes it and the writer
//! reads it.

/// A JSON value.
///
/// Two values are equal when they hold the same data, with the keys of each object in the same
/// order. Numbers compare as `f64` does, so `0.0` equals `-0.0`, and NaN, which no document gives,
/// equals nothing.
///
/// # Examples
///
/// ```
/// use lunite_json::{Json, Limits, parse};
///
/// let value = parse(br#"["a", 1, true]"#, &Limits::default())?;
/// let expected = vec![Json::String("a".to_owned()), Json::Number(1.0), Json::Bool(true)];
/// assert_eq!(value, Json::Array(expected));
/// # Ok::<(), lunite_json::Error>(())
/// ```
#[derive(Clone, Debug, PartialEq)]
pub enum Json {
    /// `null`.
    Null,
    /// `true` or `false`.
    Bool(bool),
    /// A number. Every integer from −2⁵³ to 2⁵³ is exact, and any other number is the nearest
    /// `f64`.
    Number(f64),
    /// A string.
    String(String),
    /// An array.
    Array(Vec<Json>),
    /// An object: each key with its value, in the order the document gives them. The parser gives
    /// no object two keys that are the same.
    Object(Vec<(String, Json)>),
}

impl Json {
    /// Returns the value of `key` in an object, or `None` when the object has no such key and for a
    /// value of any other kind. It takes time in proportion to the number of the object's keys.
    ///
    /// # Examples
    ///
    /// ```
    /// use lunite_json::{Json, Limits, parse};
    ///
    /// let value = parse(br#"{"name": "game", "tags": ["a", "b"]}"#, &Limits::default())?;
    /// assert_eq!(value.get("name").and_then(Json::as_str), Some("game"));
    /// assert_eq!(value.get("tags").and_then(Json::as_array).map(<[Json]>::len), Some(2));
    /// assert_eq!(value.get("version"), None);
    /// # Ok::<(), lunite_json::Error>(())
    /// ```
    #[must_use]
    pub fn get(&self, key: &str) -> Option<&Self> {
        let Self::Object(entries) = self else {
            return None;
        };
        entries
            .iter()
            .find(|(name, _)| name == key)
            .map(|(_, value)| value)
    }

    /// Returns the text of a string, or `None` for a value of any other kind.
    #[must_use]
    pub fn as_str(&self) -> Option<&str> {
        let Self::String(text) = self else {
            return None;
        };
        Some(text)
    }

    /// Returns the values of an array, or `None` for a value of any other kind.
    #[must_use]
    pub fn as_array(&self) -> Option<&[Self]> {
        let Self::Array(values) = self else {
            return None;
        };
        Some(values)
    }
}
