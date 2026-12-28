//! Reads a script's text as tokens, the fields of its strings included.

use crate::error::TOO_DEEP;
use crate::{Error, Spelling};

/// A token, and what the parser needs to know about the space around it.
#[derive(Clone, Debug)]
pub(crate) struct Token {
    pub(crate) kind: TokenKind,
    pub(crate) line: u32,
    /// The column of its first character, from 1, when it is the first on its line.
    pub(crate) column: u32,
    /// Whether it is the first token on its line.
    pub(crate) first: bool,
    /// Whether white space follows it.
    pub(crate) spaced: bool,
    /// Whether the spelling with symbols wrote this word as a symbol.
    pub(crate) symbol: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum TokenKind {
    Name(String),
    /// A reserved word.
    Word(&'static str),
    /// An operator or a bracket.
    Mark(&'static str),
    Number(String),
    String(Vec<Part>),
    End,
}

/// A part of a string's token, whose fields the parser hasn't read yet.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Part {
    /// Text, escaped as today's Lunite writes it between double quotes.
    Text(String),
    Field(RawField),
}

#[derive(Clone, Debug)]
pub(crate) struct RawField {
    pub(crate) tokens: Vec<Token>,
    /// The source text, escaped, when `=` asks to show it.
    pub(crate) shown: Option<String>,
    pub(crate) repr: bool,
    pub(crate) spec: Option<Vec<Part>>,
}

impl PartialEq for RawField {
    fn eq(&self, _: &Self) -> bool {
        false
    }
}

impl Token {
    pub(crate) fn is_mark(&self, mark: &str) -> bool {
        matches!(self.kind, TokenKind::Mark(found) if found == mark)
    }

    pub(crate) fn is_word(&self, word: &str) -> bool {
        matches!(self.kind, TokenKind::Word(found) if found == word)
    }

    /// The token as an error names it.
    pub(crate) fn text(&self) -> String {
        match &self.kind {
            TokenKind::Name(text) | TokenKind::Number(text) => format!("'{text}'"),
            TokenKind::Word(text) | TokenKind::Mark(text) => format!("'{text}'"),
            TokenKind::String(_) => "'\"'".to_owned(),
            TokenKind::End => "the end".to_owned(),
        }
    }

    /// Whether a value can end with this token.
    fn ends_value(&self) -> bool {
        match self.kind {
            TokenKind::Name(_) | TokenKind::Number(_) | TokenKind::String(_) => true,
            TokenKind::Word(word) => matches!(word, "nil" | "true" | "false"),
            TokenKind::Mark(mark) => matches!(mark, ")" | "]" | "}" | "?"),
            TokenKind::End => false,
        }
    }
}

const WORDS: [&str; 21] = [
    "and", "break", "catch", "continue", "else", "false", "fn", "for", "global", "if", "in", "is",
    "match", "nil", "nonlocal", "not", "or", "return", "true", "try", "while",
];

/// The operators and brackets, each before any that it starts with.
const MARKS: [&str; 52] = [
    "**=", "//=", "<<=", ">>=", "??=", "...", "=>", "**", "//", "<<", ">>", "<=", ">=", "==", "!=",
    "+=", "-=", "*=", "/=", "%=", "&=", "|=", "^=", "??", "?.", "?[", "..", "(", ")", "[", "]",
    "{", "}", ",", ";", ":", "=", "+", "-", "*", "/", "%", "&", "|", "^", "~", "#", "<", ">", ".",
    "?", "'",
];

/// The symbols that stand for a word, in the spelling that has them.
const SYMBOLS: [(&str, &str); 11] = [
    ("@@", "while"),
    ("%%", "match"),
    ("!<", "break"),
    ("!>", "continue"),
    ("&&", "and"),
    ("||", "or"),
    ("\\", "fn"),
    ("$", "return"),
    ("@", "for"),
    ("?", "if"),
    ("!", "not"),
];

/// The deepest that strings may nest in the fields of others, so that no script overflows the
/// stack.
const MAX_FIELDS: u32 = 20;

/// Reads every token of a script.
pub(crate) fn read(source: &str, spelling: Spelling) -> Result<Vec<Token>, Error> {
    let mut reader = Reader {
        source,
        spelling,
        at: 0,
        line: 1,
        line_start: 0,
        first: true,
        fields: 0,
        after_fn: false,
        open: Vec::new(),
        starts_body: false,
    };
    let mut tokens = Vec::new();
    loop {
        reader.space(&mut tokens)?;
        if reader.at == source.len() {
            tokens.push(reader.token(TokenKind::End, reader.at));
            return Ok(tokens);
        }
        let token = reader.next(tokens.last())?;
        tokens.push(token);
    }
}

struct Reader<'a> {
    source: &'a str,
    spelling: Spelling,
    at: usize,
    line: u32,
    line_start: usize,
    /// Whether the next token is the first on its line.
    first: bool,
    /// How many fields, each in a string of the one before, hold the next token.
    fields: u32,
    /// Whether the next `(` opens a function's parameters.
    after_fn: bool,
    /// For each open bracket, whether it opens a function's parameters.
    open: Vec<bool>,
    /// Whether the last token ends a function's parameters, so that the next one starts its body.
    starts_body: bool,
}

impl Reader<'_> {
    fn rest(&self) -> &str {
        &self.source[self.at..]
    }

