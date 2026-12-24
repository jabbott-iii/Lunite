//! A generator of valid JSON documents, which the tests of `lunite-json` and the fuzzer share. It
//! writes every kind of value, escape, number, and whitespace of the grammar, as [RFC 8259] gives
//! them, with arrays and objects at most three levels deep.
//!
//! Every document it writes is valid, which `crates/json/tests/generated.rs` checks on 5,000 of
//! them. It names the key at each position of an object with a base and the position, such as `a3`
//! or `"my key3"`, so no two keys of an object are the same, and it writes `\u` escapes only for
//! characters and whole surrogate pairs.
//!
//! [RFC 8259]: https://www.rfc-editor.org/rfc/rfc8259

use crate::Source;
use crate::program::below;

/// How deep a generated document nests.
const DEPTH: u32 = 3;

/// The bases of key names, as they are written between quotes. None ends in a digit, so a base
/// and a position make a name that no other position of the same object makes.
const BASES: [&str; 7] = ["a", "", "key", "my key", "é", "\\u0061", "tab\\tkey"];

/// Pieces of strings, escapes included.
const PIECES: [&str; 19] = [
    "a",
    " ",
    "é",
    "😀",
    "\u{7f}",
    "\u{2028}",
    "'",
    "\\\"",
    "\\\\",
    "\\/",
    "\\b",
    "\\f",
    "\\n",
    "\\r",
    "\\t",
    "\\u0000",
    "\\u00E9",
    "\\u20ac",
    "\\ud83D\\uDe00",
];

/// Generates a valid JSON document from the choices of `source`.
///
/// Each loop goes on, and each optional part is added, only for a choice other than 0, so that a
/// choice of 0, which the property-test runner gives once a shrunk case's choices run out, ends
/// the document. A case that fails therefore shrinks toward the document `null`.
///
/// # Examples
///
/// ```
/// use lunite_testkit::{Source, generate_json};
///
/// // A seed writes the same document every time.
/// let document = generate_json(&mut Source::from_seed(7));
/// assert_eq!(document, generate_json(&mut Source::from_seed(7)));
/// ```
pub fn generate_json(source: &mut Source) -> String {
    let mut out = String::new();
    space(source, &mut out);
    value(source, DEPTH, &mut out);
    space(source, &mut out);
    out
}

/// Writes whitespace, or none.
fn space(source: &mut Source, out: &mut String) {
    while source.below(4) == 1 {
        out.push_str([" ", "\n", "\t", "\r\n"][below(source, 4)]);
    }
}

/// Writes a value with at most `depth` levels of arrays and objects.
fn value(source: &mut Source, depth: u32, out: &mut String) {
    let kinds = if depth > 0 { 7 } else { 5 };
    match source.below(kinds) {
        0 => out.push_str("null"),
        1 => out.push_str("true"),
        2 => out.push_str("false"),
        3 => number(source, out),
        4 => {
            out.push('"');
            pieces(source, out);
            out.push('"');
        }
        5 => list(source, ['[', ']'], out, |source, _, out| {
            value(source, depth - 1, out);
        }),
        _ => list(source, ['{', '}'], out, |source, position, out| {
            let base = BASES[below(source, BASES.len())];
            out.push_str(&format!("\"{base}{position}\""));
            space(source, out);
            out.push(':');
            space(source, out);
            value(source, depth - 1, out);
        }),
    }
}

/// Writes some of the pieces of strings.
fn pieces(source: &mut Source, out: &mut String) {
    while source.below(4) != 0 {
        out.push_str(PIECES[below(source, PIECES.len())]);
    }
}

/// Writes an array or an object between `brackets`, with `item` for the one at each position.
fn list(
    source: &mut Source,
    [open, close]: [char; 2],
    out: &mut String,
    item: impl Fn(&mut Source, usize, &mut String),
) {
    out.push(open);
    space(source, out);
    let mut position = 0;
    while source.below(4) != 0 {
        if position > 0 {
            out.push(',');
            space(source, out);
        }
        item(source, position, out);
        space(source, out);
        position += 1;
    }
    out.push(close);
}

/// Writes a number of any form, with an exponent of at most two digits, so that an `f64` holds it.
fn number(source: &mut Source, out: &mut String) {
    if source.below(3) == 1 {
        out.push('-');
    }
    let bound = [10, 1_000, u64::MAX][below(source, 3)];
    out.push_str(&source.below(bound).to_string());
    if source.below(3) == 1 {
        out.push('.');
        digits(source, 17, out);
    }
    if source.below(3) == 1 {
        out.push_str(["e", "E", "e+", "E-", "e-"][below(source, 5)]);
        digits(source, 2, out);
    }
}

/// Writes from one digit to `most` of them, which may start with zeros.
fn digits(source: &mut Source, most: u64, out: &mut String) {
    for _ in 0..=source.below(most) {
        out.push_str(&source.below(10).to_string());
    }
}
