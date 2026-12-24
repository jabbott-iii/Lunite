//! Tests of the parser against the rules of RFC 8259, section by section, at
//! <https://www.rfc-editor.org/rfc/rfc8259>: each valid document gives the value the rule says, and
//! each invalid one gives the error the rule calls for, at its byte.

use lunite_json::{Error, ErrorKind, Expected, Json, Limits, parse};

/// Checks that `source` reads as `value`.
#[track_caller]
fn accepts(source: &str, value: &Json) {
    let read = parse(source.as_bytes(), &Limits::default());
    assert_eq!(read.as_ref(), Ok(value), "{source:?}");
}

/// Checks that `source` is refused with `kind` at `offset`.
#[track_caller]
fn rejects(source: &str, kind: ErrorKind, offset: usize) {
    let error = refused(source);
    assert_eq!(
        (error.kind(), error.offset()),
        (&kind, offset),
        "{source:?}"
    );
}

/// Checks that `source` is refused at `offset`, where the grammar allows `expected`.
#[track_caller]
fn expects(source: &str, expected: Expected, found: Option<char>, offset: usize) {
    rejects(source, ErrorKind::Expected { expected, found }, offset);
}

#[track_caller]
fn refused(source: &str) -> Error {
    match parse(source.as_bytes(), &Limits::default()) {
        Ok(value) => panic!("{source:?} reads as {value:?}"),
        Err(error) => error,
    }
}

fn string(text: &str) -> Json {
    Json::String(text.to_owned())
}

fn numbers(numbers: &[f64]) -> Json {
    Json::Array(numbers.iter().copied().map(Json::Number).collect())
}

fn object(members: Vec<(&str, Json)>) -> Json {
    let member = |(key, value): (&str, Json)| (key.to_owned(), value);
    Json::Object(members.into_iter().map(member).collect())
}

// Section 2: the grammar's tokens and whitespace.

#[test]
fn reads_a_document_that_is_any_one_value() {
    accepts("null", &Json::Null);
    accepts("true", &Json::Bool(true));
    accepts("false", &Json::Bool(false));
    accepts("7", &Json::Number(7.0));
    accepts("\"a\"", &string("a"));
    accepts("[]", &Json::Array(Vec::new()));
    accepts("{}", &Json::Object(Vec::new()));
}

#[test]
fn allows_the_four_whitespace_characters_around_each_part() {
    let space = " \t\n\r ";
    let source = "_{_\"a\"_:_[_1_,_2_]_,_\"b\"_:_{_}_,_\"c\"_:_[_]_}_".replace('_', space);
    let value = object(vec![
        ("a", numbers(&[1.0, 2.0])),
        ("b", Json::Object(Vec::new())),
        ("c", Json::Array(Vec::new())),
    ]);
    accepts(&source, &value);
}

#[test]
fn refuses_other_whitespace_comments_and_a_byte_order_mark() {
    use Expected::{CommaOrBracket, End, Value};
    for character in ['\u{b}', '\u{c}', '\u{a0}', '\u{2028}', '\u{feff}', '/', '#'] {
        expects(&format!("{character} 1"), Value, Some(character), 0);
        expects(&format!("1 {character}"), End, Some(character), 2);
        expects(
            &format!("[1{character}]"),
            CommaOrBracket,
            Some(character),
            2,
        );
    }
}

#[test]
fn refuses_a_document_with_no_value_or_more_than_one() {
    expects("", Expected::Value, None, 0);
    expects(" \n", Expected::Value, None, 2);
    expects("1 2", Expected::End, Some('2'), 2);
    expects("{} []", Expected::End, Some('['), 3);
    expects("null,", Expected::End, Some(','), 4);
    expects("[1]]", Expected::End, Some(']'), 3);
}

// Section 3: values.

#[test]
fn refuses_a_name_that_is_not_null_true_or_false_in_lowercase() {
    for name in [
        "Null",
        "TRUE",
        "nul",
        "nil",
        "undefined",
        "NaN",
        "Infinity",
        "a",
    ] {
        expects(name, Expected::Value, name.chars().next(), 0);
    }
    expects("[tru]", Expected::Value, Some('t'), 1);
    expects("nulll", Expected::End, Some('l'), 4);
    expects("true1", Expected::End, Some('1'), 4);
}

// Section 4: objects.

#[test]
fn keeps_the_keys_of_an_object_in_order() {
    accepts(
        r#"{"b":1,"a":{"b":null},"":"x"}"#,
        &object(vec![
            ("b", Json::Number(1.0)),
            ("a", object(vec![("b", Json::Null)])),
            ("", string("x")),
        ]),
    );
}

