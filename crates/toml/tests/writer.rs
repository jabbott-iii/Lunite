//! Tests of the writer through the public API: its one layout for tables, arrays of tables, and
//! values, the text of each kind of value, and the round trip of tables a program builds.

use lunaferra_toml::{Date, Datetime, Item, Limits, Offset, Table, Time, Toml, parse, write};

fn table(entries: Vec<(&str, Toml)>) -> Table {
    let mut table = Table::new();
    for (key, value) in entries {
        table.insert(key, value);
    }
    table
}

fn array(values: Vec<Toml>) -> Toml {
    Toml::Array(values.into_iter().map(Item::from).collect())
}

/// Writes a table that holds `value` under the key `w` of the table `v`, and returns the value's
/// text, for a value that the writer puts on one line.
fn written(value: Toml) -> String {
    let text = write(&table(vec![("v", Toml::Table(table(vec![("w", value)])))]));
    let line = text.lines().nth(1).expect("the value's line");
    line.strip_prefix("w = ").expect("the key").to_owned()
}

#[test]
fn writes_an_empty_table_as_an_empty_document() {
    assert_eq!(write(&Table::new()), "");
}

#[test]
fn writes_plain_values_first_and_each_table_under_a_header_after_a_blank_line() {
    let inner = table(vec![("x", Toml::from(1))]);
    let root = table(vec![
        ("t", Toml::Table(inner.clone())),
        ("a", Toml::from("b")),
        ("u", Toml::Table(Table::new())),
        ("c", Toml::from(true)),
    ]);
    assert_eq!(write(&root), "a = \"b\"\nc = true\n\n[t]\nx = 1\n\n[u]\n");
    assert_eq!(
        write(&table(vec![("t", Toml::Table(inner))])),
        "[t]\nx = 1\n"
    );
}

#[test]
fn leaves_out_the_header_of_a_table_that_holds_only_tables() {
    let c = table(vec![("c", Toml::from(1))]);
    let b = table(vec![("b", Toml::Table(c))]);
    let root = table(vec![("a", Toml::Table(b))]);
    assert_eq!(write(&root), "[a.b]\nc = 1\n");
}

#[test]
fn writes_an_array_of_tables_as_a_section_for_each_table() {
    let element = |name: &str| {
        let inner = table(vec![("k", Toml::from(2))]);
        Toml::Table(table(vec![
            ("name", Toml::from(name)),
            ("sub", Toml::Table(inner)),
        ]))
    };
    let root = table(vec![(
        "p",
        array(vec![element("x"), Toml::Table(Table::new()), element("y")]),
    )]);
    assert_eq!(
        write(&root),
        "[[p]]\nname = \"x\"\n\n[p.sub]\nk = 2\n\n[[p]]\n\n[[p]]\nname = \"y\"\n\n[p.sub]\nk = 2\n"
    );
}

#[test]
fn writes_an_array_of_values_or_of_mixed_items_with_a_line_for_each_item() {
    let root = table(vec![
        ("empty", array(vec![])),
        (
            "mixed",
            array(vec![Toml::Table(Table::new()), Toml::from(1)]),
        ),
        (
            "nested",
            array(vec![array(vec![Toml::from(1), Toml::from(2)])]),
        ),
    ]);
    assert_eq!(
        write(&root),
        "empty = []\nmixed = [\n  {},\n  1,\n]\nnested = [\n  [1, 2],\n]\n"
    );
}

#[test]
fn writes_inline_tables_with_their_keys_in_order() {
    let nested = table(vec![("y", Toml::from(1))]);
    let inner = table(vec![
        ("b", Toml::from(1)),
        ("a", array(vec![])),
        ("x", Toml::Table(nested)),
    ]);
    let root = table(vec![(
        "mixed",
        array(vec![Toml::Table(inner), Toml::from(2)]),
    )]);
    assert_eq!(
        write(&root),
        "mixed = [\n  { b = 1, a = [], x = { y = 1 } },\n  2,\n]\n"
    );
}

#[test]
fn writes_keys_bare_when_they_can_be_and_quoted_otherwise() {
    let root = table(vec![
        ("bare-key_9", Toml::from(1)),
        ("my key", Toml::from(2)),
        ("", Toml::from(3)),
        ("é", Toml::from(4)),
        ("a.b", Toml::from(5)),
        ("tab\t", Toml::from(6)),
    ]);
    assert_eq!(
        write(&root),
        "bare-key_9 = 1\n\"my key\" = 2\n\"\" = 3\n\"é\" = 4\n\"a.b\" = 5\n\"tab\\t\" = 6\n"
    );
}

#[test]
fn writes_strings_with_the_escapes_toml_requires_and_no_others() {
    assert_eq!(
        written(Toml::from("\"\\\u{8}\t\n\u{c}\r\u{1}\u{1f}\u{7f}é😀'")),
        "\"\\\"\\\\\\b\\t\\n\\f\\r\\u0001\\u001F\\u007Fé😀'\""
    );
}

#[test]
fn writes_integers_and_booleans() {
    assert_eq!(written(Toml::from(i64::MIN)), "-9223372036854775808");
    assert_eq!(written(Toml::from(false)), "false");
}

#[test]
fn writes_floats_in_the_shortest_form_that_reads_back_the_same() {
    for (float, text) in [
        (0.0, "0.0"),
        (-0.0, "-0.0"),
        (1.5, "1.5"),
        (100.0, "100.0"),
        (0.1, "0.1"),
        (1e-7, "0.0000001"),
        (9.9e-8, "9.9e-8"),
        (1e20, "100000000000000000000.0"),
        (1e21, "1e21"),
        (-2.5e300, "-2.5e300"),
        (f64::INFINITY, "inf"),
        (f64::NEG_INFINITY, "-inf"),
        (f64::NAN, "nan"),
        (-f64::NAN, "-nan"),
    ] {
        assert_eq!(written(Toml::from(float)), text);
    }
}

#[test]
fn writes_dates_and_times_as_they_display() {
    let date = Date::new(1979, 5, 27).unwrap();
    let time = Time::new(7, 32, 0, 120_000_000).unwrap();
    let offset = Offset::from_minutes(-420).unwrap();
    for (datetime, text) in [
        (
            Datetime::OffsetDateTime(date, time, offset),
            "1979-05-27T07:32:00.12-07:00",
        ),
        (
            Datetime::OffsetDateTime(date, time, Offset::Z),
            "1979-05-27T07:32:00.12Z",
        ),
        (
            Datetime::LocalDateTime(date, time),
            "1979-05-27T07:32:00.12",
        ),
        (Datetime::LocalDate(date), "1979-05-27"),
        (Datetime::LocalTime(time), "07:32:00.12"),
    ] {
        assert_eq!(written(Toml::from(datetime)), text);
    }
}

#[test]
fn reads_what_it_writes_as_the_same_table() {
    let date = Date::new(2000, 2, 29).unwrap();
    let inner = table(vec![
        ("my key", Toml::from("é\n")),
        ("list", array(vec![Toml::from(1.5), Toml::from(-f64::NAN)])),
    ]);
    let root = table(vec![
        ("when", Toml::from(Datetime::LocalDate(date))),
        ("t", Toml::Table(inner.clone())),
        (
            "arr",
            array(vec![Toml::Table(inner.clone()), Toml::Table(inner)]),
        ),
        ("empty", Toml::Table(Table::new())),
    ]);
    let text = write(&root);
    assert_eq!(parse(text.as_bytes(), &Limits::default()), Ok(root));
}
