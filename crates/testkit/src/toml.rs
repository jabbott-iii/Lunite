//! A generator of valid TOML 1.0.0 documents, which the tests of `lunaferra-toml` and the fuzzer
//! share. It writes every kind of key, value, header, comment, and line ending of the grammar, as
//! [TOML 1.0.0] gives them, under a depth limit of three that each section, table made by
//! dotted keys, array, and inline table counts against.
//!
//! Every document it writes is valid, which `crates/toml/tests/generated.rs` checks on 2,000 of
//! them. It names the key at each position of a table with a base and the position, such as `a3`
//! or `"my key3"`, so no two keys of a table are the same, and it writes headers in orders the
//! spec allows: a table before or after the tables inside it, and arrays of tables with tables
//! inside their last table.
//!
//! [TOML 1.0.0]: https://toml.io/en/v1.0.0

use crate::Source;
use crate::program::below;

/// How deep a generated document nests.
const DEPTH: u32 = 3;

/// The bases of key names. None ends in a digit, so a base and a position make a name that no
/// other position of the same table makes.
const BASES: [&str; 7] = ["a", "", "key", "my key", "é", "-x_", "tab\tkey"];

/// Pieces of basic strings, escapes included.
const BASIC: [&str; 14] = [
    "a",
    " ",
    "é",
    "\\\"",
    "\\\\",
    "\\n",
    "\\t",
    "\\b",
    "\\f",
    "\\r",
    "\\u00E9",
    "\\U0001F600",
    "'",
    "\t",
];

/// Pieces of literal strings, which have no escapes.
const LITERAL: [&str; 7] = ["a", " ", "é", "\"", "\\", "#", "\t"];

/// Pieces of comments.
const COMMENT: [&str; 7] = ["a", " ", "é", "\t", "#", "'\"", "😀"];

/// The spellings of the floats that have no digits.
const SPECIAL_FLOATS: [&str; 6] = ["inf", "+inf", "-inf", "nan", "+nan", "-nan"];

/// Generates a valid TOML 1.0.0 document from the choices of `source`.
///
/// Each loop goes on, and each optional part is added, only for a choice other than 0, so that a
/// choice of 0, which the property-test runner gives once a shrunk case's choices run out, ends
/// the document. A case that fails therefore shrinks toward the empty document.
///
/// # Examples
///
/// ```
/// use lunaferra_testkit::{Source, generate_toml};
///
/// // A seed writes the same document every time.
/// let document = generate_toml(&mut Source::from_seed(7));
/// assert_eq!(document, generate_toml(&mut Source::from_seed(7)));
/// ```
pub fn generate_toml(source: &mut Source) -> String {
    let mut generator = Generator {
        out: String::new(),
        newline: if source.below(4) == 1 { "\r\n" } else { "\n" },
    };
    let next = generator.keyvals(source, DEPTH, 0);
    generator.sections(source, DEPTH, &mut Vec::new(), next);
    if source.below(4) == 1 && generator.out.ends_with(generator.newline) {
        let len = generator.out.len() - generator.newline.len();
        generator.out.truncate(len);
    }
    generator.out
}

struct Generator {
    out: String,
    /// The document's line ending, `\n` or `\r\n`.
    newline: &'static str,
}

impl Generator {
    fn push(&mut self, text: &str) {
        self.out.push_str(text);
    }

    fn newline(&mut self) {
        self.out.push_str(self.newline);
    }

    /// Writes some of `pieces`, chosen by `source`.
    fn pieces(&mut self, source: &mut Source, pieces: &[&str]) {
        while source.below(3) != 0 {
            self.push(pieces[below(source, pieces.len())]);
        }
    }

    /// Writes blank lines, comment lines, and indentation, as may come before a key or a header.
    fn trivia(&mut self, source: &mut Source) {
        while source.below(4) == 1 {
            if source.below(2) == 1 {
                self.push("#");
                self.pieces(source, &COMMENT);
            }
            self.newline();
        }
        self.push(["", "  ", "\t"][below(source, 3)]);
    }

