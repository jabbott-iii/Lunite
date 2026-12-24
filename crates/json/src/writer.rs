//! The writer: [`write`] turns a [`Json`] into a document on one line, so the same value gives the
//! same bytes on every platform.

use crate::Json;

/// Writes `value` as a JSON document on one line, with no space between its parts.
///
/// An object's keys come in their order. In a string, `"`, `\`, and the control characters from
/// U+0000 to U+001F are escaped, and every other character stands for itself, so no line break is
/// ever in the result. A number is written with the fewest digits that read back the same: as an
/// integer or a decimal, or with an exponent when it is below 10⁻⁷ or from 10²¹ up. JSON has no
/// infinity or NaN, so [`Json::Number`] holding one is written as `null`, as JavaScript's
/// `JSON.stringify` writes it.
///
/// Parsing the result gives back `value`, for each value that [`parse`](crate::parse) can give: one
/// whose numbers are finite, whose objects have no key twice, and whose length and depth the
/// parser's limits allow. The writer calls itself for each array and object, as dropping a value
/// does, so a value that a program nests too deep for its stack can be neither written nor dropped.
///
/// # Examples
///
/// ```
/// use lunite_json::{Json, write};
///
/// let value = Json::Object(vec![
///     ("text".to_owned(), Json::String("two\nlines".to_owned())),
///     ("sizes".to_owned(), Json::Array(vec![Json::Number(1.0), Json::Number(0.5)])),
/// ]);
/// assert_eq!(write(&value), r#"{"text":"two\nlines","sizes":[1,0.5]}"#);
/// ```
#[must_use]
pub fn write(value: &Json) -> String {
    let mut out = String::new();
    write_value(value, &mut out);
    out
}

fn write_value(value: &Json, out: &mut String) {
    match value {
        Json::Null => out.push_str("null"),
        Json::Bool(bool) => out.push_str(if *bool { "true" } else { "false" }),
        Json::Number(number) => write_number(*number, out),
        Json::String(string) => write_string(string, out),
        Json::Array(items) => {
            out.push('[');
            for (i, item) in items.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                write_value(item, out);
            }
            out.push(']');
        }
        Json::Object(members) => {
            out.push('{');
            for (i, (key, value)) in members.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                write_string(key, out);
                out.push(':');
                write_value(value, out);
            }
            out.push('}');
        }
    }
}

/// Writes `number` with the fewest digits that read back the same, which Rust's formatting gives,
/// with an exponent where the digits alone would need many zeros.
fn write_number(number: f64, out: &mut String) {
    let magnitude = number.abs();
    let text = if !number.is_finite() {
        String::from("null")
    } else if magnitude != 0.0 && !(1e-7..1e21).contains(&magnitude) {
        format!("{number:e}")
    } else {
        number.to_string()
    };
    out.push_str(&text);
}

fn write_string(string: &str, out: &mut String) {
    out.push('"');
    for character in string.chars() {
        match character {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\u{8}' => out.push_str("\\b"),
            '\t' => out.push_str("\\t"),
            '\n' => out.push_str("\\n"),
            '\u{c}' => out.push_str("\\f"),
            '\r' => out.push_str("\\r"),
            '\0'..='\u{1f}' => out.push_str(&format!("\\u{:04x}", u32::from(character))),
            character => out.push(character),
        }
    }
    out.push('"');
}
