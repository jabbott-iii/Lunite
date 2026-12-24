//! Hostile-input tests: documents built to reach past each limit, to nest deeper than any stack
//! allows, or to make reading slow. Each must give its value or its documented error, at the place
//! the limit is first passed, and none may panic, overflow the stack, or take more than linear
//! time.

use std::thread;

use lunite_json::{ErrorKind, Expected, Json, Limits, MAX_DEPTH, parse, write};
use lunite_testkit::{Source, generate_json};

fn limits(len: usize, depth: u32) -> Limits {
    let mut limits = Limits::default();
    limits.len = len;
    limits.depth = depth;
    limits
}

fn depth(depth: u32) -> Limits {
    limits(Limits::default().len, depth)
}

/// [`MAX_DEPTH`], as a length.
const LEVELS: usize = 128;

/// Checks that `source` is refused under `limits` with `kind` at `offset`.
#[track_caller]
fn refused(source: &str, limits: &Limits, kind: &ErrorKind, offset: usize) {
    let error = parse(source.as_bytes(), limits).expect_err("the source is past a limit");
    assert_eq!((error.kind(), error.offset()), (kind, offset));
}

#[track_caller]
fn accepted(source: &str, limits: &Limits) {
    if let Err(error) = parse(source.as_bytes(), limits) {
        panic!("refused: {error}");
    }
}

