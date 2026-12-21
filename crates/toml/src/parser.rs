//! The parser: [`parse`] reads a TOML 1.0.0 document into a [`Table`], checking every rule of the
//! grammar and every rule about which keys and tables a document may define.
//!
//! It reads the document once, from start to end, with no separate lexer, and calls itself only
//! for the arrays and inline tables it opens, which the depth limit bounds. Each table records
//! how it was written, as [`Origin`] says, which settles what may add to it later, the way the
//! TOML spec's rules on defining tables do.

use std::ops::Range;

use crate::value::{Entry, Origin};
use crate::writer::write_key;
use crate::{Date, Datetime, Error, ErrorKind, Expected, Item, Limits, MAX_DEPTH, Offset, Table};
use crate::{Time, Toml};

/// Reads `source` as a TOML 1.0.0 document under `limits`, and returns its root table.
///
/// Each item keeps the span it came from, as [`Item`] describes, and each table its keys in the
/// order the document gives them.
///
/// # Errors
///
/// Returns an [`Error`] at the first problem: a document longer than [`Limits::len`], text that
/// isn't UTF-8, anything TOML 1.0.0 doesn't allow, such as a key defined twice or an integer
/// outside 64 bits, or arrays and tables nested past [`Limits::depth`]. [`ErrorKind`] lists them.
///
/// # Examples
///
/// ```
/// use lunaferra_toml::{Limits, Toml, parse};
///
/// let table = parse(b"[package]\nname = \"game\" # its name\n", &Limits::default())?;
/// let package = table.get("package").and_then(|item| item.value.as_table());
/// let name = package.and_then(|package| package.get("name"));
/// let value = name.map(|item| (&item.value, item.span.clone()));
/// assert_eq!(value, Some((&Toml::from("game"), 17..23)));
/// # Ok::<(), lunaferra_toml::Error>(())
/// ```
pub fn parse(source: &[u8], limits: &Limits) -> Result<Table, Error> {
    read(source, limits).map_err(|fail| Error::new(source, fail.offset, fail.kind))
}

/// Reads `source` as [`parse`] does, with the error's offset only.
fn read(source: &[u8], limits: &Limits) -> Result<Table, Fail> {
    if source.len() > limits.len {
        let kind = ErrorKind::TooLong {
            len: source.len(),
            limit: limits.len,
        };
        return Err(Fail::new(limits.len, kind));
    }
    let text = str::from_utf8(source)
        .map_err(|error| Fail::new(error.valid_up_to(), ErrorKind::NotUtf8))?;
    let limit = limits.depth.min(MAX_DEPTH);
    let parser = Parser {
        text,
        pos: 0,
        limit,
        max_depth: usize::try_from(limit).unwrap_or(usize::MAX),
        root: Table::with_origin(Origin::Root),
        section: Vec::new(),
        section_depth: 0,
        names: Vec::new(),
        section_names: 0,
    };
    parser.document()
}

/// A problem at a byte offset, before its line and column are worked out.
#[derive(Debug)]
struct Fail {
    offset: usize,
    kind: ErrorKind,
}

impl Fail {
    fn new(offset: usize, kind: ErrorKind) -> Self {
        Self { offset, kind }
    }
}

/// A part of a key, with its span, quotes included.
#[derive(Debug)]
struct Part {
    name: String,
    span: Range<usize>,
}

/// A key: the parts before the last dot, which name tables, and the last part.
#[derive(Debug)]
struct Key {
    tables: Vec<Part>,
    last: Part,
}

impl Key {
    /// Every part, in order.
    fn parts(&self) -> impl Iterator<Item = &Part> {
        self.tables.iter().chain([&self.last])
    }
}

/// What a key clashes with when a header or a key would define it, before the key's path is
/// added to make an [`ErrorKind`].
#[derive(Clone, Copy, Debug)]
enum Clash {
    DuplicateKey,
    DuplicateTable,
    NotATable,
    NotAnArrayOfTables,
    InlineValueExtended,
}

impl Clash {
    /// The error at `part`, whose path is `base` and then `parts`.
    fn at<'p>(self, part: &Part, base: &[String], parts: impl Iterator<Item = &'p Part>) -> Fail {
        let mut key = String::new();
        let names = base.iter().map(String::as_str);
        for (i, name) in names
            .chain(parts.map(|part| part.name.as_str()))
            .enumerate()
        {
            if i > 0 {
                key.push('.');
            }
            write_key(name, &mut key);
        }
        let kind = match self {
            Self::DuplicateKey => ErrorKind::DuplicateKey { key },
            Self::DuplicateTable => ErrorKind::DuplicateTable { key },
            Self::NotATable => ErrorKind::NotATable { key },
            Self::NotAnArrayOfTables => ErrorKind::NotAnArrayOfTables { key },
            Self::InlineValueExtended => ErrorKind::InlineValueExtended { key },
        };
        Fail::new(part.span.start, kind)
    }
}

