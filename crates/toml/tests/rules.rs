//! Tests of the parser against the rules of TOML 1.0.0, section by section of the spec at
//! <https://toml.io/en/v1.0.0>: each valid document gives the values the rule says, and each
//! invalid one gives the error the rule calls for, at its line and column. Many documents are the
//! spec's own examples.

use lunaferra_toml::{Error, ErrorKind, Expected, Limits, Table, Toml, parse};

/// A value as a short text: strings quoted as Rust quotes them, tables as `{key = value, ...}` in
/// the order of their keys, and dates and times as they display.
fn show(value: &Toml) -> String {
    let join = |parts: Vec<String>| parts.join(", ");
    match value {
        Toml::String(string) => format!("{string:?}"),
        Toml::Integer(integer) => integer.to_string(),
        Toml::Float(float) if float.is_nan() => String::from(if float.is_sign_negative() {
            "-nan"
        } else {
            "nan"
        }),
        Toml::Float(float) => format!("{float:?}"),
        Toml::Boolean(boolean) => boolean.to_string(),
        Toml::Datetime(datetime) => datetime.to_string(),
        Toml::Array(items) => format!(
            "[{}]",
            join(items.iter().map(|item| show(&item.value)).collect())
        ),
        Toml::Table(table) => format!("{{{}}}", join(entries(table))),
    }
}

fn entries(table: &Table) -> Vec<String> {
    table
        .iter()
        .map(|(key, item)| format!("{key} = {}", show(&item.value)))
        .collect()
}

/// Parses `source`, which must be valid, and shows its table.
fn accepted(source: &str) -> String {
    let table = parse(source.as_bytes(), &Limits::default())
        .unwrap_or_else(|error| panic!("{source:?} was refused: {error}"));
    show(&Toml::Table(table))
}

/// Parses `source`, which must be invalid, and returns the error.
fn refused(source: &[u8]) -> Error {
    parse(source, &Limits::default()).expect_err("the document is invalid")
}

/// Checks that `source` is refused with `kind` at `line` and `column`.
#[track_caller]
fn rejects(source: &str, kind: ErrorKind, line: usize, column: usize) {
    let error = refused(source.as_bytes());
    assert_eq!(
        (error.kind(), error.line(), error.column()),
        (&kind, line, column),
        "{source:?}"
    );
}

fn expected(expected: Expected, found: Option<char>) -> ErrorKind {
    ErrorKind::Expected { expected, found }
}

fn key(kind: fn(String) -> ErrorKind, key: &str) -> ErrorKind {
    kind(key.to_owned())
}

fn duplicate_key(name: &str) -> ErrorKind {
    key(|key| ErrorKind::DuplicateKey { key }, name)
}

fn duplicate_table(name: &str) -> ErrorKind {
    key(|key| ErrorKind::DuplicateTable { key }, name)
}

fn not_a_table(name: &str) -> ErrorKind {
    key(|key| ErrorKind::NotATable { key }, name)
}

fn not_an_array_of_tables(name: &str) -> ErrorKind {
    key(|key| ErrorKind::NotAnArrayOfTables { key }, name)
}

fn inline_value_extended(name: &str) -> ErrorKind {
    key(|key| ErrorKind::InlineValueExtended { key }, name)
}

fn control(character: char) -> ErrorKind {
    ErrorKind::ControlCharacter { character }
}

// The document as a whole: UTF-8, whitespace, and newlines.

#[test]
fn reads_an_empty_document_as_an_empty_table() {
    assert_eq!(accepted(""), "{}");
    assert_eq!(accepted(" \t\n\r\n# only a comment"), "{}");
}

#[test]
fn reads_lines_that_end_with_lf_or_crlf() {
    assert_eq!(accepted("a = 1\r\nb = 2\nc = 3"), "{a = 1, b = 2, c = 3}");
}

#[test]
fn refuses_a_carriage_return_that_ends_no_line() {
    rejects(
        "a = 1\rb = 2",
        expected(Expected::LineEnd, Some('\r')),
        1,
        6,
    );
    rejects("\r", expected(Expected::LineEnd, Some('\r')), 1, 1);
}

#[test]
fn refuses_a_document_that_isnt_utf8_at_its_first_bad_byte() {
    let error = refused(b"a = 1\nb = \"\xff\"\n");
    assert_eq!(
        (error.kind(), error.offset(), error.line(), error.column()),
        (&ErrorKind::NotUtf8, 11, 2, 6)
    );
}

#[test]
fn counts_columns_in_bytes() {
    // `é` takes two bytes, so the `2` is in column 10, though it is the ninth character.
    rejects("\"é\" = 1 2", expected(Expected::LineEnd, Some('2')), 1, 10);
}

// Comments.

#[test]
fn reads_comments_on_lines_of_their_own_and_after_values() {
    let source = "# This is a full-line comment\n\
                  key = \"value\"  # This is a comment at the end of a line\n\
                  another = \"# This is not a comment\"\n";
    assert_eq!(
        accepted(source),
        "{key = \"value\", another = \"# This is not a comment\"}"
    );
    assert_eq!(accepted("a = 1#no space\n#\t tab\r\n"), "{a = 1}");
}

#[test]
fn refuses_a_control_character_other_than_tab_in_a_comment() {
    rejects("# a\u{1}b\n", control('\u{1}'), 1, 4);
    rejects("a = 1 # \u{7f}", control('\u{7f}'), 1, 9);
    rejects("# a\rb", control('\r'), 1, 4);
}

// Key/value pairs.

