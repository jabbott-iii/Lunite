//! Tests of [`Document`]'s edits through the public API: where `set` puts a new key and what it
//! replaces for an existing one, which lines and entries `remove` takes out, and the errors of
//! each, after which the document is as it was.

use std::error::Error as _;

use lunaferra_toml::{Document, EditError, ErrorKind, Limits, Table, Toml};

fn read(source: &str) -> Document {
    Document::parse(source.as_bytes(), &Limits::default()).expect("each test's source is valid")
}

/// The text of `source` after `path` is set to `value`.
#[track_caller]
fn set(source: &str, path: &[&str], value: impl Into<Toml>) -> String {
    let mut document = read(source);
    assert_eq!(document.set(path, value), Ok(()));
    document.to_string()
}

/// The text of `source` after `path` is removed, which must give back `value`.
#[track_caller]
fn removed(source: &str, path: &[&str], value: impl Into<Toml>) -> String {
    let mut document = read(source);
    assert_eq!(document.remove(path), Ok(Some(value.into())));
    document.to_string()
}

/// Checks that editing `source` with `edit` fails with `error` and leaves the document as it was.
#[track_caller]
fn fails<T: std::fmt::Debug>(
    source: &str,
    limits: &Limits,
    edit: impl FnOnce(&mut Document) -> Result<T, EditError>,
    error: &EditError,
) {
    let mut document =
        Document::parse(source.as_bytes(), limits).expect("each test's source is valid");
    let table = document.table().clone();
    assert_eq!(edit(&mut document).err().as_ref(), Some(error));
    assert_eq!(document.as_str(), source);
    assert_eq!(*document.table(), table);
}

#[test]
fn keeps_the_text_and_the_table_it_reads() {
    let document = read("a = 1 # one\r\n");
    assert_eq!(document.as_str(), "a = 1 # one\r\n");
    assert_eq!(
        document.table().get("a").map(|item| &item.value),
        Some(&Toml::from(1))
    );
}

// Setting a key the document has.

#[test]
fn replaces_only_the_text_of_an_existing_value() {
    assert_eq!(
        set("[t]\na = 'x'  # keep\nb = 2\n", &["t", "a"], "y"),
        "[t]\na = \"y\"  # keep\nb = 2\n"
    );
    assert_eq!(
        set("a = { b = 1, c = [\n  2,\n] }\n", &["a", "c"], 3),
        "a = { b = 1, c = 3 }\n"
    );
    assert_eq!(
        set("x.y = { z = 1 }", &["x", "y"], Table::new()),
        "x.y = {}"
    );
}

// Setting a new key.

#[test]
fn puts_a_new_key_of_the_root_after_its_last_key() {
    assert_eq!(
        set("a = 1 # one\n\n[t]\n", &["b"], 2),
        "a = 1 # one\nb = 2\n\n[t]\n"
    );
    assert_eq!(set("a = 1", &["b"], 2), "a = 1\nb = 2\n");
}

#[test]
fn puts_a_new_key_of_a_root_without_keys_at_the_top() {
    assert_eq!(set("", &["a"], 1), "a = 1\n");
    assert_eq!(set("# c\n[t]\n", &["a"], 1), "a = 1\n# c\n[t]\n");
}

#[test]
fn puts_a_new_key_of_a_table_after_its_section_s_last_key() {
    assert_eq!(
        set("[t]\na = 1\n# about u\n[u]\n", &["t", "b"], 2),
        "[t]\na = 1\nb = 2\n# about u\n[u]\n"
    );
    assert_eq!(
        set("[t]\na = \"\"\"\nx\"\"\"\n[u]\n", &["t", "b"], 2),
        "[t]\na = \"\"\"\nx\"\"\"\nb = 2\n[u]\n"
    );
}

#[test]
fn puts_a_new_key_of_a_table_without_keys_after_its_header() {
    assert_eq!(
        set("[t] # c\n\n[u]\n", &["t", "a"], 1),
        "[t] # c\na = 1\n\n[u]\n"
    );
    assert_eq!(set("[t]", &["t", "a"], 1), "[t]\na = 1\n");
    assert_eq!(
        set("[[p]]\n[t]\n[[p]]", &["t", "a"], 1),
        "[[p]]\n[t]\na = 1\n[[p]]"
    );
}