struct Parser<'a> {
    text: &'a str,
    pos: usize,
    /// The depth limit, for errors.
    limit: u32,
    /// The depth limit, for comparisons.
    max_depth: usize,
    root: Table,
    /// The position of the entry at each level of the current section's path, from the root.
    /// An entry that holds an array of tables leads to the array's last table.
    section: Vec<usize>,
    /// The depth of the current section's table.
    section_depth: usize,
    /// The path of the key being read: the current section's, then the parts of each key and
    /// inline table the reader is inside.
    names: Vec<String>,
    /// How many of `names` are the current section's path.
    section_names: usize,
}

impl<'a> Parser<'a> {
    fn document(mut self) -> Result<Table, Fail> {
        loop {
            self.skip_whitespace();
            match self.peek() {
                None => return Ok(self.root),
                Some(b'[') => self.header()?,
                Some(b'#' | b'\n' | b'\r') => {}
                Some(_) => self.keyval_line()?,
            }
            self.line_end()?;
        }
    }

    // Reading characters.

    fn rest(&self) -> &'a [u8] {
        self.text.as_bytes().get(self.pos..).unwrap_or_default()
    }

    fn peek(&self) -> Option<u8> {
        self.rest().first().copied()
    }

    fn peek_char(&self) -> Option<char> {
        self.text
            .get(self.pos..)
            .and_then(|rest| rest.chars().next())
    }

    fn starts_with(&self, prefix: &[u8]) -> bool {
        self.rest().starts_with(prefix)
    }

    /// An error that the grammar expects `expected` at the current position.
    fn expected(&self, expected: Expected) -> Fail {
        let found = self.peek_char();
        Fail::new(self.pos, ErrorKind::Expected { expected, found })
    }

    /// Reads `byte`, or fails with `expected`.
    fn expect(&mut self, byte: u8, expected: Expected) -> Result<(), Fail> {
        if self.peek() == Some(byte) {
            self.pos += 1;
            Ok(())
        } else {
            Err(self.expected(expected))
        }
    }

    fn skip_whitespace(&mut self) {
        while matches!(self.peek(), Some(b' ' | b'\t')) {
            self.pos += 1;
        }
    }

    /// Reads a newline, `\n` or `\r\n`, and says whether there was one.
    fn newline(&mut self) -> bool {
        let len = match self.rest() {
            [b'\n', ..] => 1,
            [b'\r', b'\n', ..] => 2,
            _ => 0,
        };
        self.pos += len;
        len > 0
    }

    /// Whether `\r\n` is next.
    fn crlf_next(&self) -> bool {
        self.starts_with(b"\r\n")
    }

    /// Reads a comment, from `#` to the end of its line.
    fn comment(&mut self) -> Result<(), Fail> {
        self.pos += 1;
        while let Some(c) = self.peek_char() {
            if c == '\n' || self.crlf_next() {
                break;
            }
            self.check_char(c)?;
            self.pos += c.len_utf8();
        }
        Ok(())
    }

    /// Fails at a control character other than a tab.
    fn check_char(&self, c: char) -> Result<(), Fail> {
        if c != '\t' && (c < ' ' || c == '\u{7f}') {
            return Err(Fail::new(
                self.pos,
                ErrorKind::ControlCharacter { character: c },
            ));
        }
        Ok(())
    }

    /// Reads the end of a line after a key and its value or a header: whitespace, a comment, and
    /// a newline or the end of the document.
    fn line_end(&mut self) -> Result<(), Fail> {
        self.skip_whitespace();
        if self.peek() == Some(b'#') {
            self.comment()?;
        }
        if self.newline() || self.peek().is_none() {
            Ok(())
        } else {
            Err(self.expected(Expected::LineEnd))
        }
    }

    /// Skips whitespace, comments, and newlines, as an array allows between its values.
    fn skip_trivia(&mut self) -> Result<(), Fail> {
        loop {
            self.skip_whitespace();
            if self.peek() == Some(b'#') {
                self.comment()?;
            }
            if !self.newline() {
                return Ok(());
            }
        }
    }

    // Keys and headers.

    /// Reads a key, with whitespace allowed around each dot, and the whitespace after it.
    fn key(&mut self) -> Result<Key, Fail> {
        let mut tables = Vec::new();
        loop {
            self.skip_whitespace();
            let part = self.simple_key()?;
            self.skip_whitespace();
            if self.peek() != Some(b'.') {
                return Ok(Key { tables, last: part });
            }
            self.pos += 1;
            tables.push(part);
        }
    }

    fn simple_key(&mut self) -> Result<Part, Fail> {
        let start = self.pos;
        let name = match self.peek() {
            Some(b'"') => self.line_string('"', true)?,
            Some(b'\'') => self.line_string('\'', false)?,
            Some(byte) if is_bare(byte) => {
                while self.peek().is_some_and(is_bare) {
                    self.pos += 1;
                }
                self.text
                    .get(start..self.pos)
                    .unwrap_or_default()
                    .to_owned()
            }
            _ => return Err(self.expected(Expected::Key)),
        };
        Ok(Part {
            name,
            span: start..self.pos,
        })
    }

    /// Reads a `[table]` or `[[array of tables]]` header, and makes its table the current
    /// section's.
    fn header(&mut self) -> Result<(), Fail> {
        let start = self.pos;
        let array = self.starts_with(b"[[");
        self.pos += if array { 2 } else { 1 };
        let key = self.key()?;
        let close: &[u8] = if array { b"]]" } else { b"]" };
        if !self.starts_with(close) {
            return Err(self.expected(if array {
                Expected::DoubleBracket
            } else {
                Expected::Bracket
            }));
        }
        self.pos += close.len();
        let span = start..self.pos;
        self.names.clear();
        self.names.extend(key.parts().map(|part| part.name.clone()));
        self.section_names = self.names.len();
        let (mut section, depth) = self.open_tables(&key)?;
        // A table that the header defines again was within the limit when it was made, so the
        // check refuses only new tables.
        let depth = depth + if array { 2 } else { 1 };
        if depth > self.max_depth {
            return Err(Fail::new(
                key.last.span.start,
                ErrorKind::TooDeep { limit: self.limit },
            ));
        }
        let table = section_table(&mut self.root, &section);
        let position = if array {
            define_array(table, &key, span)?
        } else {
            define_table(table, &key, span)?
        };
        section.push(position);
        self.section = section;
        self.section_depth = depth;
        Ok(())
    }

    /// Walks the parts of a header's key before the last from the root, making each missing
    /// table as an implicit one, and returns the position of the entry at each level and the
    /// depth of the table that holds the last part.
    fn open_tables(&mut self, key: &Key) -> Result<(Vec<usize>, usize), Fail> {
        let mut positions = Vec::new();
        let mut depth = 0;
        let mut table = &mut self.root;
        for (i, part) in key.tables.iter().enumerate() {
            let position = match table.position(&part.name) {
                Some(position) => position,
                None => table.push(Entry {
                    key: part.name.clone(),
                    key_span: part.span.clone(),
                    item: Item::new(
                        Toml::Table(Table::with_origin(Origin::Implicit)),
                        part.span.clone(),
                    ),
                    keyval: None,
                }),
            };
            let clash = |clash: Clash| clash.at(part, &[], key.tables.iter().take(i + 1));
            let entry = table
                .entry_at(position)
                .expect("the table gave the position");
            let (next, levels) = match (&mut entry.item.value, entry.keyval) {
                (Toml::Table(sub), None) => (sub, 1),
                (Toml::Array(items), None) => (last_table(items), 2),
                (Toml::Table(_) | Toml::Array(_), Some(_)) => {
                    return Err(clash(Clash::InlineValueExtended));
                }
                _ => return Err(clash(Clash::NotATable)),
            };
            // A table the header walks through was within the limit when it was made, so the
            // check refuses only new tables.
            depth += levels;
            if depth > self.max_depth {
                return Err(Fail::new(
                    part.span.start,
                    ErrorKind::TooDeep { limit: self.limit },
                ));
            }
            table = next;
            positions.push(position);
        }
        Ok((positions, depth))
    }

    // Keys with values.

    /// Reads a key and its value in a section, and adds them to the section's table.
    fn keyval_line(&mut self) -> Result<(), Fail> {
        let start = self.pos;
        let key = self.key()?;
        self.expect(b'=', Expected::Equals)?;
        self.skip_whitespace();
        let item = self.keyval_value(&key, self.section_depth)?;
        let Self {
            root,
            section,
            names,
            section_names,
            ..
        } = self;
        let table = section_table(root, section);
        let base = names.get(..*section_names).unwrap_or_default();
        insert_keyval(table, base, &key, start, item, Within::Section)
    }

    /// Reads the value of `key`, whose table is at `depth`, with the key's parts on the path.
    fn keyval_value(&mut self, key: &Key, depth: usize) -> Result<Item, Fail> {
        let room = self.max_depth.saturating_sub(depth);
        if let Some(part) = key.tables.get(room) {
            return Err(Fail::new(
                part.span.start,
                ErrorKind::TooDeep { limit: self.limit },
            ));
        }
        let base = self.names.len();
        self.names.extend(key.parts().map(|part| part.name.clone()));
        let item = self.value(depth + key.tables.len() + 1)?;
        self.names.truncate(base);
        Ok(item)
    }

    // Values.

    /// Reads a value that would be at `depth`.
    fn value(&mut self, depth: usize) -> Result<Item, Fail> {
        let start = self.pos;
        let value = match self.peek() {
            Some(b'"') if self.starts_with(b"\"\"\"") => Toml::String(self.ml_string(b'"', true)?),
            Some(b'"') => Toml::String(self.line_string('"', true)?),
            Some(b'\'') if self.starts_with(b"'''") => Toml::String(self.ml_string(b'\'', false)?),
            Some(b'\'') => Toml::String(self.line_string('\'', false)?),
            Some(b't') => self.keyword("true", Toml::Boolean(true))?,
            Some(b'f') => self.keyword("false", Toml::Boolean(false))?,
            Some(b'[') => self.array(depth)?,
            Some(b'{') => self.inline_table(depth)?,
            Some(b'0'..=b'9' | b'+' | b'-' | b'i' | b'n') => self.number_or_datetime()?,
            _ => return Err(self.expected(Expected::Value)),
        };
        Ok(Item::new(value, start..self.pos))
    }

    fn keyword(&mut self, word: &str, value: Toml) -> Result<Toml, Fail> {
        if !self.starts_with(word.as_bytes()) {
            return Err(self.expected(Expected::Value));
        }
        self.pos += word.len();
        Ok(value)
    }

    /// Fails with a depth error at the current position if `depth` is past the limit.
    fn check_depth(&self, depth: usize) -> Result<(), Fail> {
        if depth > self.max_depth {
            return Err(Fail::new(
                self.pos,
                ErrorKind::TooDeep { limit: self.limit },
            ));
        }
        Ok(())
    }

    fn array(&mut self, depth: usize) -> Result<Toml, Fail> {
        self.check_depth(depth)?;
        self.pos += 1;
        let mut items = Vec::new();
        loop {
            self.skip_trivia()?;
            if self.peek() == Some(b']') {
                break;
            }
            items.push(self.value(depth + 1)?);
            self.skip_trivia()?;
            match self.peek() {
                Some(b',') => self.pos += 1,
                Some(b']') => break,
                _ => return Err(self.expected(Expected::CommaOrBracket)),
            }
        }
        self.pos += 1;
        Ok(Toml::Array(items))
    }

    fn inline_table(&mut self, depth: usize) -> Result<Toml, Fail> {
        self.check_depth(depth)?;
        self.pos += 1;
        let mut table = Table::with_origin(Origin::Inline);
        self.skip_whitespace();
        if self.peek() != Some(b'}') {
            loop {
                // An entry starts at its key, after the whitespace that follows a comma.
                self.skip_whitespace();
                let start = self.pos;
                let key = self.key()?;
                self.expect(b'=', Expected::Equals)?;
                self.skip_whitespace();
                let item = self.keyval_value(&key, depth)?;
                insert_keyval(
                    &mut table,
                    &self.names,
                    &key,
                    start,
                    item,
                    Within::InlineTable,
                )?;
                self.skip_whitespace();
                match self.peek() {
                    Some(b',') => self.pos += 1,
                    Some(b'}') => break,
                    _ => return Err(self.expected(Expected::CommaOrBrace)),
                }
            }
        }
        self.pos += 1;
        Ok(Toml::Table(table))
    }

    // Strings.

    /// Reads a basic string, with escapes, or a literal string, without, on one line, from its
    /// opening `quote`.
    fn line_string(&mut self, quote: char, escapes: bool) -> Result<String, Fail> {
        let open = self.pos;
        self.pos += 1;
        let mut out = String::new();
        loop {
            match self.peek_char() {
                None | Some('\n') => return Err(Fail::new(open, ErrorKind::UnterminatedString)),
                Some('\r') if self.crlf_next() => {
                    return Err(Fail::new(open, ErrorKind::UnterminatedString));
                }
                Some(c) if c == quote => break,
                Some('\\') if escapes => self.escape(&mut out)?,
                Some(c) => self.push_char(c, &mut out)?,
            }
        }
        self.pos += 1;
        Ok(out)
    }

    /// Reads a multi-line basic string, with escapes, or a multi-line literal string, without,
    /// from its opening `quote` repeated three times.
    fn ml_string(&mut self, quote: u8, escapes: bool) -> Result<String, Fail> {
        let open = self.pos;
        self.pos += 3;
        self.newline();
        let mut out = String::new();
        loop {
            match self.peek_char() {
                None => return Err(Fail::new(open, ErrorKind::UnterminatedString)),
                Some(c) if c == char::from(quote) => {
                    if self.quotes(quote, &mut out) {
                        return Ok(out);
                    }
                }
                Some('\\') if escapes && self.line_ending_backslash() => self.skip_blank(),
                Some('\\') if escapes => self.escape(&mut out)?,
                Some('\n') => {
                    out.push('\n');
                    self.pos += 1;
                }
                Some('\r') if self.crlf_next() => {
                    out.push_str("\r\n");
                    self.pos += 2;
                }
                Some(c) => self.push_char(c, &mut out)?,
            }
        }
    }

    /// Reads a run of quotes in a multi-line string. A run of one or two belongs to the string;
    /// three end it, and up to two more before them belong to the string. Returns whether the
    /// string ended.
    fn quotes(&mut self, quote: u8, out: &mut String) -> bool {
        let run = self
            .rest()
            .iter()
            .take_while(|&&byte| byte == quote)
            .count();
        let (kept, used) = if run < 3 {
            (run, run)
        } else {
            ((run - 3).min(2), run.min(5))
        };
        out.extend(std::iter::repeat_n(char::from(quote), kept));
        self.pos += used;
        run >= 3
    }

    /// Whether the backslash at the current position ends its line, with only whitespace after
    /// it.
    fn line_ending_backslash(&self) -> bool {
        let rest = self.rest().get(1..).unwrap_or_default();
        let blank = rest
            .iter()
            .take_while(|&&byte| byte == b' ' || byte == b'\t')
            .count();
        let rest = rest.get(blank..).unwrap_or_default();
        rest.starts_with(b"\n") || rest.starts_with(b"\r\n")
    }

    /// Skips a line-ending backslash and the whitespace and newlines after it.
    fn skip_blank(&mut self) {
        self.pos += 1;
        loop {
            self.skip_whitespace();
            if !self.newline() {
                return;
            }
        }
    }

    /// Adds `c` to `out` and moves past it, or fails if it is a control character.
    fn push_char(&mut self, c: char, out: &mut String) -> Result<(), Fail> {
        self.check_char(c)?;
        out.push(c);
        self.pos += c.len_utf8();
        Ok(())
    }

    /// Reads an escape sequence, from its backslash.
    fn escape(&mut self, out: &mut String) -> Result<(), Fail> {
        let start = self.pos;
        let (c, len) = match self.rest().get(1) {
            Some(b'b') => (Some('\u{8}'), 2),
            Some(b't') => (Some('\t'), 2),
            Some(b'n') => (Some('\n'), 2),
            Some(b'f') => (Some('\u{c}'), 2),
            Some(b'r') => (Some('\r'), 2),
            Some(b'"') => (Some('"'), 2),
            Some(b'\\') => (Some('\\'), 2),
            Some(b'u') => (self.code_point(4), 6),
            Some(b'U') => (self.code_point(8), 10),
            _ => (None, 0),
        };
        out.push(c.ok_or(Fail::new(start, ErrorKind::InvalidEscape))?);
        self.pos += len;
        Ok(())
    }

    /// The character that the `digits` hexadecimal digits after `\u` or `\U` give, if they are
    /// hexadecimal digits of a Unicode scalar value.
    fn code_point(&self, digits: usize) -> Option<char> {
        let hex = self.text.get(self.pos + 2..self.pos + 2 + digits)?;
        hex.bytes()
            .all(|byte| byte.is_ascii_hexdigit())
            .then(|| u32::from_str_radix(hex, 16).ok())
            .flatten()
            .and_then(char::from_u32)
    }

    // Numbers, dates, and times.

    fn number_or_datetime(&mut self) -> Result<Toml, Fail> {
        let start = self.pos;
        match *self.rest() {
            [y0, y1, y2, y3, b'-', ..] if [y0, y1, y2, y3].iter().all(u8::is_ascii_digit) => {
                self.pos += 5;
                let year = decimal_digits(&[y0, y1, y2, y3]);
                self.datetime(year)
                    .ok_or(Fail::new(start, ErrorKind::InvalidDatetime))
            }
            [h0, h1, b':', ..] if h0.is_ascii_digit() && h1.is_ascii_digit() => self
                .time()
                .map(|time| Toml::Datetime(Datetime::LocalTime(time)))
                .ok_or(Fail::new(start, ErrorKind::InvalidDatetime)),
            _ => {
                let len = self
                    .rest()
                    .iter()
                    .take_while(|&&byte| is_number_byte(byte))
                    .count();
                self.pos += len;
                let token = self.text.get(start..self.pos).unwrap_or_default();
                number(token).map_err(|kind| Fail::new(start, kind))
            }
        }
    }

    /// Reads the rest of a date, after its year and the `-`, and the time and offset after it, if
    /// there are any.
    fn datetime(&mut self, year: u32) -> Option<Toml> {
        let month = self.digits(2)?;
        self.byte(b'-')?;
        let day = self.digits(2)?;
        let date = Date::new(
            u16::try_from(year).unwrap_or(u16::MAX),
            u8::try_from(month).unwrap_or(u8::MAX),
            u8::try_from(day).unwrap_or(u8::MAX),
        )?;
        let time_next = match *self.rest() {
            [b'T' | b't', ..] => true,
            [b' ', h0, h1, b':', ..] => h0.is_ascii_digit() && h1.is_ascii_digit(),
            _ => false,
        };
        if !time_next {
            return Some(Toml::Datetime(Datetime::LocalDate(date)));
        }
        self.pos += 1;
        let time = self.time()?;
        let datetime = match self.peek() {
            Some(b'Z' | b'z') => {
                self.pos += 1;
                Datetime::OffsetDateTime(date, time, Offset::Z)
            }
            Some(sign @ (b'+' | b'-')) => {
                self.pos += 1;
                let hours = self.digits(2)?;
                self.byte(b':')?;
                let minutes = self.digits(2)?;
                let total = i16::try_from(hours * 60 + minutes).unwrap_or(i16::MAX);
                let total = if sign == b'-' { -total } else { total };
                let offset = (hours < 24 && minutes < 60)
                    .then_some(total)
                    .and_then(Offset::from_minutes)?;
                Datetime::OffsetDateTime(date, time, offset)
            }
            _ => Datetime::LocalDateTime(date, time),
        };
        Some(Toml::Datetime(datetime))
    }

    fn time(&mut self) -> Option<Time> {
        let hour = self.digits(2)?;
        self.byte(b':')?;
        let minute = self.digits(2)?;
        self.byte(b':')?;
        let second = self.digits(2)?;
        let nanosecond = if self.byte(b'.').is_some() {
            self.fraction()?
        } else {
            0
        };
        Time::new(
            u8::try_from(hour).unwrap_or(u8::MAX),
            u8::try_from(minute).unwrap_or(u8::MAX),
            u8::try_from(second).unwrap_or(u8::MAX),
            nanosecond,
        )
    }

    /// Reads exactly `count` decimal digits, and returns their value.
    fn digits(&mut self, count: usize) -> Option<u32> {
        let digits = self.rest().get(..count)?;
        if !digits.iter().all(u8::is_ascii_digit) {
            return None;
        }
        self.pos += count;
        Some(decimal_digits(digits))
    }

    /// Reads `byte`, if it is next.
    fn byte(&mut self, byte: u8) -> Option<()> {
        (self.peek() == Some(byte)).then(|| self.pos += 1)
    }

    /// Reads the digits of a fraction of a second, and returns it in nanoseconds, keeping the
    /// first nine digits.
    fn fraction(&mut self) -> Option<u32> {
        let len = self
            .rest()
            .iter()
            .take_while(|byte| byte.is_ascii_digit())
            .count();
        let digits = self.rest().get(..len.min(9)).unwrap_or_default();
        let scale = 10_u32.pow(u32::try_from(9 - digits.len()).unwrap_or(0));
        let nanosecond = decimal_digits(digits) * scale;
        self.pos += len;
        (len > 0).then_some(nanosecond)
    }
}

