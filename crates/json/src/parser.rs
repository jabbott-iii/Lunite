//! The parser: [`parse`] reads a JSON document into a [`Json`], checking every rule of RFC 8259's
//! grammar.
//!
//! It reads the document once, from start to end, with no separate lexer, and calls itself only
//! for the arrays and objects it opens, which the depth limit bounds.

use std::collections::HashSet;

use crate::{Error, ErrorKind, Expected, Json, Limits, MAX_DEPTH};

/// The length, in bytes, from which [`nearest`] writes a number again. A shorter one has too few
/// digits to cancel an exponent past 65,535.
const LONG_NUMBER: usize = 10_000;

/// Reads `source` as a JSON document under `limits`, and returns its value.
///
/// A document is one value of any kind, with spaces, tabs, and line breaks allowed around each
/// part.
///
/// # Errors
///
/// Returns an [`Error`] at a document longer than [`Limits::len`], text that isn't UTF-8, anything
/// RFC 8259's grammar doesn't allow, such as a comment, a comma before a closing bracket, or `NaN`,
/// and arrays and objects nested past [`Limits::depth`]. Three things that the grammar allows are
/// errors too, because RFC 8259 leaves their meaning open: an object with the same key twice, a
/// `\u` escape for half of a surrogate pair, and a number too large for an `f64`. [`ErrorKind`]
/// lists them all.
///
/// # Examples
///
/// ```
/// use lunite_json::{Json, Limits, parse};
///
/// let value = parse(br#" "caf\u00e9" "#, &Limits::default())?;
/// assert_eq!(value, Json::String("café".to_owned()));
/// assert!(parse(b"{'a': 1}", &Limits::default()).is_err());
/// # Ok::<(), lunite_json::Error>(())
/// ```
pub fn parse(source: &[u8], limits: &Limits) -> Result<Json, Error> {
    if source.len() > limits.len {
        let kind = ErrorKind::TooLong {
            len: source.len(),
            limit: limits.len,
        };
        return Err(Error::new(limits.len, kind));
    }
    let text = str::from_utf8(source)
        .map_err(|error| Error::new(error.valid_up_to(), ErrorKind::NotUtf8))?;
    let mut parser = Parser {
        text,
        pos: 0,
        limit: limits.depth.min(MAX_DEPTH),
    };
    parser.skip_whitespace();
    let value = parser.value(0)?;
    parser.skip_whitespace();
    if parser.peek().is_some() {
        return Err(parser.expected(Expected::End));
    }
    Ok(value)
}

struct Parser<'a> {
    text: &'a str,
    pos: usize,
    /// The most arrays and objects that may be open at once.
    limit: u32,
}

impl<'a> Parser<'a> {
    // Reading characters.