#[test]
fn reads_a_key_and_value_with_whitespace_around_them() {
    assert_eq!(accepted("  key\t=\t  1  \n"), "{key = 1}");
}

#[test]
fn refuses_a_key_without_a_value() {
    rejects(
        "key = # INVALID",
        expected(Expected::Value, Some('#')),
        1,
        7,
    );
    rejects("key =", expected(Expected::Value, None), 1, 6);
    rejects("key\n", expected(Expected::Equals, Some('\n')), 1, 4);
}

#[test]
fn refuses_two_keys_on_one_line() {
    rejects(
        "first = \"Tom\" last = \"Preston-Werner\" # INVALID",
        expected(Expected::LineEnd, Some('l')),
        1,
        15,
    );
}

// Keys.

#[test]
fn reads_bare_keys_of_letters_digits_underscores_and_dashes() {
    assert_eq!(
        accepted("key = 1\nbare_key = 2\nbare-key = 3\n1234 = 4\n"),
        "{key = 1, bare_key = 2, bare-key = 3, 1234 = 4}"
    );
}

#[test]
fn reads_quoted_keys_as_basic_or_literal_strings() {
    let source = "\"127.0.0.1\" = 1\n\"character encoding\" = 2\n\"ʎǝʞ\" = 3\n'key2' = 4\n\
                  'quoted \"value\"' = 5\n\"\\u00E9\" = 6\n";
    assert_eq!(
        accepted(source),
        "{127.0.0.1 = 1, character encoding = 2, ʎǝʞ = 3, key2 = 4, quoted \"value\" = 5, é = 6}"
    );
}

#[test]
fn reads_empty_quoted_keys() {
    assert_eq!(accepted("\"\" = \"blank\""), "{ = \"blank\"}");
    assert_eq!(accepted("'' = 'blank'"), "{ = \"blank\"}");
}

#[test]
fn refuses_a_missing_or_malformed_key() {
    rejects(
        "= \"no key name\"",
        expected(Expected::Key, Some('=')),
        1,
        1,
    );
    rejects("$ = 1", expected(Expected::Key, Some('$')), 1, 1);
    rejects("a$ = 1", expected(Expected::Equals, Some('$')), 1, 2);
    rejects("a. = 1", expected(Expected::Key, Some('=')), 1, 4);
    rejects(".a = 1", expected(Expected::Key, Some('.')), 1, 1);
    rejects(
        "\"\"\"a\"\"\" = 1",
        expected(Expected::Equals, Some('"')),
        1,
        3,
    );
    rejects("\"abc = 1", ErrorKind::UnterminatedString, 1, 1);
    rejects("\"\\x\" = 1", ErrorKind::InvalidEscape, 1, 2);
}

#[test]
fn reads_dotted_keys_as_tables_with_whitespace_around_each_dot() {
    let source = "name = \"Orange\"\nphysical.color = \"orange\"\nphysical.shape = \"round\"\n\
                  site.\"google.com\" = true\nfruit . flavor = 'banana'\nfruit. color = 'yellow'\n";
    assert_eq!(
        accepted(source),
        "{name = \"Orange\", physical = {color = \"orange\", shape = \"round\"}, \
         site = {google.com = true}, fruit = {flavor = \"banana\", color = \"yellow\"}}"
    );
}

#[test]
fn reads_dotted_keys_of_a_table_out_of_order() {
    let source = "apple.type = \"fruit\"\norange.type = \"fruit\"\napple.skin = \"thin\"\n";
    assert_eq!(
        accepted(source),
        "{apple = {type = \"fruit\", skin = \"thin\"}, orange = {type = \"fruit\"}}"
    );
}

#[test]
fn reads_a_number_like_key_as_a_dotted_key() {
    assert_eq!(accepted("3.14159 = \"pi\""), "{3 = {14159 = \"pi\"}}");
}

#[test]
fn refuses_a_key_defined_twice_bare_or_quoted() {
    rejects(
        "name = \"Tom\"\nname = \"Pradyun\"",
        duplicate_key("name"),
        2,
        1,
    );
    rejects(
        "spelling = \"one\"\n\"spelling\" = \"two\"",
        duplicate_key("spelling"),
        2,
        1,
    );
    rejects("a.b = 1\na . 'b' = 2", duplicate_key("a.b"), 2, 5);
}

#[test]
fn names_a_key_that_isnt_bare_quoted_in_an_error() {
    rejects(
        "'my key'.\"x\" = 1\n\"my key\".x = 2",
        duplicate_key("\"my key\".x"),
        2,
        10,
    );
}

#[test]
fn refuses_a_dotted_key_through_a_value() {
    rejects(
        "fruit.apple = 1\nfruit.apple.smooth = true",
        not_a_table("fruit.apple"),
        2,
        7,
    );
    rejects("a = 1\na.b = 2", not_a_table("a"), 2, 1);
}

#[test]
fn refuses_a_dotted_key_into_an_inline_table_or_array() {
    rejects("a = {}\na.b = 1", inline_value_extended("a"), 2, 1);
    rejects("a = []\na.b = 1", inline_value_extended("a"), 2, 1);
    rejects(
        "[product]\ntype = { name = \"Nail\" }\ntype.edible = false",
        inline_value_extended("product.type"),
        3,
        1,
    );
}

#[test]
fn refuses_an_inline_table_for_a_table_that_dotted_keys_made() {
    rejects(
        "[product]\ntype.name = \"Nail\"\ntype = { edible = false }",
        duplicate_key("product.type"),
        3,
        1,
    );
}

// Strings.