    fn peek(&self) -> Option<char> {
        self.rest().chars().next()
    }

    fn error(&self, message: impl Into<String>) -> Error {
        Error::new(self.line, message)
    }

    /// A token that starts at `start`, on the current line.
    fn token(&self, kind: TokenKind, start: usize) -> Token {
        // Only the first token's column has a meaning, and to count each would take a
        // time that grows with the square of the line's length.
        let line_start = if self.first { self.line_start } else { start };
        let before = self.source[line_start..start].chars().count();
        Token {
            kind,
            line: self.line,
            column: u32::try_from(before).unwrap_or(u32::MAX).saturating_add(1),
            first: self.first,
            spaced: false,
            symbol: false,
        }
    }

    fn new_line(&mut self) {
        self.line += 1;
        self.line_start = self.at;
        self.first = true;
    }

    /// Skips white space and comments, and tells the last token that space follows it.
    fn space(&mut self, tokens: &mut [Token]) -> Result<(), Error> {
        while let Some(c) = self.peek() {
            if c == '\n' {
                self.at += 1;
                self.new_line();
            } else if c.is_ascii_whitespace() {
                self.at += 1;
            } else if self.rest().starts_with("--") {
                if self.rest().starts_with("--[[") {
                    return Err(
                        self.error("there are no block comments: start each line with `--`")
                    );
                }
                self.at += self.rest().find('\n').unwrap_or(self.rest().len());
            } else {
                break;
            }
            if let Some(last) = tokens.last_mut() {
                last.spaced = true;
            }
        }
        Ok(())
    }

    /// Reads the token at the current position, which holds no white space.
    fn next(&mut self, before: Option<&Token>) -> Result<Token, Error> {
        let start = self.at;
        let c = self.peek().unwrap_or('\0');
        let quotes = |c| c == '"' || (c == '\'' && self.spelling != Spelling::Symbols);
        let after = self.rest().chars().nth(1).unwrap_or('\0');
        let token = if quotes(c) || (c == 'r' && quotes(after)) {
            let mut token = self.token(TokenKind::End, start);
            self.first = false;
            token.kind = TokenKind::String(self.string()?);
            token
        } else if c.is_ascii_alphabetic() || c == '_' {
            let length = self.word_length();
            self.at += length;
            let text = &self.source[start..self.at];
            if text == "f" && self.peek().is_some_and(quotes) {
                return Err(self
                    .error("a string needs no `f` before it")
                    .hint("every string holds fields, so write the string alone"));
            }
            match WORDS.iter().find(|word| **word == text) {
                Some(word) => self.token(TokenKind::Word(word), start),
                None => self.token(TokenKind::Name(text.to_owned()), start),
            }
        } else if c.is_ascii_digit() {
            self.number()?;
            self.token(
                TokenKind::Number(self.source[start..self.at].to_owned()),
                start,
            )
        } else {
            self.mark(before)?
        };
        self.first = false;
        self.starts_body = false;
        match token.kind {
            TokenKind::Word("fn") => self.after_fn = true,
            TokenKind::Mark("(" | "[" | "{" | "?[") => {
                self.open.push(std::mem::take(&mut self.after_fn));
            }
            TokenKind::Mark(")" | "]" | "}") => {
                self.starts_body = self.open.pop().unwrap_or(false);
            }
            _ => {}
        }
        Ok(token)
    }

