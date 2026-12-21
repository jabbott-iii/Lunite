//! The `toml` target, which checks `lunaferra-toml` on each input, read as a TOML document under
//! [`Limits::default`], the limits the package crate's files are read under. For each input, the
//! target:
//!
//! 1. reads it with [`parse`] and with [`Document::parse`], and checks that both give the same
//!    table or the same error;
//! 2. for an input it refuses, checks that the error's line and column are the ones its offset
//!    gives, that the offset lies within the input, and that an input longer than the limit is
//!    refused for its length;
//! 3. for an input it reads, checks that the document prints the input back byte for byte, that
//!    the span of every item and key lies within the input, and that [`write`](fn@write) gives a
//!    document that reads back as the same table and writes the same bytes again;
//! 4. edits copies of the document, read with no length limit so that an edit can't pass it: it
//!    sets a value that is neither a table nor an array to `0` and checks that only that value's
//!    bytes change, removes the root's first key and checks that it gives back that key's value
//!    and no key of that name stays, and adds a key that a table doesn't have and checks that the
//!    table then holds it. A removal never makes a document invalid, so it must succeed.
//!
//! The parser reads at most [`MAX_DEPTH`](lunaferra_toml::MAX_DEPTH) levels of nesting, so no
//! input can make it, or the writer, overflow the stack. The generator is `generate_toml`, and the
//! corpus, in `fuzz/corpus/toml/`, holds a package manifest, a lock file, and documents of each
//! kind of key, string, number, date, and table, with nesting at the depth limit.
//!
//! Like the other targets, it fails an input through [`check`], so it holds no branch that only a
//! bug could take.

use std::ops::Range;

use lunaferra_testkit::{Source, generate_toml};
use lunaferra_toml::{Document, Error, ErrorKind, Limits, Table, Toml, parse, write};

use crate::syntax::check;

/// A key's path from the root.
type Path = Vec<String>;

/// Reads `input` as a TOML document and checks it, as the module's docs describe.
pub(crate) fn toml(input: &[u8]) {
    let limits = Limits::default();
    let parsed = parse(input, &limits);
    let document = Document::parse(input, &limits);
    check(
        parsed.as_ref() == document.as_ref().map(Document::table),
        format_args!("`parse` gives {parsed:?} and `Document::parse` another result"),
    );
    match document {
        Ok(document) => valid(input, &document),
        Err(error) => refused(input, &limits, &error),
    }
}

/// Writes a valid document with `generate_toml`, as bytes.
pub(crate) fn generate(source: &mut Source) -> Vec<u8> {
    generate_toml(source).into_bytes()
}

/// Checks the place and kind of `error`, which `input` gave under `limits`.
fn refused(input: &[u8], limits: &Limits, error: &Error) {
    let offset = error.offset();
    let before = input.get(..offset);
    check(
        before.is_some(),
        format_args!(
            "{error} is at offset {offset}, past the input of {} bytes",
            input.len()
        ),
    );
    let before = before.unwrap_or_default();
    let line_start = before
        .iter()
        .rposition(|&byte| byte == b'\n')
        .map_or(0, |newline| newline + 1);
    let line = 1 + before.iter().filter(|&&byte| byte == b'\n').count();
    check(
        (error.line(), error.column()) == (line, offset - line_start + 1),
        format_args!("{error} is at offset {offset}, which is line {line}"),
    );
    let too_long = ErrorKind::TooLong {
        len: input.len(),
        limit: limits.len,
    };
    check(
        (input.len() > limits.len) == (*error.kind() == too_long),
        format_args!("{error} for an input of {} bytes", input.len()),
    );
}

/// Checks `document`, which was read from `input`.
fn valid(input: &[u8], document: &Document) {
    check(
        document.as_str().as_bytes() == input,
        format_args!("the document prints {:?}", document.as_str()),
    );
    let table = document.table();
    spans(table, input.len());
    let written = write(table);
    let reread = parse(written.as_bytes(), &unlimited());
    check(
        reread.as_ref() == Ok(table),
        format_args!("the written document {written:?} reads back as {reread:?}"),
    );
    let rewritten = reread.as_ref().map(write);
    check(
        rewritten.as_ref() == Ok(&written),
        format_args!("the written document {written:?} writes as {rewritten:?}"),
    );
    edits(input, table, document);
}

/// The default limits with no limit on the length, under which an edit that adds bytes can't
/// fail, and a written document, which can be longer than its input, reads back.
fn unlimited() -> Limits {
    let mut limits = Limits::default();
    limits.len = usize::MAX;
    limits
}

/// Checks that the span of each item and key in `table` lies within an input of `len` bytes.
fn spans(table: &Table, len: usize) {
    let within = |span: &Range<usize>| span.start <= span.end && span.end <= len;
    for (key, item) in table {
        let key_span = table.key_span(key).unwrap_or_default();
        check(
            within(&key_span) && within(&item.span),
            format_args!(
                "the key {key:?} at {key_span:?} or its item at {:?}",
                item.span
            ),
        );
        match &item.value {
            Toml::Table(sub) => spans(sub, len),
            Toml::Array(items) => {
                for item in items {
                    check(
                        within(&item.span),
                        format_args!("an item at {:?}", item.span),
                    );
                    if let Toml::Table(sub) = &item.value {
                        spans(sub, len);
                    }
                }
            }
            _ => {}
        }
    }
}