#[test]
fn reads_a_basic_string_with_every_escape() {
    assert_eq!(
        accepted("str = \"I'm a string. \\\"You can quote me\\\". Name\\tJos\\u00E9\""),
        "{str = \"I'm a string. \\\"You can quote me\\\". Name\\tJosé\"}"
    );
    assert_eq!(
        accepted("s = \"\\b\\t\\n\\f\\r\\\"\\\\\\u0041\\U0001F600\""),
        "{s = \"\\u{8}\\t\\n\\u{c}\\r\\\"\\\\A😀\"}"
    );
    assert_eq!(accepted("s = \"tab\there\""), "{s = \"tab\\there\"}");
}

#[test]
fn refuses_an_escape_that_toml_doesnt_define() {
    for (source, column) in [
        ("s = \"\\x\"", 6),
        ("s = \"\\e\"", 6),
        ("s = \"a\\ b\"", 7),
        ("s = \"\\", 6),
        ("s = \"\\u12\"", 6),
        ("s = \"\\u12", 6),
        ("s = \"\\u+041\"", 6),
        ("s = \"\\u00G0\"", 6),
        ("s = \"\\uD800\"", 6),
        ("s = \"\\U00110000\"", 6),
    ] {
        rejects(source, ErrorKind::InvalidEscape, 1, column);
    }
}

#[test]
fn refuses_a_basic_or_literal_string_left_open_at_the_end_of_its_line() {
    for source in [
        "s = \"abc",
        "s = \"abc\nt = 1\"",
        "s = \"abc\r\n\"",
        "s = 'abc",
        "s = 'abc\n'",
    ] {
        rejects(source, ErrorKind::UnterminatedString, 1, 5);
    }
}

#[test]
fn refuses_a_control_character_other_than_tab_in_a_string() {
    rejects("s = \"a\u{0}b\"", control('\0'), 1, 7);
    rejects("s = \"a\u{7f}\"", control('\u{7f}'), 1, 7);
    rejects("s = \"a\rb\"", control('\r'), 1, 7);
    rejects("s = 'a\u{1f}'", control('\u{1f}'), 1, 7);
    rejects("s = \"\"\"a\u{1}\"\"\"", control('\u{1}'), 1, 9);
    rejects("s = '''a\rb'''", control('\r'), 1, 9);
}

#[test]
fn reads_a_multi_line_basic_string_without_its_first_newline() {
    assert_eq!(
        accepted("str1 = \"\"\"\nRoses are red\nViolets are blue\"\"\""),
        "{str1 = \"Roses are red\\nViolets are blue\"}"
    );
    assert_eq!(accepted("s = \"\"\"\r\na\r\nb\"\"\""), "{s = \"a\\r\\nb\"}");
    assert_eq!(accepted("s = \"\"\"\"\"\""), "{s = \"\"}");
}

#[test]
fn trims_a_line_ending_backslash_and_the_whitespace_after_it() {
    let source = "str1 = \"The quick brown fox jumps over the lazy dog.\"\n\
                  str2 = \"\"\"\n\
                  The quick brown \\\n\n\n  fox jumps over \\\n    the lazy dog.\"\"\"\n\
                  str3 = \"\"\"\\\n       The quick brown \\\n       fox jumps over \\\n       \
                  the lazy dog.\\\n       \"\"\"\nstr4 = \"\"\"a \\  \t\r\n  b\"\"\"\n";
    let dog = "\"The quick brown fox jumps over the lazy dog.\"";
    assert_eq!(
        accepted(source),
        format!("{{str1 = {dog}, str2 = {dog}, str3 = {dog}, str4 = \"a b\"}}")
    );
}

#[test]
fn reads_one_or_two_quotes_in_a_multi_line_basic_string() {
    let source = "str4 = \"\"\"Here are two quotation marks: \"\". Simple enough.\"\"\"\n\
                  str5 = \"\"\"Here are three quotation marks: \"\"\\\".\"\"\"\n\
                  str7 = \"\"\"\"This,\" she said, \"is just a pointless statement.\"\"\"\"\n\
                  str8 = \"\"\"\"\"\"\"\n";
    assert_eq!(
        accepted(source),
        "{str4 = \"Here are two quotation marks: \\\"\\\". Simple enough.\", \
         str5 = \"Here are three quotation marks: \\\"\\\"\\\".\", \
         str7 = \"\\\"This,\\\" she said, \\\"is just a pointless statement.\\\"\", \
         str8 = \"\\\"\"}"
    );
}

#[test]
fn ends_a_multi_line_string_at_three_quotes() {
    rejects(
        "str5 = \"\"\"Here are three quotation marks: \"\"\".\"\"\"",
        expected(Expected::LineEnd, Some('.')),
        1,
        46,
    );
    rejects(
        "s = \"\"\"a\"\"\"\"\"\"",
        expected(Expected::LineEnd, Some('"')),
        1,
        14,
    );
}

#[test]
fn refuses_a_multi_line_string_left_open_or_with_a_bad_escape() {
    rejects("s = \"\"\"abc\n\n", ErrorKind::UnterminatedString, 1, 5);
    rejects("s = '''abc\n", ErrorKind::UnterminatedString, 1, 5);
    rejects("s = \"\"\"\\x\"\"\"", ErrorKind::InvalidEscape, 1, 8);
    rejects("s = \"\"\"a\\ b\"\"\"", ErrorKind::InvalidEscape, 1, 9);
}

