//! Hostile-input tests: documents built to reach past each limit, to nest deeper than any stack
//! allows, or to break the text in ways a fuzzer would take long to find. Each must give its
//! documented error, at the place the limit is first passed, and none may panic, overflow the
//! stack, or take more than linear time.

use lunaferra_testkit::{Source, generate_toml};
use lunaferra_toml::{Document, EditError, Error, ErrorKind, Limits, MAX_DEPTH, Toml, parse};

fn limits(depth: u32) -> Limits {
    let mut limits = Limits::default();
    limits.depth = depth;
    limits
}

/// Checks that `source` is refused under `limits` with a depth error for `limit` at `offset`.
#[track_caller]
fn too_deep(source: &str, limits: &Limits, limit: u32, offset: usize) {
    let error = parse(source.as_bytes(), limits).expect_err("the source nests too deep");
    assert_eq!(
        (error.kind(), error.offset()),
        (&ErrorKind::TooDeep { limit }, offset),
        "{source:?}"
    );
}

#[track_caller]
fn accepted(source: &str, limits: &Limits) {
    if let Err(error) = parse(source.as_bytes(), limits) {
        panic!("{source:?} was refused: {error}");
    }
}

#[test]
fn takes_nested_arrays_up_to_the_depth_limit_and_refuses_one_more() {
    accepted("a = [[[1]]]", &limits(3));
    too_deep("a = [[[[1]]]]", &limits(3), 3, 7);
    accepted("a = []", &limits(1));
    too_deep("a = []", &limits(0), 0, 4);
}

#[test]
fn takes_nested_inline_tables_up_to_the_depth_limit_and_refuses_one_more() {
    accepted("a = { b = { c = {} } }", &limits(3));
    too_deep("a = { b = { c = { d = {} } } }", &limits(3), 3, 22);
    too_deep("a = { b = [ {} ] }", &limits(2), 2, 12);
}

#[test]
fn counts_each_table_that_a_dotted_key_makes() {
    accepted("a.b.c = 1", &limits(2));
    too_deep("a.b.c.d = 1", &limits(2), 2, 4);
    too_deep("a.b = []", &limits(1), 1, 6);
    too_deep("[t]\nu.v = 1", &limits(1), 1, 4);
    too_deep("x = { a.b = 1 }", &limits(1), 1, 6);
}

#[test]
fn counts_each_table_that_a_header_makes_or_walks_through() {
    accepted("[a.b.c]", &limits(3));
    too_deep("[a.b.c.d]", &limits(3), 3, 7);
    too_deep("[a.b.c.d.e]", &limits(3), 3, 7);
    too_deep("[a.b]\nc.d.e = 1", &limits(3), 3, 8);
    too_deep("[a.b]\nc = [[]]", &limits(3), 3, 11);
}

#[test]
fn counts_an_array_of_tables_and_each_table_in_it_as_a_level_each() {
    accepted("[[a]]", &limits(2));
    too_deep("[[a]]", &limits(1), 1, 2);
    accepted("[[a]]\n[a.b]", &limits(3));
    too_deep("[[a]]\n[a.b.c]", &limits(3), 3, 11);
    too_deep("[[a]]\n[[a.b]]", &limits(3), 3, 10);
}

#[test]
fn keeps_the_depth_limit_at_most_max_depth() {
    let limit = usize::try_from(MAX_DEPTH).unwrap();
    let deep = |levels: usize| format!("a = {}{}", "[".repeat(levels), "]".repeat(levels));
    for depth in [MAX_DEPTH, MAX_DEPTH + 1, u32::MAX] {
        accepted(&deep(limit), &limits(depth));
        too_deep(&deep(limit + 1), &limits(depth), MAX_DEPTH, 4 + limit);
    }
    assert_eq!(Limits::default().depth, MAX_DEPTH);
}

#[test]
fn refuses_nesting_far_past_any_stack_without_overflowing_it() {
    let limit = usize::try_from(MAX_DEPTH).unwrap();
    let defaults = Limits::default();
    too_deep(
        &format!("a = {}", "[".repeat(1_000_000)),
        &defaults,
        MAX_DEPTH,
        4 + limit,
    );
    let inline = format!("a = {}", "{b = ".repeat(1_000));
    too_deep(&inline, &defaults, MAX_DEPTH, 4 + 5 * limit);
    let dotted = format!("{} = 1", vec!["a"; 100_000].join("."));
    too_deep(&dotted, &defaults, MAX_DEPTH, 2 * limit);
    let header = format!("[{}]", vec!["a"; 100_000].join("."));
    too_deep(&header, &defaults, MAX_DEPTH, 1 + 2 * limit);
}

#[test]
fn reads_and_drops_a_document_at_the_greatest_depth() {
    let limit = usize::try_from(MAX_DEPTH).unwrap();
    let inline = format!(
        "a = {}{}",
        "{b = ".repeat(limit - 1),
        "{}".to_owned() + &" }".repeat(limit - 1)
    );
    let table = parse(inline.as_bytes(), &Limits::default()).unwrap();
    assert_eq!(table.len(), 1);
    drop(table);
}

#[test]
fn takes_a_document_up_to_the_length_limit_and_refuses_one_byte_more() {
    let mut limits = Limits::default();
    limits.len = 9;
    accepted("a = 12345", &limits);
    let error = parse(b"a = 1\nb = 2", &limits).unwrap_err();
    assert_eq!(
        (error.kind(), error.offset(), error.line(), error.column()),
        (&ErrorKind::TooLong { len: 11, limit: 9 }, 9, 2, 4)
    );
}