/// The table of the section whose path from `root` is `section`.
fn section_table<'t>(root: &'t mut Table, section: &[usize]) -> &'t mut Table {
    let mut table = root;
    for &position in section {
        table = table
            .entry_at(position)
            .and_then(|entry| match &mut entry.item.value {
                Toml::Array(items) => Some(last_table(items)),
                other => other.as_table_mut(),
            })
            .expect("each step of a section's path leads to a table or an array of tables");
    }
    table
}

/// The last table of `items`, an array of tables, which always holds one.
fn last_table(items: &mut [Item]) -> &mut Table {
    items
        .last_mut()
        .and_then(|item| item.value.as_table_mut())
        .expect("an array of tables holds a table")
}

/// Defines the table that the last part of `key`, a `[table]` header with span `span`, names in
/// `table`, and returns its position.
fn define_table(table: &mut Table, key: &Key, span: Range<usize>) -> Result<usize, Fail> {
    let clash = |clash: Clash| clash.at(&key.last, &[], key.parts());
    let Some(position) = table.position(&key.last.name) else {
        let value = Toml::Table(Table::with_origin(Origin::Header(span.clone())));
        return Ok(table.push(header_entry(key, span, value)));
    };
    let entry = table
        .entry_at(position)
        .expect("the table gave the position");
    match (&mut entry.item.value, entry.keyval) {
        (Toml::Table(sub), None) if sub.origin == Origin::Implicit => {
            sub.origin = Origin::Header(span.clone());
            entry.item.span = span;
            entry.key_span = key.last.span.clone();
            Ok(position)
        }
        (Toml::Table(_), None) => Err(clash(Clash::DuplicateTable)),
        (Toml::Table(_) | Toml::Array(_), Some(_)) => Err(clash(Clash::InlineValueExtended)),
        _ => Err(clash(Clash::NotATable)),
    }
}