#[test]
fn reads_literal_strings_without_escapes() {
    let source = "winpath = 'C:\\Users\\nodejs\\templates'\n\
                  quoted = 'Tom \"Dubs\" Preston-Werner'\n\
                  regex = '<\\i\\c*\\s*>'\n";
    assert_eq!(
        accepted(source),
        "{winpath = \"C:\\\\Users\\\\nodejs\\\\templates\", \
         quoted = \"Tom \\\"Dubs\\\" Preston-Werner\", regex = \"<\\\\i\\\\c*\\\\s*>\"}"
    );
}

#[test]
fn reads_multi_line_literal_strings_as_they_are_written() {
    let source = "regex2 = '''I [dw]on't need \\d{2} apples'''\nlines = '''\nThe first newline is\n\
                  trimmed in raw strings.\n   All other whitespace\n   is preserved.\n'''\n\
                  quot15 = '''Here are fifteen quotation marks: \"\"\"\"\"\"\"\"\"\"\"\"\"\"\"'''\n\
                  str = ''''That,' she said, 'is still pointless.''''\nslash = '''a\\\nb'''\n";
    assert_eq!(
        accepted(source),
        "{regex2 = \"I [dw]on't need \\\\d{2} apples\", lines = \"The first newline is\\n\
         trimmed in raw strings.\\n   All other whitespace\\n   is preserved.\\n\", \
         quot15 = \"Here are fifteen quotation marks: \
         \\\"\\\"\\\"\\\"\\\"\\\"\\\"\\\"\\\"\\\"\\\"\\\"\\\"\\\"\\\"\", \
         str = \"'That,' she said, 'is still pointless.'\", slash = \"a\\\\\\nb\"}"
    );
}

#[test]
fn ends_a_multi_line_literal_string_at_three_apostrophes() {
    rejects(
        "apos15 = '''Here are fifteen apostrophes: ''''''''''''''''''",
        expected(Expected::LineEnd, Some('\'')),
        1,
        48,
    );
}

// Integers.

#[test]
fn reads_decimal_hexadecimal_octal_and_binary_integers() {
    let source = "int1 = +99\nint2 = 42\nint3 = 0\nint4 = -17\nint5 = 1_000\nint6 = 5_349_221\n\
                  int7 = 53_49_221\nint8 = 1_2_3_4_5\nint9 = +0\nint10 = -0\nhex1 = 0xDEADBEEF\n\
                  hex2 = 0xdead_beef\noct1 = 0o01234567\noct2 = 0o755\nbin1 = 0b11010110\n";
    assert_eq!(
        accepted(source),
        "{int1 = 99, int2 = 42, int3 = 0, int4 = -17, int5 = 1000, int6 = 5349221, \
         int7 = 5349221, int8 = 12345, int9 = 0, int10 = 0, hex1 = 3735928559, \
         hex2 = 3735928559, oct1 = 342391, oct2 = 493, bin1 = 214}"
    );
}

#[test]
fn reads_the_largest_and_smallest_64_bit_integers() {
    assert_eq!(
        accepted("a = 9223372036854775807\nb = -9223372036854775808\nc = 0x7FFFFFFFFFFFFFFF"),
        "{a = 9223372036854775807, b = -9223372036854775808, c = 9223372036854775807}"
    );
}

#[test]
fn refuses_an_integer_outside_64_bits() {
    for source in [
        "a = 9223372036854775808",
        "a = -9223372036854775809",
        "a = 0x8000000000000000",
        "a = 0o1000000000000000000000",
        "a = 0b1000000000000000000000000000000000000000000000000000000000000000",
    ] {
        rejects(source, ErrorKind::IntegerOutOfRange, 1, 5);
    }
}

#[test]
fn refuses_a_decimal_integer_with_a_leading_zero() {
    for source in ["a = 01", "a = +01", "a = -0_1", "a = 00"] {
        rejects(source, ErrorKind::LeadingZero, 1, 5);
    }
}

#[test]
fn refuses_a_malformed_integer() {
    for source in [
        "a = 1__2",
        "a = 1_",
        "a = 1a",
        "a = 0x",
        "a = 0x_1",
        "a = 0x1_",
        "a = +0x1",
        "a = -0o7",
        "a = 0X1",
        "a = 0xG",
        "a = 0o8",
        "a = 0b2",
        "a = 12a4-1",
        "a = 1a:00",
    ] {
        rejects(source, ErrorKind::InvalidNumber, 1, 5);
    }
    rejects("a = _1", expected(Expected::Value, Some('_')), 1, 5);
    rejects("a = +1:00", expected(Expected::LineEnd, Some(':')), 1, 7);
}

// Floats.

#[test]
fn reads_floats_with_fractions_and_exponents() {
    let source = "flt1 = +1.0\nflt2 = 3.1415\nflt3 = -0.01\nflt4 = 5e+22\nflt5 = 1e06\n\
                  flt6 = -2E-2\nflt7 = 6.626e-34\nflt8 = 224_617.445_991_228\nflt9 = -0.0\n\
                  flt10 = 0e0\nflt11 = 1e1_0\n";
    assert_eq!(
        accepted(source),
        "{flt1 = 1.0, flt2 = 3.1415, flt3 = -0.01, flt4 = 5e22, flt5 = 1000000.0, \
         flt6 = -0.02, flt7 = 6.626e-34, flt8 = 224617.445991228, flt9 = -0.0, flt10 = 0.0, \
         flt11 = 10000000000.0}"
    );
}

#[test]
fn reads_the_infinities_and_nan_with_or_without_a_sign() {
    assert_eq!(
        accepted("sf1 = inf\nsf2 = +inf\nsf3 = -inf\nsf4 = nan\nsf5 = +nan\nsf6 = -nan\n"),
        "{sf1 = inf, sf2 = inf, sf3 = -inf, sf4 = nan, sf5 = nan, sf6 = -nan}"
    );
}

