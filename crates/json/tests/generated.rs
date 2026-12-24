//! Property tests: each document that `lunite-testkit` generates parses, and each generated value,
//! read from a document or built by the test, writes as a document that reads back the same.

use lunite_json::{Json, Limits, parse, write};
use lunite_testkit::{Config, Source, generate_json};

/// Whether `value` writes as a document on one line that reads back as `value`, and writes as the
/// same bytes again, which tells `-0` from `0`.
fn round_trips(value: &Json) -> bool {
    let written = write(value);
    let read = parse(written.as_bytes(), &Limits::default());
    read.as_ref() == Ok(value)
        && read.is_ok_and(|read| write(&read) == written)
        && !written.contains(['\n', '\r'])
}

#[test]
fn parses_every_generated_document_and_reads_back_its_written_form() {
    Config::default()
        .with_cases(5_000)
        .assert(generate_json, |text| {
            let value = parse(text.as_bytes(), &Limits::default()).expect("the document is valid");
            round_trips(&value)
        });
}

/// Any character: a control character, another of ASCII, or one of any plane.
fn character(source: &mut Source) -> char {
    let bound = [0x20, 0x80, 0x800, 0x1_0000, 0x11_0000]
        [usize::try_from(source.below(5)).expect("the bound is small")];
    let code = u32::try_from(source.below(bound)).expect("the bound fits a `u32`");
    // A surrogate is no character.
    char::from_u32(code).unwrap_or('\u{fffd}')
}

fn text(source: &mut Source) -> String {
    let mut text = String::new();
    while source.below(5) != 0 {
        text.push(character(source));
    }
    text
}

/// Any finite number: a small integer, or one of any bits.
fn number(source: &mut Source) -> f64 {
    if source.below(2) == 0 {
        return f64::from(u32::try_from(source.below(1 << 32)).expect("the bound fits a `u32`"))
            - f64::from(1 << 31);
    }
    let bits = source.below(1 << 32) << 32 | source.below(1 << 32);
    Some(f64::from_bits(bits))
        .filter(|number| number.is_finite())
        .unwrap_or(-0.0)
}

/// A value with at most `depth` levels of arrays and objects.
fn value(source: &mut Source, depth: u32) -> Json {
    match source.below(if depth > 0 { 6 } else { 4 }) {
        0 => Json::Null,
        1 => Json::Bool(source.below(2) == 1),
        2 => Json::Number(number(source)),
        3 => Json::String(text(source)),
        4 => {
            let mut items = Vec::new();
            while source.below(4) != 0 {
                items.push(value(source, depth - 1));
            }
            Json::Array(items)
        }
        _ => {
            let mut members: Vec<(String, Json)> = Vec::new();
            while source.below(4) != 0 {
                let key = text(source);
                if members.iter().all(|(other, _)| *other != key) {
                    members.push((key, value(source, depth - 1)));
                }
            }
            Json::Object(members)
        }
    }
}

#[test]
fn reads_back_every_value_that_it_writes() {
    Config::default()
        .with_cases(20_000)
        .assert(|source| value(source, 4), round_trips);
}

#[test]
fn reads_back_a_string_of_every_character() {
    let every: String = ('\0'..=char::MAX).collect();
    // Comparing with `assert!` keeps a failure from printing 4 MB.
    assert!(round_trips(&Json::String(every)));
}