#[test]
fn puts_a_new_key_of_a_table_that_dotted_keys_made_as_a_dotted_key() {
    assert_eq!(
        set("[a]\nb.c = 1\nd = 2\n\n[e]\n", &["a", "b", "f"], 3),
        "[a]\nb.c = 1\nb.f = 3\nd = 2\n\n[e]\n"
    );
    assert_eq!(
        set("x.\"my y\".z = 1\n", &["x", "my y", "w"], 2),
        "x.\"my y\".z = 1\nx.\"my y\".w = 2\n"
    );
}

#[test]
fn puts_a_new_key_of_an_inline_table_after_its_last_entry() {
    assert_eq!(
        set("a = { b = 1, c = 2 } # c\n", &["a", "d"], 3),
        "a = { b = 1, c = 2, d = 3 } # c\n"
    );
    assert_eq!(set("a = {}\n", &["a", "b"], 1), "a = { b = 1 }\n");
    assert_eq!(set("a = { }\n", &["a", "b", "c"], 1), "a = { b.c = 1 }\n");
    assert_eq!(
        set("x = { a.b = 1, c = 2 }", &["x", "a", "d"], 3),
        "x = { a.b = 1, c = 2, a.d = 3 }"
    );
    assert_eq!(
        set("x = { y = { z = 1 } }", &["x", "y", "w"], 2),
        "x = { y = { z = 1, w = 2 } }"
    );
}

#[test]
fn puts_a_key_whose_table_is_missing_in_a_new_section_at_the_end() {
    assert_eq!(set("a = 1\n", &["b", "c"], 2), "a = 1\n\n[b]\nc = 2\n");
    assert_eq!(set("a = 1", &["b", "c"], 2), "a = 1\n\n[b]\nc = 2\n");
    assert_eq!(set("", &["b", "c"], 2), "[b]\nc = 2\n");
    assert_eq!(
        set("[t]\n", &["t", "my table", "x y", "k"], 1),
        "[t]\n\n[t.\"my table\".\"x y\"]\nk = 1\n"
    );
    assert_eq!(
        set("a.b = 1\n", &["a", "c", "d"], 2),
        "a.b = 1\n\n[a.c]\nd = 2\n"
    );
}

#[test]
fn puts_a_key_of_a_table_that_only_headers_made_in_a_new_section_at_the_end() {
    assert_eq!(set("[a.b]\n", &["a", "c"], 1), "[a.b]\n\n[a]\nc = 1\n");
}

#[test]
fn writes_a_new_value_as_the_writer_does() {
    let mut table = Table::new();
    table.insert(
        "k",
        Toml::from(vec![Toml::from(1.0).into(), Toml::from("s").into()]),
    );
    assert_eq!(set("", &["a"], table), "a = { k = [1.0, \"s\"] }\n");
}

// Errors of `set`.

#[test]
fn refuses_to_set_an_empty_path() {
    fails(
        "a = 1",
        &Limits::default(),
        |document| document.set(&[], 1),
        &EditError::EmptyPath,
    );
}

#[test]
fn refuses_to_set_a_key_inside_a_value_that_isnt_a_table() {
    let error = |key: &str| EditError::NotATable {
        key: key.to_owned(),
    };
    let limits = Limits::default();
    fails(
        "a = 1",
        &limits,
        |document| document.set(&["a", "b"], 1),
        &error("a"),
    );
    fails(
        "a = [{}]",
        &limits,
        |document| document.set(&["a", "b"], 1),
        &error("a"),
    );
    fails(
        "[[p]]",
        &limits,
        |document| document.set(&["p", "q", "r"], 1),
        &error("p"),
    );
    fails(
        "[t]\n\"my key\" = 1",
        &limits,
        |document| document.set(&["t", "my key", "b"], 1),
        &error("t.\"my key\""),
    );
}