/// Adds a table to the array of tables that the last part of `key`, an `[[array]]` header with
/// span `span`, names in `table`, making the array if there is none, and returns its position.
fn define_array(table: &mut Table, key: &Key, span: Range<usize>) -> Result<usize, Fail> {
    let clash = |clash: Clash| clash.at(&key.last, &[], key.parts());
    let element = Item::new(
        Toml::Table(Table::with_origin(Origin::Element(span.clone()))),
        span.clone(),
    );
    let Some(position) = table.position(&key.last.name) else {
        return Ok(table.push(header_entry(key, span, Toml::Array(vec![element]))));
    };
    let entry = table
        .entry_at(position)
        .expect("the table gave the position");
    match (&mut entry.item.value, entry.keyval) {
        (Toml::Array(items), None) => {
            items.push(element);
            Ok(position)
        }
        (Toml::Table(_) | Toml::Array(_), Some(_)) => Err(clash(Clash::InlineValueExtended)),
        _ => Err(clash(Clash::NotAnArrayOfTables)),
    }
}

/// The entry of the last part of `key`, a header with span `span`, that makes `value`, a new
/// table or array of tables.
fn header_entry(key: &Key, span: Range<usize>, value: Toml) -> Entry {
    Entry {
        key: key.last.name.clone(),
        key_span: key.last.span.clone(),
        item: Item::new(value, span),
        keyval: None,
    }
}