#[test]
fn refuses_a_malformed_float() {
    rejects(
        "invalid_float_1 = .7",
        expected(Expected::Value, Some('.')),
        1,
        19,
    );
    for (source, column) in [
        ("invalid_float_2 = 7.", 19),
        ("invalid_float_3 = 3.e+20", 19),
        ("a = 1e", 5),
        ("a = 1e+", 5),
        ("a = 1e_1", 5),
        ("a = 1.2_", 5),
        ("a = 1.5e1.5", 5),
        ("a = -.5", 5),
        ("a = infinity", 5),
        ("a = nan1", 5),
    ] {
        rejects(source, ErrorKind::InvalidNumber, 1, column);
    }
    rejects("a = 01.5", ErrorKind::LeadingZero, 1, 5);
    rejects("a = Inf", expected(Expected::Value, Some('I')), 1, 5);
}

// Booleans.

#[test]
fn reads_true_and_false() {
    assert_eq!(
        accepted("bool1 = true\nbool2 = false"),
        "{bool1 = true, bool2 = false}"
    );
}

#[test]
fn refuses_a_misspelled_boolean() {
    rejects("a = True", expected(Expected::Value, Some('T')), 1, 5);
    rejects("a = tru", expected(Expected::Value, Some('t')), 1, 5);
    rejects("a = fals", expected(Expected::Value, Some('f')), 1, 5);
    rejects("a = falsey", expected(Expected::LineEnd, Some('y')), 1, 10);
}

// Dates and times.

#[test]
fn reads_offset_date_times() {
    let source = "odt1 = 1979-05-27T07:32:00Z\nodt2 = 1979-05-27T00:32:00-07:00\n\
                  odt3 = 1979-05-27T00:32:00.999999-07:00\nodt4 = 1979-05-27 07:32:00Z\n\
                  odt5 = 1979-05-27t07:32:00z\nodt6 = 1979-05-27T07:32:00+05:30\n";
    assert_eq!(
        accepted(source),
        "{odt1 = 1979-05-27T07:32:00Z, odt2 = 1979-05-27T00:32:00-07:00, \
         odt3 = 1979-05-27T00:32:00.999999-07:00, odt4 = 1979-05-27T07:32:00Z, \
         odt5 = 1979-05-27T07:32:00Z, odt6 = 1979-05-27T07:32:00+05:30}"
    );
}

#[test]
fn reads_the_offset_minus_zero_as_plus_zero() {
    assert_eq!(
        accepted("odt = 1979-05-27T07:32:00-00:00"),
        "{odt = 1979-05-27T07:32:00+00:00}"
    );
}

#[test]
fn reads_local_date_times_dates_and_times() {
    let source = "ldt1 = 1979-05-27T07:32:00\nldt2 = 1979-05-27 00:32:00.999999\n\
                  ld1 = 1979-05-27\nlt1 = 07:32:00\nlt2 = 00:32:00.999999\nld2 = 1979-05-27 # c\n\
                  ld3 = 0000-01-01\n";
    assert_eq!(
        accepted(source),
        "{ldt1 = 1979-05-27T07:32:00, ldt2 = 1979-05-27T00:32:00.999999, ld1 = 1979-05-27, \
         lt1 = 07:32:00, lt2 = 00:32:00.999999, ld2 = 1979-05-27, ld3 = 0000-01-01}"
    );
}

#[test]
fn keeps_the_first_nine_digits_of_a_fraction_of_a_second() {
    assert_eq!(
        accepted("lt = 00:00:00.1234567891\nlu = 00:00:00.5"),
        "{lt = 00:00:00.123456789, lu = 00:00:00.5}"
    );
}

#[test]
fn reads_leap_days_and_leap_seconds() {
    assert_eq!(
        accepted("a = 2024-02-29\nb = 2000-02-29\nc = 1990-12-31T23:59:60Z"),
        "{a = 2024-02-29, b = 2000-02-29, c = 1990-12-31T23:59:60Z}"
    );
}

#[test]
fn refuses_a_date_or_time_that_doesnt_exist_or_is_malformed() {
    for source in [
        "a = 2023-02-29",
        "a = 1900-02-29",
        "a = 1979-13-01",
        "a = 1979-00-01",
        "a = 1979-05-32",
        "a = 1979-5-27",
        "a = 1979-0a-01",
        "a = 1979-0",
        "a = 1979-05",
        "a = 1979-05-27T",
        "a = 1979-05-27T24:00:00",
        "a = 1979-05-27T07:32",
        "a = 07:60:00",
        "a = 07:00:61",
        "a = 07:32",
        "a = 07:32:00.",
        "a = 07:32:00.x",
        "a = 1979-05-27T07:32:00+24:00",
        "a = 1979-05-27T07:32:00+23:60",
        "a = 1979-05-27T07:32:00+0700",
        "a = 1979-05-27T07:32:00+7:00",
        "a = 1979-05-27T07:32:00-07:0",
    ] {
        rejects(source, ErrorKind::InvalidDatetime, 1, 5);
    }
}

#[test]
fn reads_a_space_after_a_date_as_the_end_of_the_value_unless_a_time_follows() {
    rejects(
        "a = 1979-05-27  07:32:00",
        expected(Expected::LineEnd, Some('0')),
        1,
        17,
    );
    rejects(
        "a = 1979-05-27 ab:",
        expected(Expected::LineEnd, Some('a')),
        1,
        16,
    );
    rejects(
        "a = 1979-05-27 1a:",
        expected(Expected::LineEnd, Some('1')),
        1,
        16,
    );
}