    fn rest(&self) -> &'a [u8] {
        self.text.as_bytes().get(self.pos..).unwrap_or_default()
    }

    fn peek(&self) -> Option<u8> {
        self.rest().first().copied()
    }

    /// Reads `byte` if it is next, and says whether it was.
    fn eat(&mut self, byte: u8) -> bool {
        let next = self.peek() == Some(byte);
        self.pos += usize::from(next);
        next
    }

    /// Reads `byte`, or fails with `expected`.
    fn expect(&mut self, byte: u8, expected: Expected) -> Result<(), Error> {
        if self.eat(byte) {
            Ok(())
        } else {
            Err(self.expected(expected))
        }
    }

    /// An error that the grammar expects `expected` at the current position.
    fn expected(&self, expected: Expected) -> Error {
        let rest = self.text.get(self.pos..).unwrap_or_default();
        let found = rest.chars().next();
        Error::new(self.pos, ErrorKind::Expected { expected, found })
    }

    fn skip_whitespace(&mut self) {
        while matches!(self.peek(), Some(b' ' | b'\t' | b'\n' | b'\r')) {
            self.pos += 1;
        }
    }

    // Values.

    /// Reads a value inside `depth` open arrays and objects.
    fn value(&mut self, depth: u32) -> Result<Json, Error> {
        match self.peek() {
            Some(b'[') => self.array(depth),
            Some(b'{') => self.object(depth),
            Some(b'"') => self.string().map(Json::String),
            Some(b'-' | b'0'..=b'9') => self.number().map(Json::Number),
            _ => self.literal(),
        }
    }

    /// Reads the bracket or brace that opens an array or an object inside `depth` others, and the
    /// whitespace after it, and returns the depth inside it.
    fn open(&mut self, depth: u32) -> Result<u32, Error> {
        if depth >= self.limit {
            let limit = self.limit;
            return Err(Error::new(self.pos, ErrorKind::TooDeep { limit }));
        }
        self.pos += 1;
        self.skip_whitespace();
        Ok(depth + 1)
    }

    fn array(&mut self, depth: u32) -> Result<Json, Error> {
        let depth = self.open(depth)?;
        let mut items = Vec::new();
        if self.eat(b']') {
            return Ok(Json::Array(items));
        }
        loop {
            push(&mut items, self.value(depth)?);
            self.skip_whitespace();
            if self.eat(b']') {
                return Ok(Json::Array(items));
            }
            self.expect(b',', Expected::CommaOrBracket)?;
            self.skip_whitespace();
        }
    }

    fn object(&mut self, depth: u32) -> Result<Json, Error> {
        let depth = self.open(depth)?;
        let mut members = Vec::new();
        // Where each member's key starts, for an error about it.
        let mut offsets = Vec::new();
        if self.eat(b'}') {
            return Ok(Json::Object(members));
        }
        loop {
            push(&mut offsets, self.pos);
            if self.peek() != Some(b'"') {
                return Err(self.expected(Expected::Key));
            }
            let key = self.string()?;
            self.skip_whitespace();
            self.expect(b':', Expected::Colon)?;
            self.skip_whitespace();
            push(&mut members, (key, self.value(depth)?));
            self.skip_whitespace();
            if self.eat(b'}') {
                check_keys(&members, &offsets)?;
                return Ok(Json::Object(members));
            }
            self.expect(b',', Expected::CommaOrBrace)?;
            self.skip_whitespace();
        }
    }

    /// Reads `null`, `true`, or `false`, or fails because no value is next.
    fn literal(&mut self) -> Result<Json, Error> {
        for (word, value) in [
            ("null", Json::Null),
            ("true", Json::Bool(true)),
            ("false", Json::Bool(false)),
        ] {
            if self.rest().starts_with(word.as_bytes()) {
                self.pos += word.len();
                return Ok(value);
            }
        }
        Err(self.expected(Expected::Value))
    }

    // Numbers.

    fn number(&mut self) -> Result<f64, Error> {
        let start = self.pos;
        self.eat(b'-');
        let zero = self.pos;
        if !self.eat(b'0') {
            self.digits()?;
        } else if self.peek().is_some_and(|byte| byte.is_ascii_digit()) {
            return Err(Error::new(zero, ErrorKind::LeadingZero));
        }
        if self.eat(b'.') {
            self.digits()?;
        }
        if self.eat(b'e') || self.eat(b'E') {
            if !self.eat(b'-') {
                self.eat(b'+');
            }
            self.digits()?;
        }
        self.text
            .get(start..self.pos)
            .and_then(nearest)
            .filter(|number| number.is_finite())
            .ok_or(Error::new(start, ErrorKind::NumberOutOfRange))
    }

    /// Reads one or more digits.
    fn digits(&mut self) -> Result<(), Error> {
        let digits = self.rest().iter().take_while(|byte| byte.is_ascii_digit());
        let count = digits.count();
        if count == 0 {
            return Err(self.expected(Expected::Digit));
        }
        self.pos += count;
        Ok(())
    }

    // Strings.

    /// Reads a string, from its opening quote to its closing one.
    fn string(&mut self) -> Result<String, Error> {
        let open = self.pos;
        self.pos += 1;
        let mut string = String::new();
        loop {
            // The bytes up to the next quote, escape, or control character stand for themselves.
            let next = self
                .rest()
                .iter()
                .enumerate()
                .find(|&(_, byte)| matches!(byte, b'"' | b'\\' | 0..0x20));
            let Some((len, &byte)) = next else {
                return Err(Error::new(open, ErrorKind::UnterminatedString));
            };
            let end = self.pos + len;
            string.push_str(self.text.get(self.pos..end).unwrap_or_default());
            self.pos = end;
            match byte {
                b'"' => {
                    self.pos += 1;
                    return Ok(string);
                }
                b'\\' => string.push(self.escape()?),
                _ => {
                    let character = char::from(byte);
                    return Err(Error::new(end, ErrorKind::ControlCharacter { character }));
                }
            }
        }
    }

    /// Reads an escape, from its backslash on, and returns the character it stands for.
    fn escape(&mut self) -> Result<char, Error> {
        let character = match self.rest().get(1) {
            Some(b'"') => '"',
            Some(b'\\') => '\\',
            Some(b'/') => '/',
            Some(b'b') => '\u{8}',
            Some(b'f') => '\u{c}',
            Some(b'n') => '\n',
            Some(b'r') => '\r',
            Some(b't') => '\t',
            Some(b'u') => return self.unicode_escape(),
            _ => return Err(Error::new(self.pos, ErrorKind::InvalidEscape)),
        };
        self.pos += 2;
        Ok(character)
    }

    /// Reads a `\u` escape, or two that make a surrogate pair, and returns the character.
    fn unicode_escape(&mut self) -> Result<char, Error> {
        let start = self.pos;
        let first = self.code_unit()?;
        let paired = matches!(first, 0xD800..0xDC00) && self.rest().starts_with(b"\\u");
        let second = if paired {
            Some(self.code_unit()?)
        } else {
            None
        };
        char::decode_utf16([first].into_iter().chain(second))
            .next()
            .and_then(Result::ok)
            .ok_or(Error::new(start, ErrorKind::UnpairedSurrogate))
    }

    /// Reads `\u` and four hexadecimal digits, and returns the 16-bit unit they give.
    fn code_unit(&mut self) -> Result<u16, Error> {
        let digits = self.text.get(self.pos + 2..self.pos + 6);
        let unit = digits
            // `from_str_radix` would also take a sign.
            .filter(|digits| digits.bytes().all(|byte| byte.is_ascii_hexdigit()))
            .and_then(|digits| u16::from_str_radix(digits, 16).ok())
            .ok_or(Error::new(self.pos, ErrorKind::InvalidEscape))?;
        self.pos += 6;
        Ok(unit)
    }
}

