//! A test of the parser against RFC 8259's grammar itself: a recognizer that follows each rule of
//! the RFC's grammar literally, and shares nothing with the parser, says of every short document
//! whether it is valid, and the parser must agree. Each test also checks how many documents are
//! valid, which Python 3's `json` module gave on 2026-12-24, so a mistake in the recognizer shows.

use lunite_json::{ErrorKind, Limits, parse};

/// The set of places where a rule can end when it starts at one place, as a bit for each offset.
/// Every document here is shorter than 64 bytes.
type Ends = u64;

/// A rule of the grammar: the places where it can end in `text` when it starts at `at`.
type Rule = fn(text: &[u8], at: usize) -> Ends;

/// The places `ends` holds.
fn places(mut ends: Ends) -> impl Iterator<Item = usize> {
    std::iter::from_fn(move || {
        let at = ends.trailing_zeros();
        // Clears the lowest bit, the one at `at`.
        ends &= ends.checked_sub(1)?;
        usize::try_from(at).ok()
    })
}

/// One byte that `accept` takes.
fn byte(text: &[u8], at: usize, accept: impl Fn(u8) -> bool) -> Ends {
    match text.get(at) {
        Some(&byte) if accept(byte) => 1 << (at + 1),
        _ => 0,
    }
}

/// The rule `next` after each place in `ends`.
fn then(ends: Ends, next: impl Fn(usize) -> Ends) -> Ends {
    places(ends).fold(0, |all, at| all | next(at))
}

/// `rule`, any number of times.
fn many(at: usize, rule: impl Fn(usize) -> Ends) -> Ends {
    let mut ends: Ends = 1 << at;
    loop {
        let more = ends | then(ends, &rule);
        if more == ends {
            return ends;
        }
        ends = more;
    }
}

/// The bytes of `word`.
fn word(text: &[u8], at: usize, word: &[u8]) -> Ends {
    let found = text.get(at..).is_some_and(|rest| rest.starts_with(word));
    Ends::from(found) << (at + word.len())
}

/// `ws = *( %x20 / %x09 / %x0A / %x0D )`
fn ws(text: &[u8], at: usize) -> Ends {
    many(at, |at| byte(text, at, |byte| b" \t\n\r".contains(&byte)))
}

/// A structural character, such as `begin-array = ws %x5B ws`.
fn structural(text: &[u8], at: usize, character: u8) -> Ends {
    let ends = then(ws(text, at), |at| byte(text, at, |byte| byte == character));
    then(ends, |at| ws(text, at))
}

/// `value = false / null / true / object / array / number / string`
fn value(text: &[u8], at: usize) -> Ends {
    word(text, at, b"false")
        | word(text, at, b"null")
        | word(text, at, b"true")
        | list(text, at, *b"{}", member)
        | list(text, at, *b"[]", value)
        | number(text, at)
        | string(text, at)
}

/// `begin [ item *( value-separator item ) ] end`, as `object` and `array` are.
fn list(text: &[u8], at: usize, [begin, end]: [u8; 2], item: Rule) -> Ends {
    let open = structural(text, at, begin);
    let first = then(open, |at| item(text, at));
    let items = then(first, |at| {
        many(at, |at| {
            then(structural(text, at, b','), |at| item(text, at))
        })
    });
    then(open | items, |at| structural(text, at, end))
}

/// `member = string name-separator value`
fn member(text: &[u8], at: usize) -> Ends {
    let name = then(string(text, at), |at| structural(text, at, b':'));
    then(name, |at| value(text, at))
}

/// `number = [ minus ] int [ frac ] [ exp ]`
fn number(text: &[u8], at: usize) -> Ends {
    let digit = |at| byte(text, at, |byte| byte.is_ascii_digit());
    let digits = |at| then(digit(at), |at| many(at, digit));
    let minus = 1 << at | word(text, at, b"-");
    let int = then(minus, |at| {
        let nonzero = byte(text, at, |byte| matches!(byte, b'1'..=b'9'));
        word(text, at, b"0") | then(nonzero, |at| many(at, digit))
    });
    let frac = int | then(then(int, |at| word(text, at, b".")), digits);
    let e = then(frac, |at| {
        byte(text, at, |byte| byte == b'e' || byte == b'E')
    });
    let sign = e | then(e, |at| byte(text, at, |byte| byte == b'-' || byte == b'+'));
    frac | then(sign, digits)
}

/// `string = quotation-mark *char quotation-mark`
fn string(text: &[u8], at: usize) -> Ends {
    let hex = |at| byte(text, at, |byte| byte.is_ascii_hexdigit());
    let char = |at| {
        let unescaped = byte(text, at, |byte| {
            byte >= 0x20 && byte != b'"' && byte != b'\\'
        });
        let escape = word(text, at, b"\\");
        let short = then(escape, |at| {
            byte(text, at, |byte| b"\"\\/bfnrt".contains(&byte))
        });
        let unicode = then(escape, |at| word(text, at, b"u"));
        unescaped | short | then(then(then(then(unicode, hex), hex), hex), hex)
    };
    let body = then(word(text, at, b"\""), |at| many(at, char));
    then(body, |at| word(text, at, b"\""))
}

/// Whether `text` is a `JSON-text = ws value ws`.
fn valid(text: &[u8]) -> bool {
    let value = then(ws(text, 0), |at| value(text, at));
    then(value, |at| ws(text, at)) >> text.len() & 1 == 1
}

/// Whether the parser takes `text`. An error for something that the grammar allows, and the crate
/// refuses, counts as taking it.
fn taken(text: &[u8]) -> bool {
    match parse(text, &Limits::default()) {
        Ok(_) => true,
        Err(error) => matches!(
            error.kind(),
            ErrorKind::DuplicateKey { .. }
                | ErrorKind::NumberOutOfRange
                | ErrorKind::UnpairedSurrogate
        ),
    }
}

/// Checks every document of up to `len` of `pieces`, and returns how many are valid.
fn agree(pieces: &[&str], len: u32) -> usize {
    let mut valid_count = 0;
    for len in 0..=len {
        for mut index in 0..pieces.len().pow(len) {
            let mut text = String::new();
            for _ in 0..len {
                text.push_str(pieces[index % pieces.len()]);
                index /= pieces.len();
            }
            let valid = valid(text.as_bytes());
            assert_eq!(taken(text.as_bytes()), valid, "{text:?}");
            valid_count += usize::from(valid);
        }
    }
    valid_count
}

#[test]
fn agrees_with_the_grammar_on_every_short_document_of_brackets_and_values() {
    let pieces = ["[", "]", "{", "}", ",", ":", "\"\"", "\"a\"", "0", " "];
    assert_eq!(agree(&pieces, 5), 160);
}

#[test]
fn agrees_with_the_grammar_on_every_short_number() {
    let pieces = ["0", "1", "9", "-", "+", ".", "e", "E", " "];
    assert_eq!(agree(&pieces, 5), 2_439);
}

#[test]
fn agrees_with_the_grammar_on_every_short_string() {
    let pieces = ["\"", "\\", "u", "00", "d", "n", "é", "\n", "/"];
    assert_eq!(agree(&pieces, 5), 430);
}

#[test]
fn agrees_with_the_grammar_on_every_short_document_of_names() {
    let pieces = ["true", "false", "null", "t", "l", "N", ",", "[", "]", "\t"];
    assert_eq!(agree(&pieces, 5), 128);
}