/// Where a key and its value are written.
#[derive(Clone, Copy)]
enum Within {
    /// On a line of their own, in a section.
    Section,
    /// In an inline table.
    InlineTable,
}

/// Adds `key`, with `item` as its value, to `table`, whose path is `base`. The key's line or
/// inline table entry starts at `start`. Its dotted parts make tables, or add to tables made by
/// dotted keys in the same section or inline table.
fn insert_keyval(
    mut table: &mut Table,
    base: &[String],
    key: &Key,
    start: usize,
    item: Item,
    within: Within,
) -> Result<(), Fail> {
    for (i, part) in key.tables.iter().enumerate() {
        let clash = |clash: Clash| clash.at(part, base, key.tables.iter().take(i + 1));
        let position = match table.position(&part.name) {
            Some(position) => position,
            None => table.push(Entry {
                key: part.name.clone(),
                key_span: part.span.clone(),
                item: Item::new(
                    Toml::Table(Table::with_origin(match within {
                        Within::Section => Origin::Dotted,
                        Within::InlineTable => Origin::InlineDotted,
                    })),
                    part.span.clone(),
                ),
                keyval: None,
            }),
        };
        let entry = table
            .entry_at(position)
            .expect("the table gave the position");
        table = match (&mut entry.item.value, entry.keyval) {
            (Toml::Table(sub), None) => {
                // The origin is put back unless the key clashes, which ends the parse.
                sub.origin = match (std::mem::take(&mut sub.origin), within) {
                    (Origin::InlineDotted, Within::InlineTable) => Origin::InlineDotted,
                    (Origin::Dotted | Origin::Implicit, Within::Section) => Origin::Dotted,
                    _ => return Err(clash(Clash::DuplicateTable)),
                };
                sub
            }
            (Toml::Table(_) | Toml::Array(_), Some(_)) => {
                return Err(clash(Clash::InlineValueExtended));
            }
            _ => return Err(clash(Clash::NotATable)),
        };
    }
    if table.contains_key(&key.last.name) {
        return Err(Clash::DuplicateKey.at(&key.last, base, key.parts()));
    }
    table.push(Entry {
        key: key.last.name.clone(),
        key_span: key.last.span.clone(),
        item,
        keyval: Some(start),
    });
    Ok(())
}