#[test]
fn refuses_to_set_a_table_or_an_array_of_tables_that_has_no_value_text() {
    let error = |key: &str| EditError::NotAValue {
        key: key.to_owned(),
    };
    let limits = Limits::default();
    fails(
        "[t]",
        &limits,
        |document| document.set(&["t"], 1),
        &error("t"),
    );
    fails(
        "a.b = 1",
        &limits,
        |document| document.set(&["a"], 1),
        &error("a"),
    );
    fails(
        "[a.b]",
        &limits,
        |document| document.set(&["a"], 1),
        &error("a"),
    );
    fails(
        "[[p]]",
        &limits,
        |document| document.set(&["p"], 1),
        &error("p"),
    );
    fails(
        "x = { a.b = 1 }",
        &limits,
        |document| document.set(&["x", "a"], 1),
        &error("x.a"),
    );
}

#[test]
fn refuses_an_edit_that_makes_the_document_too_long_or_too_deep() {
    let mut limits = Limits::default();
    limits.len = 8;
    let long = |error: ErrorKind| match error {
        ErrorKind::TooLong { .. } => error,
        other => panic!("unexpected {other:?}"),
    };
    let mut document = Document::parse(b"a = 1", &limits).unwrap();
    let EditError::Parse(error) = document.set(&["a"], "long string").unwrap_err() else {
        panic!("the edit makes the document too long");
    };
    assert_eq!(
        long(error.kind().clone()),
        ErrorKind::TooLong { len: 17, limit: 8 }
    );
    assert_eq!(document.as_str(), "a = 1");

    let mut limits = Limits::default();
    limits.depth = 1;
    let deep = Toml::from(vec![Toml::from(vec![]).into()]);
    let mut document = Document::parse(b"a = 1", &limits).unwrap();
    let EditError::Parse(error) = document.set(&["a"], deep).unwrap_err() else {
        panic!("the edit makes the document too deep");
    };
    assert_eq!(
        (error.kind(), error.line(), error.column()),
        (&ErrorKind::TooDeep { limit: 1 }, 1, 6)
    );
    assert_eq!(document.as_str(), "a = 1");
}

// Removing keys.

#[test]
fn removes_a_key_s_lines_and_the_comment_lines_right_above_them() {
    assert_eq!(
        removed(
            "# about a\n  # more\na = 1 # one\n\n# kept\nb = 2\n",
            &["a"],
            1
        ),
        "\n# kept\nb = 2\n"
    );
    assert_eq!(removed("# header\n\na = 1\n", &["a"], 1), "# header\n\n");
    assert_eq!(
        removed("[t]\n# c\na = 1\nb = 2", &["t", "a"], 1),
        "[t]\nb = 2"
    );
    assert_eq!(removed("a = 1\nb = 2", &["b"], 2), "a = 1\n");
    assert_eq!(
        removed(
            "a = [\n  1,\n]\r\nb = 2\r\n",
            &["a"],
            vec![Toml::from(1).into()]
        ),
        "b = 2\r\n"
    );
}

#[test]
fn keeps_lines_of_a_multi_line_string_that_look_like_comments() {
    assert_eq!(
        removed("s = '''\n# not a comment\n'''\nt = 1\n", &["t"], 1),
        "s = '''\n# not a comment\n'''\n"
    );
    assert_eq!(
        removed("[a]\ns = '''\n# x'''\n[b]\nt = 1\n", &["b", "t"], 1),
        "[a]\ns = '''\n# x'''\n[b]\n"
    );
}

#[test]
fn removes_a_table_with_its_header_and_the_tables_inside_it() {
    let mut inner = Table::new();
    inner.insert("y", Toml::from(2));
    let mut table = Table::new();
    table.insert("x", Toml::from(1));
    table.insert("b", Toml::Table(inner));
    assert_eq!(
        removed("# a\n[a]\nx = 1\n[c]\n[a.b]\ny = 2\n", &["a"], table),
        "[c]\n"
    );
}