/// Adds `item` to `items`, which makes room for one item first and then doubles it. `Vec` makes
/// room for four first, and a document of millions of arrays that each hold one item, such as
/// `[[[0]]]`, would take three times the memory.
fn push<T>(items: &mut Vec<T>, item: T) {
    if items.len() == items.capacity() {
        items.reserve_exact(items.len().max(1));
    }
    items.push(item);
}

/// Returns the nearest `f64` to `number`, a number of JSON's grammar, or an infinity for one that
/// is too large.
///
/// Rust's `parse` reads every such number, but it stops at the digit that takes an exponent past
/// 65,535, so it reads `1000000` as 100,000. Such an exponent gives an infinity or zero either
/// way, unless the number has so many digits that they cancel it, as 1 followed by a million zeros
/// and `e-1000000` does. A long number is therefore written again first, with its point before its
/// first digit that isn't 0, where digits cancel nothing.
fn nearest(number: &str) -> Option<f64> {
    if number.len() < LONG_NUMBER {
        return number.parse().ok();
    }
    let (mantissa, exponent) = number.split_once(['e', 'E']).unwrap_or((number, "0"));
    let digits = mantissa.strip_prefix('-').unwrap_or(mantissa);
    let sign = if digits.len() < mantissa.len() {
        "-"
    } else {
        ""
    };
    let (integer, fraction) = digits.split_once('.').unwrap_or((digits, ""));
    let digits = [integer, fraction].concat();
    let significant = digits.trim_start_matches('0');
    // An exponent too large for an `i64` is larger than any count of digits.
    let largest = if exponent.starts_with('-') {
        i64::MIN
    } else {
        i64::MAX
    };
    let count = |len: usize| i64::try_from(len).unwrap_or(i64::MAX);
    let exponent = exponent
        .parse()
        .unwrap_or(largest)
        .saturating_add(count(integer.len()))
        .saturating_sub(count(digits.len() - significant.len()));
    format!("{sign}0.{significant}e{exponent}").parse().ok()
}

/// Fails at the first key of `members` that is the same as one before it, where `offsets` holds
/// the place of each key.
fn check_keys(members: &[(String, Json)], offsets: &[usize]) -> Result<(), Error> {
    let mut seen = HashSet::with_capacity(members.len());
    for ((key, _), &offset) in members.iter().zip(offsets) {
        if !seen.insert(key.as_str()) {
            let key = key.clone();
            return Err(Error::new(offset, ErrorKind::DuplicateKey { key }));
        }
    }
    Ok(())
}