// Arrays.

#[test]
fn reads_arrays_of_any_values() {
    let source = "integers = [ 1, 2, 3 ]\ncolors = [ \"red\", \"yellow\", \"green\" ]\n\
                  nested_arrays_of_ints = [ [ 1, 2 ], [3, 4, 5] ]\n\
                  string_array = [ \"all\", 'strings', \"\"\"are the same\"\"\", '''type''' ]\n\
                  numbers = [ 0.1, 0.2, 0.5, 1, 2, 5 ]\n\
                  contributors = [\n  \"Foo Bar <foo@example.com>\",\n  \
                  { name = \"Baz Qux\", email = \"bazqux@example.com\" }\n]\n";
    assert_eq!(
        accepted(source),
        "{integers = [1, 2, 3], colors = [\"red\", \"yellow\", \"green\"], \
         nested_arrays_of_ints = [[1, 2], [3, 4, 5]], \
         string_array = [\"all\", \"strings\", \"are the same\", \"type\"], \
         numbers = [0.1, 0.2, 0.5, 1, 2, 5], contributors = [\"Foo Bar <foo@example.com>\", \
         {name = \"Baz Qux\", email = \"bazqux@example.com\"}]}"
    );
}

#[test]
fn reads_arrays_over_lines_with_comments_and_a_trailing_comma() {
    let source = "integers2 = [\n  1, 2, 3\n]\n\nintegers3 = [\n  1,\n  2, # this is ok\n]\n\
                  empty = [ ]\nblank = [\n]\ncommented = [ # c\r\n]\nspaced = [ 1 # c\n , 2 ]\n";
    assert_eq!(
        accepted(source),
        "{integers2 = [1, 2, 3], integers3 = [1, 2], empty = [], blank = [], commented = [], \
         spaced = [1, 2]}"
    );
}

#[test]
fn refuses_a_malformed_array() {
    rejects(
        "a = [1 2]",
        expected(Expected::CommaOrBracket, Some('2')),
        1,
        8,
    );
    rejects("a = [1,,2]", expected(Expected::Value, Some(',')), 1, 8);
    rejects("a = [,]", expected(Expected::Value, Some(',')), 1, 6);
    rejects("a = [1", expected(Expected::CommaOrBracket, None), 1, 7);
    rejects("a = [\n1,\n", expected(Expected::Value, None), 3, 1);
    rejects("a = [ # \u{1}\n]", control('\u{1}'), 1, 9);
}

// Tables.

#[test]
fn reads_tables_under_headers() {
    let source = "[table]\n\n[table-1]\nkey1 = \"some string\"\nkey2 = 123\n\n[table-2]\n\
                  key1 = \"another string\"\nkey2 = 456\n\n\
                  [dog.\"tater.man\"]\ntype.name = \"pug\"\n";
    assert_eq!(
        accepted(source),
        "{table = {}, table-1 = {key1 = \"some string\", key2 = 123}, \
         table-2 = {key1 = \"another string\", key2 = 456}, \
         dog = {tater.man = {type = {name = \"pug\"}}}}"
    );
}

#[test]
fn reads_headers_with_whitespace_around_their_keys() {
    let source = "[a.b.c]            # this is best practice\n\
                  [ d.e.f ]          # same as [d.e.f]\n\
                  [ g .  h  . i ]    # same as [g.h.i]\n\
                  [ j . \"ʞ\" . 'l' ]  # same as [j.\"ʞ\".'l']\n";
    assert_eq!(
        accepted(source),
        "{a = {b = {c = {}}}, d = {e = {f = {}}}, g = {h = {i = {}}}, j = {ʞ = {l = {}}}}"
    );
}

#[test]
fn reads_a_table_defined_after_the_tables_inside_it() {
    let source = "# [x] you\n# [x.y] don't\n# [x.y.z] need these\n[x.y.z.w] # for this to work\n\n\
                  [x] # defining a super-table afterward is ok\nv = 1\n";
    assert_eq!(accepted(source), "{x = {y = {z = {w = {}}}, v = 1}}");
}

#[test]
fn reads_keys_before_the_first_header_into_the_root_table() {
    let source = "# Top-level table begins.\nname = \"Fido\"\nbreed = \"pug\"\n\n\
                  # Top-level table ends.\n[owner]\n\
                  name = \"Regina Dogman\"\nmember_since = 1999-08-04\n";
    assert_eq!(
        accepted(source),
        "{name = \"Fido\", breed = \"pug\", owner = {name = \"Regina Dogman\", \
         member_since = 1999-08-04}}"
    );
}

#[test]
fn refuses_a_table_defined_twice() {
    rejects(
        "[fruit]\napple = \"red\"\n\n[fruit]\norange = \"orange\"",
        duplicate_table("fruit"),
        4,
        2,
    );
    rejects("[a.b]\n[ a . b ]", duplicate_table("a.b"), 2, 7);
}

#[test]
fn refuses_a_header_for_a_key_that_holds_a_value() {
    rejects(
        "[fruit]\napple = \"red\"\n\n[fruit.apple]\ntexture = \"smooth\"",
        not_a_table("fruit.apple"),
        4,
        8,
    );
    rejects("a = 1\n[a]", not_a_table("a"), 2, 2);
    rejects("a = 1\n[a.b]", not_a_table("a"), 2, 2);
    rejects("[[a]]\n[a]", not_a_table("a"), 2, 2);
}