/// Edits copies of the document read from `input`, whose table is `table`, and checks each edit.
/// `fallback` is the document read under the default limits.
fn edits(input: &[u8], table: &Table, fallback: &Document) {
    let document = Document::parse(input, &unlimited());
    check(
        document.as_ref().map(Document::table) == Ok(table),
        format_args!("the input reads as another table with no length limit"),
    );
    // The check above fails an input whose document isn't read, so the fallback is never used.
    let document = document.unwrap_or(fallback.clone());
    let (scalar, last_table) = paths(table);
    if let Some((path, span)) = scalar {
        let mut edited = document.clone();
        let outcome = edited.set(&strs(&path), 0);
        let expected = [
            input.get(..span.start).unwrap_or_default(),
            b"0",
            input.get(span.end..).unwrap_or_default(),
        ]
        .concat();
        check(
            outcome.is_ok() && edited.as_str().as_bytes() == expected,
            format_args!(
                "setting {path:?} to 0 gives {outcome:?} and {:?}",
                edited.as_str()
            ),
        );
    }
    if let Some((key, item)) = table.iter().next() {
        let mut edited = document.clone();
        let removed = edited.remove(&[key]);
        check(
            removed == Ok(Some(item.value.clone())) && !edited.table().contains_key(key),
            format_args!(
                "removing {key:?} gives {removed:?} and {:?}",
                edited.as_str()
            ),
        );
    }
    let mut edited = document;
    let holder = last_table.iter().try_fold(table, |table, key| {
        table.get(key).and_then(|item| item.value.as_table())
    });
    let holder = holder.unwrap_or(table);
    let key = (0..)
        .map(|i| format!("k{i}"))
        .find(|key| !holder.contains_key(key))
        .unwrap_or_default();
    let mut path = last_table;
    path.push(key);
    let added = edited.set(&strs(&path), 0);
    let value = path.iter().try_fold(edited.table(), |table, key| {
        match table.get(key).map(|item| &item.value) {
            Some(Toml::Table(sub)) => Ok(sub),
            other => Err(other),
        }
    });
    check(
        added.is_ok() && value.err() == Some(Some(&Toml::Integer(0))),
        format_args!("adding {path:?} gives {added:?} and {:?}", edited.as_str()),
    );
}

/// The path and span of the first value of `table` that a walk finds that is neither a table nor
/// an array, and the path of the last table it reaches, through tables only.
fn paths(table: &Table) -> (Option<(Path, Range<usize>)>, Path) {
    let mut scalar = None;
    let mut last = Vec::new();
    let mut pending = vec![(Vec::new(), table)];
    while let Some((path, table)) = pending.pop() {
        for (key, item) in table {
            let mut item_path = path.clone();
            item_path.push(key.to_owned());
            match &item.value {
                Toml::Table(sub) => pending.push((item_path, sub)),
                Toml::Array(_) => {}
                _ => {
                    scalar = scalar.or(Some((item_path, item.span.clone())));
                }
            }
        }
        last = path;
    }
    (scalar, last)
}

fn strs(path: &[String]) -> Vec<&str> {
    path.iter().map(String::as_str).collect()
}

#[cfg(test)]
mod tests {
    use lunaferra_testkit::Source;
    use lunaferra_toml::Limits;

    use super::{generate, toml};

    #[test]
    fn passes_a_valid_document_with_values_tables_and_arrays_of_tables() {
        toml(b"a = 1\n[t]\nb = [1, { c = 2 }]\n[[p]]\nd = 'x'\n[t.u]\n");
        toml(b"x = { y = { } }");
        toml(b"");
    }

    #[test]
    fn passes_invalid_documents() {
        toml(b"a = \n");
        toml(b"a = 1\na = 2");
        toml(b"\xff");
    }

    #[test]
    fn passes_a_document_longer_than_the_limit_after_checking_it_is_refused() {
        toml(&vec![b'#'; Limits::default().len + 1]);
    }

    #[test]
    fn passes_every_generated_document_and_each_with_a_byte_cut_off() {
        for seed in 0..200 {
            let document = generate(&mut Source::from_seed(seed));
            toml(&document);
            toml(&document[..document.len() / 2]);
        }
    }

    #[test]
    fn passes_every_document_of_its_corpus() {
        for document in [
            &include_bytes!("../corpus/toml/manifest.toml")[..],
            include_bytes!("../corpus/toml/lock.toml"),
            include_bytes!("../corpus/toml/values.toml"),
            include_bytes!("../corpus/toml/tables.toml"),
            include_bytes!("../corpus/toml/deep.toml"),
        ] {
            assert!(super::parse(document, &Limits::default()).is_ok());
            toml(document);
        }
    }
}