#[test]
fn removes_a_table_that_dotted_keys_made_with_every_line_of_its_keys() {
    let mut table = Table::new();
    table.insert("b", Toml::from(1));
    table.insert("c", Toml::from(2));
    assert_eq!(
        removed("a.b = 1\nx = 0\na.c = 2\n", &["a"], table),
        "x = 0\n"
    );
}

#[test]
fn removes_an_array_of_tables_with_each_of_its_sections() {
    let mut one = Table::new();
    one.insert("n", Toml::from(1));
    let value = Toml::from(vec![
        Toml::Table(one).into(),
        Toml::Table(Table::new()).into(),
    ]);
    assert_eq!(
        removed("[[p]]\nn = 1\n[q]\n[[p]]\n", &["p"], value),
        "[q]\n"
    );
}

#[test]
fn removes_an_entry_of_an_inline_table_with_one_comma() {
    let source = "a = { b = 1, c = 2, d = 3 } # c\n";
    assert_eq!(
        removed(source, &["a", "b"], 1),
        "a = { c = 2, d = 3 } # c\n"
    );
    assert_eq!(
        removed(source, &["a", "c"], 2),
        "a = { b = 1, d = 3 } # c\n"
    );
    assert_eq!(
        removed(source, &["a", "d"], 3),
        "a = { b = 1, c = 2 } # c\n"
    );
    assert_eq!(removed("a = { b = 1 }", &["a", "b"], 1), "a = {}");
}

#[test]
fn removes_every_entry_of_a_table_that_dotted_keys_made_in_an_inline_table() {
    let mut table = Table::new();
    table.insert("b", Toml::from(1));
    table.insert("c", Toml::from(2));
    assert_eq!(
        removed("x = { a.b = 1, d = 3, a.c = 2 }", &["x", "a"], table),
        "x = { d = 3 }"
    );
    assert_eq!(
        removed("x = { a.b = 1, a.c = 2 }", &["x", "a", "c"], 2),
        "x = { a.b = 1 }"
    );
    assert_eq!(
        removed("x = { y = { z = 1, w = 2 } }", &["x", "y", "z"], 1),
        "x = { y = { w = 2 } }"
    );
}

#[test]
fn removes_nothing_for_a_key_the_document_doesnt_have() {
    for path in [&["b"][..], &["t", "b"], &["x", "y", "z"]] {
        let mut document = read("a = 1\n[t]\n");
        assert_eq!(document.remove(path), Ok(None));
        assert_eq!(document.as_str(), "a = 1\n[t]\n");
    }
}

#[test]
fn refuses_to_remove_an_empty_path_or_a_key_inside_a_value() {
    let limits = Limits::default();
    fails(
        "a = 1",
        &limits,
        |document| document.remove(&[]),
        &EditError::EmptyPath,
    );
    fails(
        "a = 1",
        &limits,
        |document| document.remove(&["a", "b"]),
        &EditError::NotATable {
            key: String::from("a"),
        },
    );
}

// Errors.

#[test]
fn writes_each_edit_error_as_a_lowercase_sentence() {
    let parse = Document::parse(b"", &Limits::default())
        .and_then(|_| lunaferra_toml::parse(b"a", &Limits::default()))
        .unwrap_err();
    let cases = [
        (EditError::EmptyPath, "the path is empty"),
        (
            EditError::NotATable {
                key: String::from("a.b"),
            },
            "`a.b` isn't a table",
        ),
        (
            EditError::NotAValue {
                key: String::from("t"),
            },
            "`t` is a table, not a value",
        ),
        (
            EditError::Parse(parse.clone()),
            "the edited document isn't valid",
        ),
    ];
    for (error, message) in cases {
        assert_eq!(error.to_string(), message);
        let source = error.source().map(ToString::to_string);
        let expected = matches!(error, EditError::Parse(_)).then(|| parse.to_string());
        assert_eq!(source, expected);
    }
}

#[test]
fn refuses_a_document_that_parse_refuses() {
    let error = Document::parse(b"a = ", &Limits::default()).unwrap_err();
    assert_eq!((error.line(), error.column()), (1, 5));
}
