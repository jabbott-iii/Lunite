//! Tests of the writer through the public API: the text of each kind of value, each escape, and
//! the form of each number.

use lunite_json::{Json, write};

fn string(text: &str) -> Json {
    Json::String(text.to_owned())
}

#[test]
fn writes_each_kind_of_value_on_one_line_with_no_spaces() {
    assert_eq!(write(&Json::Null), "null");
    assert_eq!(write(&Json::Bool(true)), "true");
    assert_eq!(write(&Json::Bool(false)), "false");
    assert_eq!(write(&Json::Number(-1.5)), "-1.5");
    assert_eq!(write(&string("a b")), "\"a b\"");
    assert_eq!(write(&Json::Array(Vec::new())), "[]");
    assert_eq!(write(&Json::Object(Vec::new())), "{}");
    let value = Json::Array(vec![
        Json::Null,
        Json::Object(vec![
            ("b".to_owned(), Json::Array(vec![Json::Number(1.0)])),
            ("a".to_owned(), Json::Object(Vec::new())),
            (String::new(), string("")),
        ]),
        Json::Bool(true),
    ]);
    assert_eq!(write(&value), r#"[null,{"b":[1],"a":{},"":""},true]"#);
}

#[test]
fn escapes_quotes_backslashes_and_control_characters_and_nothing_else() {
    assert_eq!(write(&string("\"\\/'")), r#""\"\\/'""#);
    let controls: String = ('\0'..' ').collect();
    assert_eq!(
        write(&string(&controls)),
        "\"\\u0000\\u0001\\u0002\\u0003\\u0004\\u0005\\u0006\\u0007\\b\\t\\n\\u000b\\f\\r\\u000e\
         \\u000f\\u0010\\u0011\\u0012\\u0013\\u0014\\u0015\\u0016\\u0017\\u0018\\u0019\\u001a\
         \\u001b\\u001c\\u001d\\u001e\\u001f\""
    );
    let plain = " \u{7f}\u{80}é\u{2028}😀\u{10ffff}";
    assert_eq!(write(&string(plain)), format!("\"{plain}\""));
    let key = Json::Object(vec![("a\n\"".to_owned(), Json::Null)]);
    assert_eq!(write(&key), r#"{"a\n\"":null}"#);
}

#[test]
fn writes_a_number_with_the_fewest_digits_that_read_back_the_same() {
    for (number, text) in [
        (0.0, "0"),
        (-0.0, "-0"),
        (3.0, "3"),
        (-20.0, "-20"),
        (1_000_000.0, "1000000"),
        (9_007_199_254_740_992.0, "9007199254740992"),
        (0.1, "0.1"),
        (0.1 + 0.2, "0.30000000000000004"),
        (1.0 / 3.0, "0.3333333333333333"),
        // The digits alone from 10⁻⁷ up to 10²¹, and an exponent outside.
        (1e-7, "0.0000001"),
        (-1.5e-7, "-0.00000015"),
        (9.9e-8, "9.9e-8"),
        (1e20, "100000000000000000000"),
        (999_999_999_999_999_900_000.0, "999999999999999900000"),
        (1e21, "1e21"),
        (-1.25e300, "-1.25e300"),
        (f64::MAX, "1.7976931348623157e308"),
        (f64::from_bits(1), "5e-324"),
    ] {
        assert_eq!(write(&Json::Number(number)), text);
    }
}

#[test]
fn writes_a_number_that_json_does_not_have_as_null() {
    for number in [f64::NAN, -f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
        assert_eq!(write(&Json::Array(vec![Json::Number(number)])), "[null]");
    }
}