    /// Ends a line after a key and its value or a header, with a comment or without.
    fn line_end(&mut self, source: &mut Source) {
        self.push(["", " ", "\t "][below(source, 3)]);
        if source.below(3) == 1 {
            self.push("# ");
            self.pieces(source, &COMMENT);
        }
        self.newline();
    }

    /// Returns the name of the key at `position` in its table, written as a bare key, a basic
    /// string, or a literal string.
    fn key(source: &mut Source, position: usize) -> String {
        let name = format!("{}{position}", BASES[below(source, BASES.len())]);
        let bare = name
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'-');
        match source.below(3) {
            0 if bare => name,
            1 => format!("'{name}'"),
            _ => {
                let mut key = String::from("\"");
                for c in name.chars() {
                    if source.below(4) == 1 {
                        key.push_str(&format!("\\u{:04X}", u32::from(c)));
                    } else {
                        key.push(c);
                    }
                }
                key.push('"');
                key
            }
        }
    }

    /// A dot between two parts of a key, with whitespace around it or without.
    fn dot(source: &mut Source) -> &'static str {
        [".", " . ", "\t."][below(source, 3)]
    }

    /// Writes the keys of a section, from position `next`, and returns the next free position.
    fn keyvals(&mut self, source: &mut Source, depth: u32, mut next: usize) -> usize {
        while source.below(3) != 0 {
            self.keyval(source, depth, next, "");
            next += 1;
        }
        next
    }

    /// Writes the key at `position` of a table whose keys start with `prefix`: one key and its
    /// value, or the keys of a table that dotted keys make.
    fn keyval(&mut self, source: &mut Source, depth: u32, position: usize, prefix: &str) {
        let key = Self::key(source, position);
        if depth > 0 && source.below(4) == 1 {
            let prefix = format!("{prefix}{key}{}", Self::dot(source));
            let mut sub = 0;
            loop {
                self.keyval(source, depth - 1, sub, &prefix);
                sub += 1;
                if source.below(2) == 0 {
                    break;
                }
            }
        } else {
            self.trivia(source);
            self.push(prefix);
            self.push(&key);
            self.push(["=", " = ", " =\t"][below(source, 3)]);
            self.value(source, depth);
            self.line_end(source);
        }
    }

    /// Writes the sections of the tables inside the one whose header names `path`, from
    /// position `next`, and returns the next free position.
    fn sections(
        &mut self,
        source: &mut Source,
        depth: u32,
        path: &mut Vec<String>,
        mut next: usize,
    ) -> usize {
        if depth == 0 {
            return next;
        }
        while source.below(3) != 0 {
            path.push(Self::key(source, next));
            match source.below(4) {
                // A table, under its header.
                0 => {
                    self.header(source, path, false);
                    let next = self.keyvals(source, depth - 1, 0);
                    self.sections(source, depth - 1, path, next);
                }
                // An array of tables.
                1 => loop {
                    self.header(source, path, true);
                    let next = self.keyvals(source, depth - 1, 0);
                    self.sections(source, depth - 1, path, next);
                    if source.below(2) == 0 {
                        break;
                    }
                },
                // A table that only the headers of the tables inside it make.
                2 => {
                    self.sections(source, depth - 1, path, 0);
                }
                // A table whose header comes after the tables inside it.
                _ => {
                    let next = self.sections(source, depth - 1, path, 0);
                    self.header(source, path, false);
                    self.keyvals(source, depth - 1, next);
                }
            }
            path.pop();
            next += 1;
        }
        next
    }

    fn header(&mut self, source: &mut Source, path: &[String], array: bool) {
        self.trivia(source);
        self.push(if array { "[[" } else { "[" });
        let pad = ["", " "][below(source, 2)];
        self.push(pad);
        for (i, part) in path.iter().enumerate() {
            if i > 0 {
                self.push(Self::dot(source));
            }
            self.push(part);
        }
        self.push(pad);
        self.push(if array { "]]" } else { "]" });
        self.line_end(source);
    }

    fn value(&mut self, source: &mut Source, depth: u32) {
        let kinds = if depth > 0 { 10 } else { 8 };
        match source.below(kinds) {
            0 => {
                self.push("\"");
                self.pieces(source, &BASIC);
                self.push("\"");
            }
            1 => {
                self.push("'");
                self.pieces(source, &LITERAL);
                self.push("'");
            }
            2 => self.multi_line(source, "\"\"\"", &BASIC),
            3 => self.multi_line(source, "'''", &LITERAL),
            4 => self.integer(source),
            5 => self.float(source),
            6 => self.push(if source.below(2) == 1 {
                "true"
            } else {
                "false"
            }),
            7 => self.datetime(source),
            8 => self.array(source, depth - 1),
            _ => self.inline_table(source, depth - 1),
        }
    }

    /// Writes a multi-line string between `delimiter`s, of `pieces`, newlines, and runs of one or
    /// two quotes, which never follow each other, so no run of three ends the string early.
    fn multi_line(&mut self, source: &mut Source, delimiter: &str, pieces: &[&str]) {
        let quote = &delimiter[..1];
        let basic = quote == "\"";
        self.push(delimiter);
        if source.below(2) == 1 {
            self.newline();
        }
        let mut after_quote = false;
        while source.below(3) != 0 {
            match source.below(4) {
                0 => {
                    self.push(pieces[below(source, pieces.len())]);
                    after_quote = false;
                }
                1 => {
                    self.newline();
                    after_quote = false;
                }
                2 if !after_quote => {
                    let run = 1 + below(source, 2);
                    self.push(&quote.repeat(run));
                    after_quote = true;
                }
                _ if basic => {
                    // A backslash at the end of a line trims it and the whitespace after it.
                    self.push("\\");
                    self.push(["", " ", "\t"][below(source, 3)]);
                    self.newline();
                    self.push(["", "  "][below(source, 2)]);
                    after_quote = false;
                }
                _ => {}
            }
        }
        self.push(delimiter);
    }

    /// Writes digits from `alphabet`, at most `max`, with underscores between some of them. The
    /// first digit is from `first`.
    fn digits(&mut self, source: &mut Source, first: &[u8], alphabet: &[u8], max: usize) {
        self.out.push(char::from(first[below(source, first.len())]));
        let mut count = 1;
        while count < max && source.below(2) == 1 {
            if source.below(4) == 1 {
                self.out.push('_');
            }
            self.out
                .push(char::from(alphabet[below(source, alphabet.len())]));
            count += 1;
        }
    }

    fn sign(&mut self, source: &mut Source) {
        self.push(["", "+", "-"][below(source, 3)]);
    }

    /// Writes an integer in decimal, hexadecimal, octal, or binary, within 64 bits.
    fn integer(&mut self, source: &mut Source) {
        const DECIMAL: &[u8] = b"0123456789";
        match source.below(6) {
            0 => {
                self.sign(source);
                if source.below(3) == 0 {
                    self.push("0");
                } else {
                    self.digits(source, &DECIMAL[1..], DECIMAL, 18);
                }
            }
            1 => {
                self.push("0x");
                self.digits(
                    source,
                    b"0123456789abcdefABCDEF",
                    b"0123456789abcdefABCDEF",
                    15,
                );
            }
            2 => {
                self.push("0o");
                self.digits(source, b"01234567", b"01234567", 20);
            }
            3 => {
                self.push("0b");
                self.digits(source, b"01", b"01", 62);
            }
            4 => self.push("9223372036854775807"),
            _ => self.push("-9223372036854775808"),
        }
    }

    /// Writes a float: an integer part and a fraction, an exponent, or both, or `inf` or `nan`.
    fn float(&mut self, source: &mut Source) {
        const DECIMAL: &[u8] = b"0123456789";
        if source.below(5) == 1 {
            self.push(SPECIAL_FLOATS[below(source, SPECIAL_FLOATS.len())]);
            return;
        }
        self.sign(source);
        if source.below(3) == 0 {
            self.push("0");
        } else {
            self.digits(source, &DECIMAL[1..], DECIMAL, 6);
        }
        let fraction = source.below(3) != 0;
        if fraction {
            self.push(".");
            self.digits(source, DECIMAL, DECIMAL, 8);
        }
        if !fraction || source.below(2) == 1 {
            self.push(["e", "E"][below(source, 2)]);
            self.sign(source);
            self.digits(source, DECIMAL, DECIMAL, 2);
        }
    }

    fn two_digits(&mut self, value: usize) {
        self.push(&format!("{value:02}"));
    }

    fn time(&mut self, source: &mut Source) {
        self.two_digits(below(source, 24));
        self.push(":");
        self.two_digits(below(source, 60));
        self.push(":");
        // A leap second, 60, is a second the spec allows.
        self.two_digits(below(source, 61));
        if source.below(2) == 1 {
            // A fraction of a second has no underscores.
            self.push(".");
            loop {
                self.push(&below(source, 10).to_string());
                if source.below(2) == 0 {
                    break;
                }
            }
        }
    }

    /// Writes an offset date-time, a local date-time, a local date, or a local time.
    fn datetime(&mut self, source: &mut Source) {
        let kind = source.below(4);
        if kind == 3 {
            self.time(source);
            return;
        }
        self.push(&format!("{:04}", below(source, 10_000)));
        self.push("-");
        self.two_digits(1 + below(source, 12));
        self.push("-");
        self.two_digits(1 + below(source, 28));
        if kind == 2 {
            return;
        }
        self.push(["T", "t", " "][below(source, 3)]);
        self.time(source);
        if kind == 0 {
            match source.below(3) {
                0 => self.push("Z"),
                1 => self.push("z"),
                _ => {
                    self.push(["+", "-"][below(source, 2)]);
                    self.two_digits(below(source, 24));
                    self.push(":");
                    self.two_digits(below(source, 60));
                }
            }
        }
    }

    /// Writes whitespace, comments, and newlines, as an array allows between its values.
    fn array_trivia(&mut self, source: &mut Source) {
        while source.below(4) == 1 {
            self.push(["", " ", "  "][below(source, 3)]);
            if source.below(2) == 1 {
                self.push("#");
                self.pieces(source, &COMMENT);
            }
            self.newline();
        }
        self.push(["", " "][below(source, 2)]);
    }

    fn array(&mut self, source: &mut Source, depth: u32) {
        self.push("[");
        let mut first = true;
        while source.below(3) != 0 {
            if !first {
                self.push(",");
            }
            first = false;
            self.array_trivia(source);
            self.value(source, depth);
            self.array_trivia(source);
        }
        if !first && source.below(2) == 1 {
            self.push(",");
            self.array_trivia(source);
        }
        self.push("]");
    }

    fn inline_table(&mut self, source: &mut Source, depth: u32) {
        self.push("{");
        let mut position = 0;
        while source.below(3) != 0 {
            if position > 0 {
                self.push(",");
            }
            self.push(["", " "][below(source, 2)]);
            self.inline_keyval(source, depth, position, "");
            position += 1;
        }
        self.push(["", " "][below(source, 2)]);
        self.push("}");
    }

    /// Writes the entry at `position` of an inline table whose keys start with `prefix`: one key
    /// and its value, or the keys of a table that dotted keys make, separated by commas.
    fn inline_keyval(&mut self, source: &mut Source, depth: u32, position: usize, prefix: &str) {
        let key = Self::key(source, position);
        if depth > 0 && source.below(4) == 1 {
            let prefix = format!("{prefix}{key}{}", Self::dot(source));
            let mut sub = 0;
            loop {
                if sub > 0 {
                    self.push(", ");
                }
                self.inline_keyval(source, depth - 1, sub, &prefix);
                sub += 1;
                if source.below(2) == 0 {
                    break;
                }
            }
        } else {
            self.push(prefix);
            self.push(&key);
            self.push(["=", " = "][below(source, 2)]);
            self.value(source, depth);
        }
    }
}