#[test]
fn refuses_a_header_for_an_inline_table_or_an_array_or_a_table_inside_one() {
    rejects("a = {}\n[a]", inline_value_extended("a"), 2, 2);
    rejects("a = {}\n[a.b]", inline_value_extended("a"), 2, 2);
    rejects("a = { b = {} }\n[a.b.c]", inline_value_extended("a"), 2, 2);
    rejects("a = []\n[a.b]", inline_value_extended("a"), 2, 2);
}

#[test]
fn lets_headers_add_tables_inside_tables_that_dotted_keys_made() {
    let source = "[fruit]\napple.color = \"red\"\napple.taste.sweet = true\n\n\
                  [fruit.apple.texture]  # you can add sub-tables\nsmooth = true\n";
    assert_eq!(
        accepted(source),
        "{fruit = {apple = {color = \"red\", taste = {sweet = true}, texture = {smooth = true}}}}"
    );
    assert_eq!(
        accepted("a.b = 1\n[a.c]\nd = 2"),
        "{a = {b = 1, c = {d = 2}}}"
    );
}

#[test]
fn refuses_a_header_for_a_table_that_dotted_keys_made() {
    let source = "[fruit]\napple.color = \"red\"\napple.taste.sweet = true\n";
    rejects(
        &format!("{source}[fruit.apple]"),
        duplicate_table("fruit.apple"),
        4,
        8,
    );
    rejects(
        &format!("{source}[fruit.apple.taste]"),
        duplicate_table("fruit.apple.taste"),
        4,
        14,
    );
}

#[test]
fn refuses_dotted_keys_into_a_table_that_a_header_defined() {
    rejects(
        "[a.b.c]\nz = 9\n\n[a]\nb.c.t = \"Using dotted keys to add to [a.b.c] is not allowed\"",
        duplicate_table("a.b.c"),
        5,
        3,
    );
    rejects("[a.b]\n[a]\nb.c = 1", duplicate_table("a.b"), 3, 1);
}

#[test]
fn lets_dotted_keys_add_to_a_table_that_only_headers_of_tables_inside_it_made() {
    assert_eq!(
        accepted("[a.b.c]\n[a]\nb.d = 1"),
        "{a = {b = {c = {}, d = 1}}}"
    );
}

#[test]
fn refuses_a_malformed_header() {
    rejects("[a", expected(Expected::Bracket, None), 1, 3);
    rejects("[a\nb = 1", expected(Expected::Bracket, Some('\n')), 1, 3);
    rejects("[]", expected(Expected::Key, Some(']')), 1, 2);
    rejects("[a.]", expected(Expected::Key, Some(']')), 1, 4);
    rejects("[a] b = 1", expected(Expected::LineEnd, Some('b')), 1, 5);
    rejects("[a]]", expected(Expected::LineEnd, Some(']')), 1, 4);
}

// Inline tables.

#[test]
fn reads_inline_tables() {
    let source = "name = { first = \"Tom\", last = \"Preston-Werner\" }\npoint = { x = 1, y = 2 }\n\
                  animal = { type.name = \"pug\" }\nempty = {}\nblank = { }\nnested = {a={b={}}}\n\
                  dotted = { b.c = 1, b.d = 2 }\nlines = { a = [\n  1, # c\n] }\n";
    assert_eq!(
        accepted(source),
        "{name = {first = \"Tom\", last = \"Preston-Werner\"}, point = {x = 1, y = 2}, \
         animal = {type = {name = \"pug\"}}, empty = {}, blank = {}, nested = {a = {b = {}}}, \
         dotted = {b = {c = 1, d = 2}}, lines = {a = [1]}}"
    );
}

#[test]
fn refuses_a_malformed_inline_table() {
    rejects("a = { b = 1, }", expected(Expected::Key, Some('}')), 1, 14);
    rejects(
        "a = { b = 1,\nc = 2 }",
        expected(Expected::Key, Some('\n')),
        1,
        13,
    );
    rejects(
        "a = { b = 1\n}",
        expected(Expected::CommaOrBrace, Some('\n')),
        1,
        12,
    );
    rejects(
        "a = { b = 1 c = 2 }",
        expected(Expected::CommaOrBrace, Some('c')),
        1,
        13,
    );
    rejects("a = {", expected(Expected::Key, None), 1, 6);
    rejects("a = { b }", expected(Expected::Equals, Some('}')), 1, 9);
}

#[test]
fn refuses_a_key_defined_twice_in_an_inline_table() {
    rejects("a = { b = 1, b = 2 }", duplicate_key("a.b"), 1, 14);
    rejects("a = { b.c = 1, b = 2 }", duplicate_key("a.b"), 1, 16);
    rejects("x.y = { b = 1, 'b' = 2 }", duplicate_key("x.y.b"), 1, 16);
    rejects("[t]\na = [{ b = 1, b = 2 }]", duplicate_key("t.a.b"), 2, 15);
}

#[test]
fn refuses_a_dotted_key_in_an_inline_table_through_a_value() {
    rejects("a = { b = 1, b.c = 2 }", not_a_table("a.b"), 1, 14);
    rejects(
        "a = { b = {}, b.c = 1 }",
        inline_value_extended("a.b"),
        1,
        15,
    );
}

// Arrays of tables.

#[test]
fn reads_arrays_of_tables() {
    let source = "[[products]]\nname = \"Hammer\"\nsku = 738594937\n\n\
                  [[products]]  # empty table within the array\n\n[[products]]\nname = \"Nail\"\n\
                  sku = 284758393\n\ncolor = \"gray\"\n";
    assert_eq!(
        accepted(source),
        "{products = [{name = \"Hammer\", sku = 738594937}, {}, \
         {name = \"Nail\", sku = 284758393, color = \"gray\"}]}"
    );
}

