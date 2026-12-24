//! The `json` target, which checks `lunite-json` on each input, read as a JSON document under
//! [`Limits::default`], the limits that the output of other programs is read under. For each
//! input, the target:
//!
//! 1. for an input it refuses, checks that the error's offset lies within the input, and that an
//!    input longer than the limit is refused for its length;
//! 2. for an input it reads, checks that [`write`](fn@write) gives a document on one line that
//!    reads back as the same value, and that the value read back writes the same bytes again,
//!    which tells `-0` from `0`.
//!
//! The parser reads at most [`MAX_DEPTH`](lunite_json::MAX_DEPTH) levels of nesting, so no
//! input can make it, or the writer, overflow the stack. The generator is `generate_json`, and the
//! corpus, in `fuzz/corpus/json/`, holds output in the shape of `cargo metadata`'s, a message of a
//! language server, numbers and strings of each form, and nesting at the depth limit.
//!
//! Like the other targets, it fails an input through [`check`], so it holds no branch that only a
//! bug could take.

use lunite_json::{Error, ErrorKind, Json, Limits, parse, write};
use lunite_testkit::{Source, generate_json};

use crate::syntax::check;

/// Reads `input` as a JSON document and checks it, as the module's docs describe.
pub(crate) fn json(input: &[u8]) {
    let limits = Limits::default();
    match parse(input, &limits) {
        Ok(value) => valid(&value),
        Err(error) => refused(input, &limits, &error),
    }
}

/// Writes a valid document with `generate_json`, as bytes.
pub(crate) fn generate(source: &mut Source) -> Vec<u8> {
    generate_json(source).into_bytes()
}

/// Checks the place and kind of `error`, which `input` gave under `limits`.
fn refused(input: &[u8], limits: &Limits, error: &Error) {
    let len = input.len();
    check(
        error.offset() <= len,
        format_args!("{error}, past the input of {len} bytes"),
    );
    let too_long = ErrorKind::TooLong {
        len,
        limit: limits.len,
    };
    check(
        (len > limits.len) == (*error.kind() == too_long),
        format_args!("{error} for an input of {len} bytes"),
    );
}

/// Checks `value`, which was read from an input.
fn valid(value: &Json) {
    let written = write(value);
    check(
        !written.contains(['\n', '\r']),
        format_args!("the written document {written:?} has a line break"),
    );
    // A written document can be longer than its input, because a control character's escape or a
    // number's digits can be.
    let mut limits = Limits::default();
    limits.len = usize::MAX;
    let reread = parse(written.as_bytes(), &limits);
    check(
        reread.as_ref() == Ok(value),
        format_args!("the written document {written:?} reads back as {reread:?}"),
    );
    let rewritten = reread.as_ref().map(write);
    check(
        rewritten.as_ref() == Ok(&written),
        format_args!("the written document {written:?} writes as {rewritten:?}"),
    );
}

#[cfg(test)]
mod tests {
    use lunite_json::Limits;
    use lunite_testkit::Source;

    use super::{generate, json};

    #[test]
    fn passes_valid_documents() {
        json(br#" {"a": [1, -0, 2.5e-9, "\n\ud83d\ude00"], "b": {"c": null}} "#);
        json(b"true");
    }

    #[test]
    fn passes_invalid_documents() {
        json(b"");
        json(b"[1,]");
        json(br#"{"a": 1, "a": 2}"#);
        json(b"\"\xff\"");
    }

    #[test]
    fn passes_a_document_longer_than_the_limit_after_checking_it_is_refused() {
        json(&vec![b' '; Limits::default().len + 1]);
    }

    #[test]
    fn passes_every_generated_document_and_each_with_its_second_half_cut_off() {
        for seed in 0..200 {
            let document = generate(&mut Source::from_seed(seed));
            json(&document);
            json(&document[..document.len() / 2]);
        }
    }

    #[test]
    fn passes_every_document_of_its_corpus() {
        for document in [
            &include_bytes!("../corpus/json/metadata.json")[..],
            include_bytes!("../corpus/json/message.json"),
            include_bytes!("../corpus/json/numbers.json"),
            include_bytes!("../corpus/json/strings.json"),
            include_bytes!("../corpus/json/deep.json"),
        ] {
            assert!(super::parse(document, &Limits::default()).is_ok());
            json(document);
        }
    }
}
