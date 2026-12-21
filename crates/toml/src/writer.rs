//! The writer: [`write`] turns a [`Table`] into a document in one fixed layout, so the same table
//! gives the same bytes on every platform, as the lock file needs.

use crate::{Table, Toml};

/// Writes `table` as a TOML document in the writer's one layout.
///
/// Each table's keys come in their order, the keys with plain values first and then its tables
/// and arrays of tables, each under its header. A table gets a header only when it has a key with
/// a plain value or no keys at all; a nonempty array whose items are all tables is written as an
/// array of tables, one `[[name]]` section for each. A blank line comes before each header.
///
/// Values are written on one line, except an array that is a section's key's value and holds
/// something, which gets a line for each item, indented two spaces and followed by a comma.
/// Strings are basic strings in double quotes, with the escapes TOML requires and no others;
/// integers are decimal; floats are in the shortest form that reads back the same, with an
/// exponent below 10⁻⁷ and from 10²¹ up; dates and times are as [`Datetime`](crate::Datetime)
/// writes them; and keys are bare when they can be, and basic strings otherwise.
///
/// Parsing the result gives back a table equal to `table`, as long as the parser's limits allow
/// its length and depth.
///
/// # Examples
///
/// ```
/// use lunaferra_toml::{Limits, Table, Toml, parse, write};
///
/// let source = "version = 1\n[[package]]\nname='json'\ndependencies=['util']\n";
/// let table = parse(source.as_bytes(), &Limits::default())?;
/// let written = write(&table);
/// assert_eq!(
///     written,
///     "version = 1\n\n[[package]]\nname = \"json\"\ndependencies = [\n  \"util\",\n]\n"
/// );
/// assert_eq!(parse(written.as_bytes(), &Limits::default())?, table);
/// # Ok::<(), lunaferra_toml::Error>(())
/// ```
#[must_use]
pub fn write(table: &Table) -> String {
    let mut out = String::new();
    write_body(table, &mut Vec::new(), &mut out);
    out
}

/// What a key's value is written as.
enum Section<'a> {
    /// A table, under a header of its own or as the root of its tables' headers.
    Table(&'a Table),
    /// An array of tables, a section for each.
    Array(Vec<&'a Table>),
}

/// The section `value` is written as, or `None` for a value written after its key.
fn section(value: &Toml) -> Option<Section<'_>> {
    match value {
        Toml::Table(table) => Some(Section::Table(table)),
        Toml::Array(items) => items
            .iter()
            .map(|item| item.value.as_table())
            .collect::<Option<Vec<_>>>()
            .filter(|tables| !tables.is_empty())
            .map(Section::Array),
        _ => None,
    }
}

/// Writes the keys of `table`, whose path is `path`: its plain values, then its sections.
fn write_body<'a>(table: &'a Table, path: &mut Vec<&'a str>, out: &mut String) {
    for (key, item) in table.iter() {
        if section(&item.value).is_none() {
            write_key(key, out);
            out.push_str(" = ");
            write_section_value(&item.value, out);
            out.push('\n');
        }
    }
    for (key, item) in table.iter() {
        path.push(key);
        match section(&item.value) {
            Some(Section::Table(sub)) => {
                let plain = sub.iter().any(|(_, item)| section(&item.value).is_none());
                if plain || sub.is_empty() {
                    write_header(path, "[", "]", out);
                }
                write_body(sub, path, out);
            }
            Some(Section::Array(tables)) => {
                for sub in tables {
                    write_header(path, "[[", "]]", out);
                    write_body(sub, path, out);
                }
            }
            None => {}
        }
        path.pop();
    }
}

fn write_header(path: &[&str], open: &str, close: &str, out: &mut String) {
    if !out.is_empty() {
        out.push('\n');
    }
    out.push_str(open);
    for (i, key) in path.iter().enumerate() {
        if i > 0 {
            out.push('.');
        }
        write_key(key, out);
    }
    out.push_str(close);
    out.push('\n');
}

/// Writes `value` as a section's key's value: a nonempty array with a line for each item, and
/// anything else on one line.
fn write_section_value(value: &Toml, out: &mut String) {
    match value {
        Toml::Array(items) if !items.is_empty() => {
            out.push_str("[\n");
            for item in items {
                out.push_str("  ");
                write_value(&item.value, out);
                out.push_str(",\n");
            }
            out.push(']');
        }
        _ => write_value(value, out),
    }
}

/// Writes `value` on one line, with arrays and tables inline.
pub(crate) fn write_value(value: &Toml, out: &mut String) {
    match value {
        Toml::String(string) => write_string(string, out),
        Toml::Integer(integer) => out.push_str(&integer.to_string()),
        Toml::Float(float) => write_float(*float, out),
        Toml::Boolean(boolean) => out.push_str(if *boolean { "true" } else { "false" }),
        Toml::Datetime(datetime) => out.push_str(&datetime.to_string()),
        Toml::Array(items) => {
            out.push('[');
            for (i, item) in items.iter().enumerate() {
                if i > 0 {
                    out.push_str(", ");
                }
                write_value(&item.value, out);
            }
            out.push(']');
        }
        Toml::Table(table) if table.is_empty() => out.push_str("{}"),
        Toml::Table(table) => {
            out.push_str("{ ");
            for (i, (key, item)) in table.iter().enumerate() {
                if i > 0 {
                    out.push_str(", ");
                }
                write_key(key, out);
                out.push_str(" = ");
                write_value(&item.value, out);
            }
            out.push_str(" }");
        }
    }
}

/// Writes `float` in the shortest form that reads back the same: `inf`, `-inf`, `nan`, or `-nan`
/// for the values with no digits, an exponent for magnitudes below 10⁻⁷ or from 10²¹ up, and
/// otherwise digits with a point.
fn write_float(float: f64, out: &mut String) {
    let magnitude = float.abs();
    let text = if float.is_nan() {
        String::from(if float.is_sign_negative() {
            "-nan"
        } else {
            "nan"
        })
    } else if float.is_infinite() {
        String::from(if float < 0.0 { "-inf" } else { "inf" })
    } else if magnitude != 0.0 && !(1e-7..1e21).contains(&magnitude) {
        format!("{float:e}")
    } else {
        let text = float.to_string();
        if text.contains('.') {
            text
        } else {
            text + ".0"
        }
    };
    out.push_str(&text);
}

/// Writes `string` as a basic string: in double quotes, with `"`, `\`, and each control
/// character escaped.
pub(crate) fn write_string(string: &str, out: &mut String) {
    out.push('"');
    for c in string.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\u{8}' => out.push_str("\\b"),
            '\t' => out.push_str("\\t"),
            '\n' => out.push_str("\\n"),
            '\u{c}' => out.push_str("\\f"),
            '\r' => out.push_str("\\r"),
            '\0'..='\u{1f}' | '\u{7f}' => out.push_str(&format!("\\u{:04X}", u32::from(c))),
            c => out.push(c),
        }
    }
    out.push('"');
}

/// Writes `key` bare if it can be, as one or more ASCII letters, digits, `_`, and `-`, and as a
/// basic string otherwise.
pub(crate) fn write_key(key: &str, out: &mut String) {
    let bare = !key.is_empty()
        && key
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'-');
    if bare {
        out.push_str(key);
    } else {
        write_string(key, out);
    }
}
