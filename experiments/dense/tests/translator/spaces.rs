//! Takes the optional spaces out of a script, which gives the variant without them.

/// Every operator of more than one character. A space stays where two neighbors would form one.
const LONG_MARKS: [&str; 25] = [
    "--", "**", "//", "<<", ">>", "<=", ">=", "==", "!=", "+=", "-=", "*=", "/=", "%=", "&=", "|=",
    "^=", "=>", "..", "?.", "?[", "??", "?=", "<<=", ">>=",
];

/// The script without comments, indentation, and optional spaces. Each line stays where it was.
pub(crate) fn without_optional_spaces(source: &str) -> String {
    let mut out = String::with_capacity(source.len());
    let mut at = 0;
    while let Some(next) = source[at..].chars().next() {
        let rest = &source[at..];
        if rest.starts_with("--") {
            at += rest.find('\n').unwrap_or(rest.len());
        } else if next == ' ' {
            at += rest.len() - rest.trim_start_matches(' ').len();
            if needs_space(&out, &source[at..]) {
                out.push(' ');
            }
        } else if matches!(next, '"' | '\'') {
            let is_raw = out.ends_with('r') && !out.trim_end_matches('r').ends_with(is_word);
            let length = string_length(rest, is_raw);
            out.push_str(&rest[..length]);
            at += length;
        } else {
            out.push(next);
            at += next.len_utf8();
        }
    }
    out
}

fn is_word(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_'
}

fn needs_space(before: &str, after: &str) -> bool {
    let (Some(last), Some(next)) = (before.chars().next_back(), after.chars().next()) else {
        return false;
    };
    // A line that starts with `-` and a space goes on from the line before.
    if last == '\n' || next == '\n' || after.starts_with("--") {
        return false;
    }
    if last == '-' && before[..before.len() - 1].ends_with('\n') {
        return true;
    }
    let is_prefix = matches!(last, 'r' | 'f') && matches!(next, '"' | '\'');
    let joined = format!("{last}{next}");
    (is_word(last) && is_word(next)) || is_prefix || LONG_MARKS.contains(&joined.as_str())
}

/// The length of the string that `text` starts with, whose fields may hold strings of their own.
fn string_length(text: &str, is_raw: bool) -> usize {
    let quote = &text[..1];
    let long = quote.repeat(3);
    let mark = if text.starts_with(&long) {
        long.as_str()
    } else {
        quote
    };
    let mut at = mark.len();
    while !text[at..].starts_with(mark) {
        let next = text[at..].chars().next().expect("a string that ends");
        if next == '\\' && !is_raw {
            at += 1 + text[at + 1..].chars().next().map_or(0, char::len_utf8);
        } else if next == '{' && !is_raw {
            at += field_length(&text[at..]);
        } else {
            at += next.len_utf8();
        }
    }
    at + mark.len()
}

/// The length of the field that `text` starts with, from its `{` to its `}`.
fn field_length(text: &str) -> usize {
    let mut depth = 0;
    let mut at = 0;
    while let Some(next) = text[at..].chars().next() {
        match next {
            '"' | '\'' => at += string_length(&text[at..], text[..at].ends_with('r')),
            _ => at += next.len_utf8(),
        }
        match next {
            '{' => depth += 1,
            '}' => depth -= 1,
            _ => {}
        }
        if depth == 0 {
            break;
        }
    }
    at
}

#[test]
fn keeps_each_space_that_separates_two_tokens() {
    let source =
        "x = 1\n  - 2 -- a comment\nif x in [1] and 0 < 1 { print(r \"a\", \"b  {x + 1}\") }\n";
    let wanted = "x=1\n- 2\nif x in[1]and 0<1{print(r \"a\",\"b  {x + 1}\")}\n";
    assert_eq!(without_optional_spaces(source), wanted);
}