#[test]
fn writes_the_length_and_depth_errors_with_their_limits() {
    let mut short = Limits::default();
    short.len = 9;
    assert_eq!(
        parse(b"a = 1\nb = 2", &short).map_err(|error| error.to_string()),
        Err(String::from(
            "line 2, column 4: the document is 11 bytes, more than the limit of 9"
        ))
    );
    assert_eq!(
        parse(b"a = [[1]]", &limits(1)).map_err(|error| error.to_string()),
        Err(String::from(
            "line 1, column 6: arrays and tables nest past the depth limit of 1"
        ))
    );
}

#[test]
fn refuses_a_document_longer_than_the_default_limit_before_reading_it() {
    let len = Limits::default().len;
    assert_eq!(len, 1_048_576);
    let mut source = vec![b'#'; len + 1];
    // A byte that isn't UTF-8 past the limit shows that the document isn't read.
    source[len] = 0xff;
    let error = parse(&source, &Limits::default()).unwrap_err();
    assert_eq!(
        error.kind(),
        &ErrorKind::TooLong {
            len: len + 1,
            limit: len
        }
    );
}

#[test]
fn refuses_text_that_isnt_utf8() {
    for (source, offset) in [
        (&b"\xff"[..], 0),
        (b"# \xc3\x28", 2),
        (b"a = 'x\xc0\x80'", 6),
        (b"a = \"\xed\xa0\x80\"", 5),
        (b"a = 1\n\xf4\x90\x80\x80", 6),
        (b"a = \"\xe2\x82\"", 5),
    ] {
        let error = parse(source, &Limits::default()).unwrap_err();
        assert_eq!(
            (error.kind(), error.offset()),
            (&ErrorKind::NotUtf8, offset)
        );
    }
}

#[test]
fn refuses_each_control_character_in_a_string_and_a_comment() {
    for byte in (0_u8..0x20)
        .filter(|&byte| byte != b'\t' && byte != b'\n')
        .chain([0x7f])
    {
        let character = char::from(byte);
        for source in [
            format!("s = \"{character}\""),
            format!("s = '{character}'"),
            format!("s = \"\"\"{character}\"\"\""),
            format!("s = '''{character}'''"),
            format!("#{character}"),
        ] {
            let error = parse(source.as_bytes(), &Limits::default()).unwrap_err();
            let ok = matches!(
                error.kind(),
                ErrorKind::ControlCharacter { character: found } if *found == character
            ) || (byte == b'\r' && *error.kind() == ErrorKind::UnterminatedString);
            assert!(ok, "{source:?}: {error}");
        }
    }
}

#[test]
fn refuses_integers_of_many_digits_and_reads_floats_of_many_digits() {
    let digits = "9".repeat(100_000);
    let error = parse(format!("a = {digits}").as_bytes(), &Limits::default()).unwrap_err();
    assert_eq!(error.kind(), &ErrorKind::IntegerOutOfRange);
    let table = parse(format!("a = {digits}.5").as_bytes(), &Limits::default()).unwrap();
    assert_eq!(
        table.get("a").map(|item| &item.value),
        Some(&Toml::from(f64::INFINITY))
    );
    let table = parse(format!("a = 0.{digits}").as_bytes(), &Limits::default()).unwrap();
    assert_eq!(
        table.get("a").map(|item| &item.value),
        Some(&Toml::from(1.0))
    );
}

#[test]
fn reads_a_table_of_many_keys() {
    let source: String = (0..100_000).map(|i| format!("k{i} = {i}\n")).collect();
    let mut limits = Limits::default();
    limits.len = 4 * 1024 * 1024;
    let table = parse(source.as_bytes(), &limits).unwrap();
    assert_eq!(table.len(), 100_000);
    assert_eq!(
        table.get("k99999").map(|item| &item.value),
        Some(&Toml::from(99_999))
    );
    let error = parse(format!("{source}k5 = 0").as_bytes(), &limits).unwrap_err();
    assert_eq!(
        error.kind(),
        &ErrorKind::DuplicateKey {
            key: String::from("k5")
        }
    );
}

/// Checks that an error's offset, line, and column describe the same place in `source`.
#[track_caller]
fn check_place(source: &[u8], error: &Error) {
    assert!(error.offset() <= source.len(), "{error}");
    let before = &source[..error.offset()];
    let newlines = before.iter().filter(|&&byte| byte == b'\n').count();
    let line_start = before
        .iter()
        .rposition(|&byte| byte == b'\n')
        .map_or(0, |i| i + 1);
    assert_eq!(
        (error.line(), error.column()),
        (newlines + 1, error.offset() - line_start + 1)
    );
}

#[test]
fn reads_or_refuses_every_prefix_of_valid_documents_with_a_consistent_place() {
    // Documents of at most 1,000 bytes keep the prefixes, which take quadratic time in all, short.
    let documents = (0..)
        .map(|seed| generate_toml(&mut Source::from_seed(seed)))
        .filter(|document| document.len() <= 1_000)
        .take(50);
    for document in documents {
        let bytes = document.as_bytes();
        for end in 0..=bytes.len() {
            let prefix = &bytes[..end];
            if let Err(error) = parse(prefix, &Limits::default()) {
                check_place(prefix, &error);
            }
        }
    }
}

#[test]
fn refuses_an_edit_past_the_length_or_depth_limit_and_keeps_the_document() {
    let mut limits = Limits::default();
    limits.len = 20;
    limits.depth = 2;
    let mut document = Document::parse(b"[t]\na = 1", &limits).unwrap();
    for (path, value) in [
        (&["t", "a"][..], Toml::from("a long string value")),
        (&["t", "a"], Toml::from(vec![Toml::from(vec![]).into()])),
        (&["u", "v", "w"], Toml::from(1)),
    ] {
        let error = document.set(path, value).unwrap_err();
        assert!(matches!(error, EditError::Parse(_)), "{error:?}");
        assert_eq!(document.as_str(), "[t]\na = 1");
    }
}