    fn word_length(&self) -> usize {
        let rest = self.rest();
        rest.find(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
            .unwrap_or(rest.len())
    }

    fn digits(&mut self) {
        while self.peek().is_some_and(|c| c.is_ascii_digit()) {
            self.at += 1;
        }
    }

    fn number(&mut self) -> Result<(), Error> {
        let start = self.at;
        if self.rest().starts_with("0x") || self.rest().starts_with("0X") {
            self.at += 2;
            let digits = self.at;
            while self.peek().is_some_and(|c| c.is_ascii_hexdigit()) {
                self.at += 1;
            }
            if self.at == digits {
                return Err(self.error("a number after `0x` needs a digit"));
            }
        } else {
            self.digits();
            let mut rest = self.rest().chars();
            if rest.next() == Some('.') && rest.next().is_some_and(|c| c.is_ascii_digit()) {
                self.at += 1;
                self.digits();
            }
            let exponent = self.rest().strip_prefix(['e', 'E']).map(|rest| {
                let signed = rest.starts_with(['+', '-']);
                (
                    1 + usize::from(signed),
                    rest[usize::from(signed)..].starts_with(|c: char| c.is_ascii_digit()),
                )
            });
            if let Some((length, true)) = exponent {
                self.at += length;
                self.digits();
            }
        }
        if self.word_length() > 0 {
            let end = self.at + self.word_length();
            return Err(self.error(format!("malformed number '{}'", &self.source[start..end])));
        }
        Ok(())
    }

    /// Reads an operator, a bracket, or a symbol that stands for a word.
    fn mark(&mut self, before: Option<&Token>) -> Result<Token, Error> {
        let start = self.at;
        let operand =
            self.first || self.starts_body || before.is_none_or(|token| !token.ends_value());
        if self.spelling == Spelling::Symbols {
            for prefix in ["+/", "</", ">/"] {
                if operand && self.rest().starts_with(prefix) {
                    self.at += 2;
                    return Ok(self.token(TokenKind::Mark(prefix), start));
                }
            }
            if self.rest().starts_with("?'") {
                self.at += 2;
                return Ok(self.token(TokenKind::Mark("?'"), start));
            }
            let symbol = SYMBOLS.iter().find(|(symbol, _)| {
                self.rest().starts_with(symbol)
                    && (*symbol != "?" || operand)
                    && !self.rest().starts_with("!=")
            });
            if let Some((symbol, word)) = symbol {
                self.at += symbol.len();
                let mut token = self.token(TokenKind::Word(word), start);
                token.symbol = true;
                return Ok(token);
            }
        }
        match MARKS.iter().find(|mark| self.rest().starts_with(**mark)) {
            Some(mark) => {
                self.at += mark.len();
                Ok(self.token(TokenKind::Mark(mark), start))
            }
            None => {
                let c = self.peek().unwrap_or('\0');
                let error = self.error(format!("unexpected symbol '{c}'"));
                Err(match c {
                    '!' if self.rest().starts_with('!') => error.hint("write `not x` for `!x`"),
                    _ => error,
                })
            }
        }
    }

    /// Reads a string from its first quotation mark, or the `r` before it.
    fn string(&mut self) -> Result<Vec<Part>, Error> {
        let raw = self.rest().starts_with('r');
        self.at += usize::from(raw);
        let quote = &self.source[self.at..=self.at];
        let long = self.rest().starts_with(&quote.repeat(3));
        let close = quote.repeat(if long { 3 } else { 1 });
        self.at += close.len();
        if long && self.rest().starts_with('\n') {
            self.at += 1;
            self.new_line();
            self.first = false;
        }
        let mut parts = Vec::new();
        let mut text = String::new();
        loop {
            let Some(c) = self.peek() else {
                return Err(self.error("unfinished string"));
            };
            if self.rest().starts_with(&close) {
                self.at += close.len();
                break;
            }
            match c {
                '\n' if !long => return Err(self.error("unfinished string")),
                '\\' if !raw => self.escape(&mut text)?,
                '{' if !raw => {
                    if !text.is_empty() {
                        parts.push(Part::Text(std::mem::take(&mut text)));
                    }
                    self.at += 1;
                    parts.push(Part::Field(self.field()?));
                }
                _ => {
                    push_escaped(&mut text, c);
                    self.at += c.len_utf8();
                    if c == '\n' {
                        self.new_line();
                        self.first = false;
                    }
                }
            }
        }
        if !text.is_empty() || parts.is_empty() {
            parts.push(Part::Text(text));
        }
        Ok(parts)
    }

    /// Reads an escape. Today's Lunite reads the same ones, apart from `\{` and `\}`.
    fn escape(&mut self, text: &mut String) -> Result<(), Error> {
        let escape = self.rest()[1..].chars().next().unwrap_or('\0');
        let length = match escape {
            '{' | '}' | '\'' => {
                text.push(escape);
                self.at += 2;
                return Ok(());
            }
            '\n' => {
                text.push_str("\\n");
                self.at += 2;
                self.new_line();
                self.first = false;
                return Ok(());
            }
            'z' => {
                self.at += 2;
                while let Some(c) = self.peek().filter(char::is_ascii_whitespace) {
                    self.at += 1;
                    if c == '\n' {
                        self.new_line();
                        self.first = false;
                    }
                }
                return Ok(());
            }
            'a' | 'b' | 'f' | 'n' | 'r' | 't' | 'v' | '\\' | '"' => 2,
            'x' | 'u' | '0'..='9' => {
                numeric_escape(&self.rest()[1..]).map_or(0, |length| length + 1)
            }
            _ => 0,
        };
        match self
            .rest()
            .get(..length)
            .filter(|escape| !escape.is_empty())
        {
            Some(escape) => {
                text.push_str(escape);
                self.at += length;
                Ok(())
            }
            None => Err(self.error(format!("invalid escape sequence '\\{escape}'"))),
        }
    }

    /// Reads a field, from after its `{` to after its `}`.
    fn field(&mut self) -> Result<RawField, Error> {
        if self.fields == MAX_FIELDS {
            return Err(self.error(TOO_DEEP));
        }
        self.fields += 1;
        let field = self.field_within_limit();
        self.fields -= 1;
        field.map_err(Error::in_field)
    }

    fn field_within_limit(&mut self) -> Result<RawField, Error> {
        let start = self.at;
        let mut tokens: Vec<Token> = Vec::new();
        let mut depth = 0_u32;
        loop {
            self.space(&mut tokens)?;
            let rest = self.rest();
            let shows = ["=}", "=:", "=!r}", "=!r:"];
            if depth == 0
                && (rest.starts_with(['}', ':'])
                    || ["!r}", "!r:"]
                        .iter()
                        .chain(&shows)
                        .any(|end| rest.starts_with(end)))
            {
                break;
            }
            if rest.is_empty() {
                return Err(self.error("unfinished string"));
            }
            let token = self.next(tokens.last())?;
            match token.kind {
                TokenKind::Mark("(" | "[" | "{" | "?[") => depth += 1,
                TokenKind::Mark(")" | "]" | "}") => depth = depth.saturating_sub(1),
                _ => {}
            }
            tokens.push(token);
        }
        match tokens.as_slice() {
            [] => {
                return Err(self
                    .error("a field in a string is empty")
                    .hint("write a brace of the text as `\\{`"));
            }
            [only] if matches!(only.kind, TokenKind::String(_)) => {
                return Err(self
                    .error("a field in a string holds only a string")
                    .hint("write a brace of the text as `\\{`, or a raw string, `r\"…\"`"));
            }
            _ => {}
        }
        let shown = self.rest().starts_with('=').then(|| {
            let mut text = String::new();
            self.source[start..=self.at]
                .chars()
                .for_each(|c| push_escaped(&mut text, c));
            text
        });
        self.at += usize::from(shown.is_some());
        let repr = self.rest().starts_with('!');
        self.at += if repr { 2 } else { 0 };
        let spec = self
            .rest()
            .starts_with(':')
            .then(|| self.spec())
            .transpose()?;
        self.at += 1;
        let end = self.token(TokenKind::End, self.at);
        tokens.push(end);
        Ok(RawField {
            tokens,
            shown,
            repr,
            spec,
        })
    }

    /// Reads a format spec, from its `:` to before the field's `}`.
    fn spec(&mut self) -> Result<Vec<Part>, Error> {
        self.at += 1;
        let mut parts = Vec::new();
        let mut text = String::new();
        loop {
            match self.peek() {
                Some('}') => break,
                Some('{') => {
                    if !text.is_empty() {
                        parts.push(Part::Text(std::mem::take(&mut text)));
                    }
                    self.at += 1;
                    parts.push(Part::Field(self.field()?));
                }
                None | Some('\n') => return Err(self.error("unfinished string")),
                Some(c) => {
                    push_escaped(&mut text, c);
                    self.at += c.len_utf8();
                }
            }
        }
        if !text.is_empty() || parts.is_empty() {
            parts.push(Part::Text(text));
        }
        Ok(parts)
    }
}

/// The length of an escape such as `x41`, `u{e9}`, or `233`, when a string can hold its number.
fn numeric_escape(text: &str) -> Option<usize> {
    let (digits, radix, most, around) = if let Some(rest) = text.strip_prefix('x') {
        (rest.get(..2)?, 16, 0xff, 1)
    } else if let Some(rest) = text.strip_prefix("u{") {
        (rest.split_once('}')?.0, 16, 0x7fff_ffff, 3)
    } else {
        let count = text.bytes().take(3).take_while(u8::is_ascii_digit).count();
        (&text[..count], 10, 0xff, 0)
    };
    // `from_str_radix` also reads a sign, which an escape can't have.
    let is_number = digits.bytes().all(|digit| digit.is_ascii_hexdigit());
    let number = u32::from_str_radix(digits, radix).ok()?;
    (is_number && number <= most).then_some(digits.len() + around)
}

/// Adds a character to text that will stand between double quotes in today's Lunite.
fn push_escaped(text: &mut String, c: char) {
    match c {
        '\n' => text.push_str("\\n"),
        '\\' => text.push_str("\\\\"),
        '"' => text.push_str("\\\""),
        c if c.is_ascii_control() => text.push_str(&format!("\\x{:02x}", u32::from(c))),
        c => text.push(c),
    }
}