/// Whether `byte` may be in a bare key.
fn is_bare(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'-'
}

/// Whether `byte` may be in the text of a number, which [`number`] then checks.
fn is_number_byte(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'.' | b'+' | b'-')
}

/// The value of `digits`, which are ASCII decimal digits, at most nine of them.
fn decimal_digits(digits: &[u8]) -> u32 {
    digits
        .iter()
        .fold(0, |value, digit| value * 10 + u32::from(digit - b'0'))
}

/// The integer or float that `token` writes, or why it writes none.
fn number(token: &str) -> Result<Toml, ErrorKind> {
    let negative = token.starts_with('-');
    let unsigned = token.strip_prefix(['+', '-']).unwrap_or(token);
    let signed = unsigned.len() < token.len();
    match (unsigned, unsigned.get(..2)) {
        ("inf", _) => Ok(Toml::Float(if negative {
            f64::NEG_INFINITY
        } else {
            f64::INFINITY
        })),
        ("nan", _) => Ok(Toml::Float(if negative { -f64::NAN } else { f64::NAN })),
        (_, Some("0x")) => radix(unsigned, 16, signed),
        (_, Some("0o")) => radix(unsigned, 8, signed),
        (_, Some("0b")) => radix(unsigned, 2, signed),
        _ => decimal(token, unsigned),
    }
}