#[test]
fn reads_tables_and_arrays_of_tables_inside_the_last_table_of_an_array() {
    let source = "[[fruits]]\nname = \"apple\"\n\n[fruits.physical]  # subtable\ncolor = \"red\"\n\
                  shape = \"round\"\n\n[[fruits.varieties]]  # nested array of tables\n\
                  name = \"red delicious\"\n\n[[fruits.varieties]]\nname = \"granny smith\"\n\n\n\
                  [[fruits]]\nname = \"banana\"\n\n[[fruits.varieties]]\nname = \"plantain\"\n";
    assert_eq!(
        accepted(source),
        "{fruits = [{name = \"apple\", physical = {color = \"red\", shape = \"round\"}, \
         varieties = [{name = \"red delicious\"}, {name = \"granny smith\"}]}, \
         {name = \"banana\", varieties = [{name = \"plantain\"}]}]}"
    );
    assert_eq!(
        accepted("[[a]]\nb.c = 1\n[[a]]\nb.c = 2"),
        "{a = [{b = {c = 1}}, {b = {c = 2}}]}"
    );
}

#[test]
fn refuses_an_array_of_tables_for_a_key_that_holds_a_table_or_a_value() {
    let source = "[fruit.physical]  # subtable, but to which parent element should it belong?\n\
                  color = \"red\"\nshape = \"round\"\n\n[[fruit]]  # \"fruit\" is a table\n";
    rejects(source, not_an_array_of_tables("fruit"), 5, 3);
    rejects(
        "[fruits.physical]\ncolor = \"red\"\n\n[[fruits.physical]]\ncolor = \"green\"",
        not_an_array_of_tables("fruits.physical"),
        4,
        10,
    );
    rejects("a = 1\n[[a]]", not_an_array_of_tables("a"), 2, 3);
}

#[test]
fn refuses_an_array_of_tables_for_a_key_that_holds_an_array() {
    rejects(
        "fruits = []\n\n[[fruits]] # Not allowed",
        inline_value_extended("fruits"),
        3,
        3,
    );
}

#[test]
fn refuses_a_table_header_for_an_array_of_tables() {
    let source = "[[fruits]]\nname = \"apple\"\n\n\
                  [[fruits.varieties]]\nname = \"red delicious\"\n\n\
                  # INVALID: This table conflicts with the previous array of tables\n\
                  [fruits.varieties]\nname = \"granny smith\"\n";
    rejects(source, not_a_table("fruits.varieties"), 8, 9);
}

#[test]
fn refuses_a_dotted_key_through_an_array_of_tables() {
    rejects("[[x.a]]\n[x]\na.b = 1", not_a_table("x.a"), 3, 1);
}

#[test]
fn refuses_a_malformed_array_of_tables_header() {
    rejects("[[a]", expected(Expected::DoubleBracket, Some(']')), 1, 4);
    rejects("[[a] ]", expected(Expected::DoubleBracket, Some(']')), 1, 4);
    rejects("[ [a]]", expected(Expected::Key, Some('[')), 1, 3);
}

// Messages.

#[test]
fn writes_each_error_as_its_place_and_a_lowercase_sentence() {
    let cases: [(&[u8], &str); 16] = [
        (
            b"a = ",
            "line 1, column 5: expected a value, found the end of the document",
        ),
        (
            b"a = 1 b",
            "line 1, column 7: expected the end of the line, found `b`",
        ),
        (
            b"a\n",
            "line 1, column 2: expected `=`, found the end of the line",
        ),
        (b"[a\r", "line 1, column 3: expected `]`, found U+000D"),
        (b"[[a]", "line 1, column 4: expected `]]`, found `]`"),
        (
            b"a = [1 }",
            "line 1, column 8: expected `,` or `]`, found `}`",
        ),
        (
            b"a = {b = 1]",
            "line 1, column 11: expected `,` or `}`, found `]`",
        ),
        (b"= 1", "line 1, column 1: expected a key, found `=`"),
        (b"\xc3", "line 1, column 1: the document isn't valid UTF-8"),
        (
            b"#\x00",
            "line 1, column 2: the control character U+0000 isn't allowed here",
        ),
        (b"a = 'b", "line 1, column 5: the string isn't closed"),
        (
            b"a = \"\\q\"",
            "line 1, column 6: the escape sequence isn't valid",
        ),
        (
            b"a = 00",
            "line 1, column 5: a decimal number can't have a leading zero",
        ),
        (b"a = 1_", "line 1, column 5: the number isn't valid"),
        (
            b"a = 0x8000000000000000",
            "line 1, column 5: the integer doesn't fit in 64 bits",
        ),
        (
            b"a = 2023-02-30",
            "line 1, column 5: the date or time isn't valid",
        ),
    ];
    for (source, message) in cases {
        assert_eq!(refused(source).to_string(), message);
    }
    let keys: [(&[u8], &str); 5] = [
        (
            b"a=1\na=2",
            "line 2, column 1: the key `a` is defined twice",
        ),
        (
            b"[a]\n[a]",
            "line 2, column 2: the table `a` is defined twice",
        ),
        (b"a=1\na.b=2", "line 2, column 1: `a` isn't a table"),
        (
            b"a=1\n[[a]]",
            "line 2, column 3: `a` isn't an array of tables",
        ),
        (
            b"a={}\na.b=1",
            "line 2, column 1: `a` was written inline and can't be added to",
        ),
    ];
    for (source, message) in keys {
        assert_eq!(refused(source).to_string(), message);
    }
}