#[test]
fn takes_arrays_and_objects_up_to_the_depth_limit_and_refuses_one_more() {
    let too_deep = |limit| ErrorKind::TooDeep { limit };
    accepted("1", &depth(0));
    refused("[]", &depth(0), &too_deep(0), 0);
    refused(" {}", &depth(0), &too_deep(0), 1);
    accepted("[[1],[2]]", &depth(2));
    refused("[[1],[[2]]]", &depth(2), &too_deep(2), 6);
    accepted(r#"{"a":[{"b":1}]}"#, &depth(3));
    refused(r#"{"a":[{"b":{}}]}"#, &depth(3), &too_deep(3), 11);
}

#[test]
fn keeps_the_depth_limit_at_most_max_depth() {
    let nested = |levels: usize| format!("{}{}", "[".repeat(levels), "]".repeat(levels));
    let kind = ErrorKind::TooDeep { limit: MAX_DEPTH };
    for limit in [MAX_DEPTH, MAX_DEPTH + 1, u32::MAX] {
        accepted(&nested(LEVELS), &depth(limit));
        refused(&nested(LEVELS + 1), &depth(limit), &kind, LEVELS);
    }
    assert_eq!(usize::try_from(MAX_DEPTH), Ok(LEVELS));
    assert_eq!(Limits::default().depth, MAX_DEPTH);
}

#[test]
fn refuses_nesting_far_past_any_stack_without_overflowing_it() {
    let kind = ErrorKind::TooDeep { limit: MAX_DEPTH };
    let arrays = "[".repeat(10_000_000);
    refused(&arrays, &Limits::default(), &kind, LEVELS);
    let objects = "{\"a\":".repeat(1_000_000);
    refused(&objects, &Limits::default(), &kind, 5 * LEVELS);
}

#[test]
fn reads_writes_and_drops_the_deepest_document_on_a_small_stack() {
    let source = format!("{}1{}", "[{\"a\":".repeat(64), "}]".repeat(64));
    let thread = thread::Builder::new()
        .stack_size(512 * 1024)
        .spawn(move || {
            let value = parse(source.as_bytes(), &Limits::default()).expect("128 levels");
            write(&value) == source
        });
    assert!(thread.unwrap().join().unwrap());
}

#[test]
fn takes_a_document_up_to_the_length_limit_and_refuses_one_byte_more() {
    accepted("[1, 2]", &limits(6, 1));
    refused(
        "[1, 23]",
        &limits(6, 1),
        &ErrorKind::TooLong { len: 7, limit: 6 },
        6,
    );
    refused(
        "1",
        &limits(0, 1),
        &ErrorKind::TooLong { len: 1, limit: 0 },
        0,
    );
}

#[test]
fn writes_the_length_and_depth_errors_with_their_limits() {
    let text = |source: &str, limits: &Limits| {
        parse(source.as_bytes(), limits).map_err(|error| error.to_string())
    };
    assert_eq!(
        text("[1, 23]", &limits(6, 1)),
        Err(String::from(
            "byte 6: the document is 7 bytes, more than the limit of 6"
        ))
    );
    assert_eq!(
        text("[[1]]", &depth(1)),
        Err(String::from(
            "byte 1: arrays and objects nest past the depth limit of 1"
        ))
    );
}

#[test]
fn reads_64_mb_by_default_and_refuses_one_byte_more_before_reading_it() {
    let len = Limits::default().len;
    assert_eq!(len, 67_108_864);
    let mut source = vec![b' '; len + 1];
    source[0] = b'1';
    assert_eq!(
        parse(&source[..len], &Limits::default()),
        Ok(Json::Number(1.0))
    );
    // A first byte that isn't UTF-8 shows that the longer document isn't read.
    source[0] = 0xff;
    let error = parse(&source, &Limits::default()).unwrap_err();
    let kind = ErrorKind::TooLong {
        len: len + 1,
        limit: len,
    };
    assert_eq!((error.kind(), error.offset()), (&kind, len));
}

#[test]
fn reads_an_object_of_many_keys_and_finds_one_that_is_there_twice() {
    let keys = 200_000;
    let mut source: String = (0..keys).map(|i| format!("{{\"k{i}\":{i},")).collect();
    source = source.replace('{', "");
    source.insert(0, '{');
    let offset = source.len();
    let unique = format!("{source}\"k\":0}}");
    let value = parse(unique.as_bytes(), &Limits::default()).unwrap();
    assert!(matches!(value, Json::Object(members) if members.len() == keys + 1));
    let kind = ErrorKind::DuplicateKey {
        key: String::from("k5"),
    };
    refused(
        &format!("{source}\"k5\":0}}"),
        &Limits::default(),
        &kind,
        offset,
    );
}

#[test]
fn reads_numbers_of_many_digits() {
    let digits = "9".repeat(1_000_000);
    refused(&digits, &Limits::default(), &ErrorKind::NumberOutOfRange, 0);
    let zeros = |count| "0".repeat(count);
    for (source, number) in [
        (format!("0.{digits}"), 1.0_f64),
        (format!("0.{}1", zeros(1_000_000)), 0.0),
        (format!("1{}e-1000000", zeros(1_000_000)), 1.0),
        (format!("0.{}25E+1000001", zeros(1_000_000)), 2.5),
        (format!("-12.{}1e1", zeros(1_000_000)), -120.0),
        (format!("-0.{}e5", zeros(1_000_000)), -0.0),
        // The first exponent that Rust's own `parse` gets wrong, and the one before it.
        (format!("1{}e-655359", zeros(655_359)), 1.0),
        (format!("1{}e-655360", zeros(655_360)), 1.0),
        (format!("0.{}1e655360", zeros(655_359)), 1.0),
        (format!("1e-{digits}"), 0.0),
        (format!("0e{digits}"), 0.0),
        (format!("{digits}e-{digits}"), 0.0),
    ] {
        let read = parse(source.as_bytes(), &Limits::default());
        let Ok(Json::Number(read)) = read else {
            panic!("{}... is refused", &source[..20]);
        };
        // The bits tell `-0.0` from `0.0`.
        assert_eq!(read.to_bits(), number.to_bits(), "{}...", &source[..20]);
    }
    let large = format!("[1e{digits}]");
    refused(&large, &Limits::default(), &ErrorKind::NumberOutOfRange, 1);
}

#[test]
fn reads_a_number_the_same_on_each_side_of_the_length_that_counts_as_long() {
    // Halfway between 1 and the next float, a tie goes to 1, and any digit past it to the next.
    let half = "1.00000000000000011102230246251565404236316680908203125";
    for len in 9_990..=10_010 {
        let zeros = "0".repeat(len - half.len());
        for (source, number) in [
            (format!("{half}{zeros}"), 1.0),
            (format!("{half}{zeros}1"), 1.0 + f64::EPSILON),
        ] {
            let read = parse(source.as_bytes(), &Limits::default());
            assert_eq!(read, Ok(Json::Number(number)), "{} bytes", source.len());
        }
    }
}

#[test]
fn reads_a_long_string_of_escapes_and_finds_its_end_missing() {
    let escapes = "\\u00e9\\n".repeat(500_000);
    let value = parse(format!("\"{escapes}\"").as_bytes(), &Limits::default());
    assert!(value == Ok(Json::String("é\n".repeat(500_000))));
    let open = format!("\"{escapes}");
    refused(&open, &Limits::default(), &ErrorKind::UnterminatedString, 0);
}

#[test]
fn reads_or_refuses_every_prefix_of_valid_documents_at_a_place_inside_it() {
    // Documents of at most 1,000 bytes keep the prefixes, which take quadratic time in all, short.
    let documents = (0..)
        .map(|seed| generate_json(&mut Source::from_seed(seed)))
        .filter(|document| (50..=1_000).contains(&document.len()))
        .take(50);
    for document in documents {
        for end in 0..document.len() {
            if let Err(error) = parse(&document.as_bytes()[..end], &Limits::default()) {
                assert!(error.offset() <= end, "{error}");
            }
        }
    }
}

#[test]
fn names_what_is_missing_from_a_document_that_ends_too_soon() {
    let source = r#"{"a": [1, -2.5e3]}"#;
    for (end, expected) in [
        (0, Expected::Value),
        (1, Expected::Key),
        (4, Expected::Colon),
        (5, Expected::Value),
        (7, Expected::Value),
        (8, Expected::CommaOrBracket),
        (9, Expected::Value),
        (11, Expected::Digit),
        (13, Expected::Digit),
        (15, Expected::Digit),
        (17, Expected::CommaOrBrace),
    ] {
        let kind = ErrorKind::Expected {
            expected,
            found: None,
        };
        refused(&source[..end], &Limits::default(), &kind, end);
    }
}

#[test]
fn keeps_no_spare_room_in_small_arrays_and_objects() {
    // `Vec` starts with room for four items, which many small arrays would multiply.
    let value = parse(br#"[[0],{"a":0}]"#, &Limits::default());
    let Ok(Json::Array(items)) = value else {
        panic!("the source reads as {value:?}");
    };
    assert_eq!((items.len(), items.capacity()), (2, 2));
    let [Json::Array(array), Json::Object(object)] = items.as_slice() else {
        panic!("the source reads as {items:?}");
    };
    assert_eq!((array.capacity(), object.capacity()), (1, 1));
}