/// The integer that `text`, a hexadecimal, octal, or binary integer with its prefix, writes.
fn radix(text: &str, radix: u32, signed: bool) -> Result<Toml, ErrorKind> {
    let digits = text.get(2..).unwrap_or_default();
    let digits = (!signed)
        .then(|| without_underscores(digits, |byte| char::from(byte).is_digit(radix)))
        .flatten()
        .ok_or(ErrorKind::InvalidNumber)?;
    i64::from_str_radix(&digits, radix)
        .map(Toml::Integer)
        .map_err(|_| ErrorKind::IntegerOutOfRange)
}

/// The integer or float that `token`, a decimal number, writes. `unsigned` is `token` without
/// its sign.
fn decimal(token: &str, unsigned: &str) -> Result<Toml, ErrorKind> {
    let (mantissa, exponent) = match unsigned.split_once(['e', 'E']) {
        Some((mantissa, exponent)) => (mantissa, Some(exponent)),
        None => (unsigned, None),
    };
    let (integer, fraction) = match mantissa.split_once('.') {
        Some((integer, fraction)) => (integer, Some(fraction)),
        None => (mantissa, None),
    };
    let digits = without_underscores(integer, |byte| byte.is_ascii_digit())
        .ok_or(ErrorKind::InvalidNumber)?;
    if digits.len() > 1 && digits.starts_with('0') {
        return Err(ErrorKind::LeadingZero);
    }
    let text = token.replace('_', "");
    if fraction.is_none() && exponent.is_none() {
        return text
            .parse()
            .map(Toml::Integer)
            .map_err(|_| ErrorKind::IntegerOutOfRange);
    }
    let fraction_valid = fraction.is_none_or(|fraction| {
        without_underscores(fraction, |byte| byte.is_ascii_digit()).is_some()
    });
    let exponent_valid = exponent.is_none_or(|exponent| {
        let exponent = exponent.strip_prefix(['+', '-']).unwrap_or(exponent);
        without_underscores(exponent, |byte| byte.is_ascii_digit()).is_some()
    });
    if !(fraction_valid && exponent_valid) {
        return Err(ErrorKind::InvalidNumber);
    }
    // Every text that passed the checks above is one that `f64`'s parser reads, so the fallback
    // is never used.
    Ok(Toml::Float(text.parse().unwrap_or(f64::NAN)))
}

/// `text` without its underscores, if it is one or more digits that `is_digit` accepts, with each
/// underscore between two of them.
fn without_underscores(text: &str, is_digit: impl Fn(u8) -> bool) -> Option<String> {
    let valid = text
        .split('_')
        .all(|piece| !piece.is_empty() && piece.bytes().all(&is_digit));
    valid.then(|| text.replace('_', ""))
}
