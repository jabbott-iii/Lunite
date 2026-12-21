//! Property tests on documents that `lunaferra-testkit` generates: each parses, prints back as its
//! source, and writes as a document that parses to the same table, and each edit of a document
//! changes only the bytes it must and keeps every value it doesn't touch.

use std::ops::Range;

use lunaferra_testkit::{Config, generate_toml};
use lunaferra_toml::{Document, EditError, Limits, Table, Toml, parse, write};

/// A key's path from the root.
type Path = Vec<String>;

/// Parses a generated document, which must be valid.
fn parsed(document: &str) -> Table {
    parse(document.as_bytes(), &Limits::default()).expect("every generated document is valid")
}

/// Reads a generated document as a [`Document`].
fn document(document: &str) -> Document {
    Document::parse(document.as_bytes(), &Limits::default())
        .expect("every generated document is valid")
}

/// Every value of `table` that isn't a table, with its path, reached through tables only.
fn values(table: &Table) -> Vec<(Path, Toml)> {
    fn walk(table: &Table, path: &mut Path, out: &mut Vec<(Path, Toml)>) {
        for (key, item) in table {
            path.push(key.to_owned());
            match &item.value {
                Toml::Table(sub) => walk(sub, path, out),
                value => out.push((path.clone(), value.clone())),
            }
            path.pop();
        }
    }
    let mut out = Vec::new();
    walk(table, &mut Vec::new(), &mut out);
    out
}

/// The path and span of every value of `table` that is neither a table nor an array.
fn scalars(table: &Table) -> Vec<(Path, Range<usize>)> {
    fn walk(table: &Table, path: &mut Path, out: &mut Vec<(Path, Range<usize>)>) {
        for (key, item) in table {
            path.push(key.to_owned());
            match &item.value {
                Toml::Table(sub) => walk(sub, path, out),
                Toml::Array(_) => {}
                _ => out.push((path.clone(), item.span.clone())),
            }
            path.pop();
        }
    }
    let mut out = Vec::new();
    walk(table, &mut Vec::new(), &mut out);
    out
}

/// The path of every table in `table`, reached through tables only, the root's first.
fn tables(table: &Table) -> Vec<Path> {
    fn walk(table: &Table, path: &mut Path, out: &mut Vec<Path>) {
        out.push(path.clone());
        for (key, item) in table {
            if let Toml::Table(sub) = &item.value {
                path.push(key.to_owned());
                walk(sub, path, out);
                path.pop();
            }
        }
    }
    let mut out = Vec::new();
    walk(table, &mut Vec::new(), &mut out);
    out
}

/// Whether `a` and `b` hold the same paths and values, in any order.
fn same_values(mut a: Vec<(Path, Toml)>, b: &[(Path, Toml)]) -> bool {
    a.len() == b.len()
        && b.iter().all(|pair| {
            let found = a.iter().position(|other| other == pair);
            found.map(|i| a.swap_remove(i)).is_some()
        })
}

fn strs(path: &[String]) -> Vec<&str> {
    path.iter().map(String::as_str).collect()
}

#[test]
fn parses_every_generated_document() {
    Config::default()
        .with_cases(2_000)
        .assert(generate_toml, |text| {
            parse(text.as_bytes(), &Limits::default()).map(drop)
        });
}

#[test]
fn prints_each_unedited_generated_document_as_its_source() {
    Config::default()
        .with_cases(2_000)
        .assert(generate_toml, |text| {
            let document = document(text);
            document.as_str() == text && document.to_string() == *text
        });
}

#[test]
fn reads_the_written_form_of_each_generated_document_as_the_same_table() {
    Config::default()
        .with_cases(2_000)
        .assert(generate_toml, |text| {
            let table = parsed(text);
            let written = write(&table);
            parse(written.as_bytes(), &Limits::default()).as_ref() == Ok(&table)
                && write(&parsed(&written)) == written
        });
}

#[test]
fn changes_only_the_bytes_of_a_value_that_is_set() {
    Config::default()
        .with_cases(200)
        .assert(generate_toml, |text| {
            let before = parsed(text);
            scalars(&before).into_iter().all(|(path, span)| {
                let mut document = document(text);
                document.set(&strs(&path), "new").unwrap();
                let expected = format!("{}\"new\"{}", &text[..span.start], &text[span.end..]);
                let mut values = values(&before);
                for (value_path, value) in &mut values {
                    if *value_path == path {
                        *value = Toml::from("new");
                    }
                }
                document.as_str() == expected && same_values(values, &values_of(&document))
            })
        });
}

fn values_of(document: &Document) -> Vec<(Path, Toml)> {
    values(document.table())
}

#[test]
fn keeps_every_other_value_when_one_key_is_removed() {
    Config::default()
        .with_cases(200)
        .assert(generate_toml, |text| {
            let before = parsed(text);
            let mut paths: Vec<Path> = tables(&before).into_iter().skip(1).collect();
            paths.extend(values(&before).into_iter().map(|(path, _)| path));
            paths.into_iter().all(|path| {
                let mut document = document(text);
                let removed = document.remove(&strs(&path)).unwrap();
                let kept: Vec<(Path, Toml)> = values(&before)
                    .into_iter()
                    .filter(|(value_path, _)| !value_path.starts_with(&path))
                    .collect();
                let value = path.iter().try_fold(&before, |table, key| {
                    table
                        .get(key)
                        .map(|item| &item.value)
                        .and_then(Toml::as_table)
                });
                let removed_matches = match value {
                    Some(table) => removed == Some(Toml::Table(table.clone())),
                    None => removed.is_some(),
                };
                removed_matches && same_values(kept, &values_of(&document))
            })
        });
}

#[test]
fn adds_a_key_to_each_table_and_keeps_every_other_value() {
    Config::default()
        .with_cases(200)
        .assert(generate_toml, |text| {
            let before = parsed(text);
            tables(&before).into_iter().all(|table| {
                [vec!["new key"], vec!["new table", "new key"]]
                    .into_iter()
                    .all(|added| {
                        let mut document = document(text);
                        let mut path = table.clone();
                        path.extend(added.iter().map(|key| (*key).to_owned()));
                        document.set(&strs(&path), 7).unwrap();
                        let mut values = values(&before);
                        values.push((path, Toml::Integer(7)));
                        same_values(values, &values_of(&document))
                    })
            })
        });
}

#[test]
fn refuses_to_set_a_table_that_a_header_or_dotted_keys_made() {
    let mut document = document("a.b = 1\n[c]\n");
    let before = document.as_str().to_owned();
    for path in [["a"], ["c"]] {
        let error = document.set(&path, 1).unwrap_err();
        assert_eq!(
            error,
            EditError::NotAValue {
                key: path[0].to_owned()
            }
        );
    }
    assert_eq!(document.as_str(), before);
}