#[test]
fn refuses_an_object_with_a_part_missing() {
    use Expected::{Colon, CommaOrBrace, Key, Value};
    expects("{", Key, None, 1);
    expects("{a:1}", Key, Some('a'), 1);
    expects("{'a':1}", Key, Some('\''), 1);
    expects("{1:1}", Key, Some('1'), 1);
    expects("{,}", Key, Some(','), 1);
    expects(r#"{"a"}"#, Colon, Some('}'), 4);
    expects(r#"{"a" 1}"#, Colon, Some('1'), 5);
    expects(r#"{"a""#, Colon, None, 4);
    expects(r#"{"a":}"#, Value, Some('}'), 5);
    expects(r#"{"a":"#, Value, None, 5);
    expects(r#"{"a":1"#, CommaOrBrace, None, 6);
    expects(r#"{"a":1]"#, CommaOrBrace, Some(']'), 6);
    expects(r#"{"a":1 "b":2}"#, CommaOrBrace, Some('"'), 7);
    expects(r#"{"a":1,}"#, Key, Some('}'), 7);
    expects(r#"{"a":1,,"b":2}"#, Key, Some(','), 7);
    expects(r#"{"a"::1}"#, Value, Some(':'), 5);
}

#[test]
fn refuses_an_object_with_the_same_key_twice() {
    let twice = |key: &str| ErrorKind::DuplicateKey {
        key: key.to_owned(),
    };
    rejects(r#"{"a":1,"a":1}"#, twice("a"), 7);
    rejects(r#"{"b":0, "a":1, "c":2, "a":3, "b":4}"#, twice("a"), 22);
    // Two spellings of one key are the same key.
    rejects(r#"{"a/":1,"\u0061\/":2}"#, twice("a/"), 8);
    rejects(r#"[{"":[{"x":1,"x":2}],"":1}]"#, twice("x"), 13);
    // Another mistake in the object comes first, because its keys are compared once it closes.
    expects(
        r#"{"a":1,"a":2,"b"}"#,
        Expected::Colon,
        Some('}'),
        r#"{"a":1,"a":2,"b""#.len(),
    );
    // The same key in two objects, or as another object's value, is no duplicate.
    accepts(
        r#"[{"a":"a"},{"a":{"a":null}}]"#,
        &Json::Array(vec![
            object(vec![("a", string("a"))]),
            object(vec![("a", object(vec![("a", Json::Null)]))]),
        ]),
    );
}

// Section 5: arrays.

#[test]
fn reads_an_array_of_values_of_different_kinds() {
    accepts(
        r#"[null,true,-1,"a",[2],{"b":[]}]"#,
        &Json::Array(vec![
            Json::Null,
            Json::Bool(true),
            Json::Number(-1.0),
            string("a"),
            numbers(&[2.0]),
            object(vec![("b", Json::Array(Vec::new()))]),
        ]),
    );
}

#[test]
fn refuses_an_array_with_a_part_missing() {
    use Expected::{CommaOrBracket, Value};
    expects("[", Value, None, 1);
    expects("[,]", Value, Some(','), 1);
    expects("[1", CommaOrBracket, None, 2);
    expects("[1}", CommaOrBracket, Some('}'), 2);
    expects("[1 2]", CommaOrBracket, Some('2'), 3);
    expects("[1,]", Value, Some(']'), 3);
    expects("[1,,2]", Value, Some(','), 3);
    expects("[1,", Value, None, 3);
    expects("]", Value, Some(']'), 0);
}

// Section 6: numbers.

#[test]
fn reads_each_form_of_a_number() {
    for (source, value) in [
        ("0", 0.0),
        ("10", 10.0),
        ("-12", -12.0),
        ("0.5", 0.5),
        ("-0.25", -0.25),
        ("10.010", 10.01),
        ("0e0", 0.0),
        ("1e2", 100.0),
        ("1E2", 100.0),
        ("1e+2", 100.0),
        ("1e-2", 0.01),
        ("12.5E-01", 1.25),
        ("0.1e00", 0.1),
        ("9007199254740991", 9_007_199_254_740_991.0),
        ("-9007199254740992", -9_007_199_254_740_992.0),
    ] {
        accepts(source, &Json::Number(value));
        accepts(&format!("[{source}]"), &numbers(&[value]));
    }
}

/// The bits of the number that `source` reads as, which tell `-0.0` from `0.0`.
#[track_caller]
fn bits(source: &str) -> u64 {
    match parse(source.as_bytes(), &Limits::default()) {
        Ok(Json::Number(number)) => number.to_bits(),
        other => panic!("{source:?} reads as {other:?}"),
    }
}

#[test]
fn reads_the_nearest_float_to_each_number() {
    assert_eq!(bits("-0"), (-0.0_f64).to_bits());
    assert_eq!(bits("-0.0e5"), (-0.0_f64).to_bits());
    // 2^53 + 1 is halfway between two floats, and a tie goes to the even one.
    assert_eq!(bits("9007199254740993"), 2_f64.powi(53).to_bits());
    assert_eq!(bits("9007199254740993.1"), (2_f64.powi(53) + 2.0).to_bits());
    assert_eq!(bits("1.7976931348623157e308"), f64::MAX.to_bits());
    assert_eq!(bits("2.2250738585072014e-308"), f64::MIN_POSITIVE.to_bits());
    assert_eq!(bits("5e-324"), 1);
    // Below half of the smallest float, a number reads as zero, with its sign.
    assert_eq!(bits("1e-400"), 0);
    assert_eq!(bits("-1e-400"), (-0.0_f64).to_bits());
}

#[test]
fn refuses_a_number_too_large_for_a_float() {
    for (source, offset) in [("1e309", 0), ("[-1e400]", 1), ("[0, 1.8e308]", 4)] {
        rejects(source, ErrorKind::NumberOutOfRange, offset);
    }
}

#[test]
fn refuses_a_number_with_a_leading_zero() {
    rejects("01", ErrorKind::LeadingZero, 0);
    rejects("-01", ErrorKind::LeadingZero, 1);
    rejects("[00]", ErrorKind::LeadingZero, 1);
    rejects("-00.5", ErrorKind::LeadingZero, 1);
}

#[test]
fn refuses_a_number_with_digits_missing() {
    use Expected::Digit;
    expects("-", Digit, None, 1);
    expects("-a", Digit, Some('a'), 1);
    expects("--1", Digit, Some('-'), 1);
    expects("-.5", Digit, Some('.'), 1);
    expects("1.", Digit, None, 2);
    expects("[1.]", Digit, Some(']'), 3);
    expects("1.e1", Digit, Some('e'), 2);
    expects("1e", Digit, None, 2);
    expects("1E+", Digit, None, 3);
    expects("1e-", Digit, None, 3);
    expects("1e+-1", Digit, Some('-'), 3);
    expects("1e1.5", Expected::End, Some('.'), 3);
}

#[test]
fn refuses_the_number_forms_of_other_languages() {
    use Expected::{End, Value};
    expects("+1", Value, Some('+'), 0);
    expects(".5", Value, Some('.'), 0);
    expects("0x1F", End, Some('x'), 1);
    expects("1_000", End, Some('_'), 1);
    expects("1.5.2", End, Some('.'), 3);
    expects("1f", End, Some('f'), 1);
    expects("-Infinity", Expected::Digit, Some('I'), 1);
    // U+0663 is a digit in Arabic, but not in JSON.
    expects("\u{663}", Value, Some('\u{663}'), 0);
}

// Section 7: strings.

#[test]
fn reads_each_escape_of_a_string() {
    accepts(
        r#""\"\\\/\b\f\n\r\t\u0041\u00e9\u00E9\u20ac""#,
        &string("\"\\/\u{8}\u{c}\n\r\tAéé€"),
    );
    accepts(r#""a\nb\\n""#, &string("a\nb\\n"));
    accepts(r#""\u0000\u001f\u007f""#, &string("\0\u{1f}\u{7f}"));
}

#[test]
fn reads_each_character_that_needs_no_escape_as_itself() {
    accepts(
        "\"/'\u{7f}\u{80}é€\u{2028}\u{ffff}😀\u{10ffff}\"",
        &string("/'\u{7f}\u{80}é€\u{2028}\u{ffff}😀\u{10ffff}"),
    );
    accepts("\"\"", &string(""));
}

#[test]
fn reads_a_unicode_escape_for_every_character() {
    let mut source = String::from("\"");
    let mut expected = String::new();
    for character in '\0'..=char::MAX {
        for &unit in character.encode_utf16(&mut [0; 2]).iter() {
            source.push_str(&format!("\\u{unit:04x}"));
        }
        expected.push(character);
    }
    source.push('"');
    // Comparing with `==` keeps a failure from printing 12 MB.
    assert!(parse(source.as_bytes(), &Limits::default()) == Ok(Json::String(expected)));
}

#[test]
fn refuses_half_of_a_surrogate_pair() {
    for unit in 0xd800..=0xdfff {
        let half = format!("\"\\u{unit:04x}\"");
        rejects(&half, ErrorKind::UnpairedSurrogate, 1);
    }
    for source in [
        r#""\ud83d\u0041""#,
        r#""\ud83d\ud83d""#,
        r#""\ud83d\ud83d\ude00""#,
        r#""\ud83dA""#,
        r#""\ud83d\n""#,
        r#""\ude00\ud83d""#,
    ] {
        rejects(source, ErrorKind::UnpairedSurrogate, 1);
    }
    rejects(r#""\ud83d\ude00\ude00""#, ErrorKind::UnpairedSurrogate, 13);
}

#[test]
fn refuses_an_escape_that_json_does_not_define() {
    for escape in [
        "a", "v", "0", "x41", "'", "U0041", "N", "\n", " ", "é", "u", "u004", "u004g", "u+041",
        "u 041", "u{41}", "u00é",
    ] {
        rejects(&format!("\"a\\{escape}\""), ErrorKind::InvalidEscape, 2);
    }
    rejects("\"\\", ErrorKind::InvalidEscape, 1);
    rejects("\"\\u00", ErrorKind::InvalidEscape, 1);
    // The second escape of a pair is at fault itself.
    rejects(r#""\ud83d\u00""#, ErrorKind::InvalidEscape, 7);
}

#[test]
fn refuses_a_control_character_in_a_string() {
    for character in '\0'..' ' {
        rejects(
            &format!("[\"a{character}b\"]"),
            ErrorKind::ControlCharacter { character },
            3,
        );
    }
}

#[test]
fn refuses_a_string_that_is_not_closed() {
    rejects("\"", ErrorKind::UnterminatedString, 0);
    rejects("[1, \"abc", ErrorKind::UnterminatedString, 4);
    rejects(r#"{"a\""#, ErrorKind::UnterminatedString, 1);
}

// Section 8.1: UTF-8.

#[test]
fn refuses_text_that_is_not_utf8() {
    for (source, offset) in [
        (&b"\xff"[..], 0),
        (b"\"\xc3\x28\"", 1),
        (b"\"a\xc0\x80\"", 2),
        (b"\"\xed\xa0\x80\"", 1),
        (b"[1]\xf4\x90\x80\x80", 3),
        (b"\"\xe2\x82\"", 1),
        // UTF-16, which older versions of JSON allowed.
        (b"\xff\xfe[\0]\0", 0),
    ] {
        let error = parse(source, &Limits::default()).unwrap_err();
        assert_eq!(
            (error.kind(), error.offset()),
            (&ErrorKind::NotUtf8, offset),
            "{source:?}"
        );
    }
}

// The errors' text.

#[test]
fn writes_each_error_with_its_byte() {
    for (source, text) in [
        (
            "[",
            "byte 1: expected a value, found the end of the document",
        ),
        ("[1;2]", "byte 2: expected `,` or `]`, found `;`"),
        ("{1", "byte 1: expected a key in double quotes, found `1`"),
        (r#"{"a"=1}"#, "byte 4: expected `:`, found `=`"),
        ("{\"a\":1\u{0}", "byte 6: expected `,` or `}`, found U+0000"),
        ("-x", "byte 1: expected a digit, found `x`"),
        ("1 é", "byte 2: expected the end of the document, found `é`"),
        ("\"a", "byte 0: the string isn't closed"),
        (
            "\"\n\"",
            "byte 1: the control character U+000A must be escaped in a string",
        ),
        (r#""\q""#, "byte 1: the escape sequence isn't valid"),
        (
            r#""\ud800""#,
            "byte 1: the escape sequence is half of a surrogate pair",
        ),
        ("-07", "byte 1: a number can't have a leading zero"),
        ("1e999", "byte 0: the number is too large for 64 bits"),
        (
            r#"{"a\n":1,"a\n":2}"#,
            r#"byte 9: the key "a\n" is in the object twice"#,
        ),
    ] {
        assert_eq!(refused(source).to_string(), text, "{source:?}");
    }
    let error = parse(b"\xff", &Limits::default()).unwrap_err();
    assert_eq!(error.to_string(), "byte 0: the document isn't valid UTF-8");
}
