//! The JSON format of diagnostics and of the errors that stop a script, for programs to read, as
//! the [diagnostics spec] describes: [`diagnostic`] writes a problem that has a code, and [`error`]
//! a runtime error, or a limit that stopped the script (ADR-0084: the errors of `run` as JSON on
//! standard error). [`test`] writes how a test of `lunite test` ended, with the object of the error
//! that failed it inside.
//!
//! ```text
//! {"type":"limit","message":"memory limit of 1000 bytes reached (Limits::memory)","seed":"7"}
//! ```
//!
//! Each gives one object, which [`line`] writes on one line that ends with a line feed. The field
//! names are stable, so that a program can rely on them.
//!
//! [diagnostics spec]: https://github.com/jabbott-iii/Lunite/blob/main/docs/specs/diagnostics.md#the-json-format

use std::path::Path;

use lunite::{Error, TraceFrame};
use lunite_json::{Json, write};
use lunite_syntax::{Diagnostic, Edit, Fix, LineMap};

/// Where a problem starts, as an object's `file`, `line`, and `column` hold it.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Place<'a> {
    /// The file, as the command line names it.
    file: &'a Path,
    /// The line, counted from 1.
    line: u32,
    /// The column, counted from 1, in bytes.
    column: u32,
}

impl<'a> Place<'a> {
    /// Returns the place of the byte at `offset` in `file`, whose line map is `lines`.
    pub(crate) fn new(file: &'a Path, lines: &LineMap, offset: u32) -> Self {
        let (line, column) = lines.line_col(offset);
        Self { file, line, column }
    }
}

/// Returns the object of `diagnostic`, which starts at `place`. The offsets of its fixes count from
/// `skipped` bytes into the file, where the source that the tool read starts, and the object's
/// count from the start of the file.
pub(crate) fn diagnostic(place: Place<'_>, diagnostic: &Diagnostic, skipped: u32) -> Json {
    let notes = diagnostic.notes.iter().cloned().map(Json::String).collect();
    let fixes = diagnostic
        .fixes
        .iter()
        .filter_map(|fix| fix_object(fix, skipped))
        .collect();
    let [file, line, column] = place_fields(Some(place));
    object(vec![
        ("type", string("diagnostic")),
        ("message", string(&diagnostic.message)),
        file,
        line,
        column,
        ("code", string(diagnostic.code)),
        ("severity", string(diagnostic.severity)),
        ("notes", Json::Array(notes)),
        ("fixes", Json::Array(fixes)),
    ])
}

/// Returns the object of `error`, which stopped a script in a state whose seed was `seed`: of the
/// type `limit` for a limit's error, and otherwise of the type `error`, with `place`, where the
/// error points in the script, if it does.
///
/// Only a runtime error has a hint and frames, so any other error, such as one of the compiler's
/// own, which has no code, has `null` and an empty list in their place.
pub(crate) fn error(error: &Error, place: Option<Place<'_>>, seed: u64) -> Json {
    let message = ("message", string(error));
    // A string, because many programs read a number as an `f64`, which can't hold every seed.
    let seed = ("seed", string(seed));
    if matches!(error, Error::Limit(_)) {
        return object(vec![("type", string("limit")), message, seed]);
    }
    let (hint, traceback) = match error {
        Error::Runtime(error) => (error.hint.clone(), error.traceback.as_slice()),
        _ => (None, &[][..]),
    };
    let [file, line, column] = place_fields(place);
    object(vec![
        ("type", string("error")),
        message,
        file,
        line,
        column,
        ("hint", hint.map_or(Json::Null, Json::String)),
        (
            "traceback",
            Json::Array(traceback.iter().map(frame_object).collect()),
        ),
        seed,
    ])
}

/// Returns the object of the test in `file`, which passed, or else failed with an error, whose
/// object `failure` holds, after it wrote the text beside it. Only a test that failed has the
/// fields `error` and `output`, so a run whose tests all pass costs its reader little.
pub(crate) fn test(file: &Path, failure: Option<(Json, &[u8])>) -> Json {
    let mut fields = vec![
        ("type", string("test")),
        ("file", string(file.display())),
        ("passed", Json::Bool(failure.is_none())),
    ];
    if let Some((error, output)) = failure {
        fields.push(("error", error));
        fields.push(("output", string(String::from_utf8_lossy(output))));
    }
    object(fields)
}

/// Returns the fields `file`, `line`, and `column` of an object, each `null` without a place.
fn place_fields(place: Option<Place<'_>>) -> [(&'static str, Json); 3] {
    [
        (
            "file",
            place.map_or(Json::Null, |place| string(place.file.display())),
        ),
        ("line", number(place.map(|place| place.line))),
        ("column", number(place.map(|place| place.column))),
    ]
}

/// Returns the object of `fix`, whose offsets count from `skipped` bytes into the file, or `None`
/// when it writes bytes that aren't valid UTF-8, which JSON can't hold: a program that applied it
/// with U+FFFD in their place would damage the file.
fn fix_object(fix: &Fix, skipped: u32) -> Option<Json> {
    fix.edits
        .iter()
        .map(|edit| edit_object(edit, skipped))
        .collect::<Option<_>>()
        .map(|edits| {
            object(vec![
                ("message", string(&fix.message)),
                ("edits", Json::Array(edits)),
            ])
        })
}

/// Returns the object of `edit`, as [`fix_object`] says.
fn edit_object(edit: &Edit, skipped: u32) -> Option<Json> {
    str::from_utf8(&edit.text).ok().map(|text| {
        let offset = |offset: u32| number(Some(offset.saturating_add(skipped)));
        object(vec![
            ("start", offset(edit.span.start)),
            ("end", offset(edit.span.end)),
            ("text", string(text)),
        ])
    })
}

/// Returns the object of `frame`, a call that an error left.
fn frame_object(frame: &TraceFrame) -> Json {
    object(vec![
        ("chunk", string(String::from_utf8_lossy(&frame.chunk))),
        ("line", number(frame.line)),
        ("function", string(String::from_utf8_lossy(&frame.function))),
    ])
}

/// Returns the text of `value` as a JSON string.
fn string(value: impl ToString) -> Json {
    Json::String(value.to_string())
}

/// Returns `value` as a JSON number, or `null` without one.
fn number(value: Option<u32>) -> Json {
    value.map_or(Json::Null, |value| Json::Number(f64::from(value)))
}

/// Returns the JSON object of `fields`, in their order.
fn object(fields: Vec<(&str, Json)>) -> Json {
    Json::Object(
        fields
            .into_iter()
            .map(|(name, value)| (name.to_owned(), value))
            .collect(),
    )
}

/// Returns `object` as one line, which ends with a line feed.
///
/// The writer escapes the control characters below U+0020. This escapes the others too, from U+007F
/// to U+009F, which could move a terminal's cursor, and the line and paragraph separators, U+2028
/// and U+2029. Some programs, such as those that call Python's `splitlines`, also break a line at
/// U+0085, U+2028, and U+2029, so without the escapes they would cut the object in two. The
/// characters outside a string are all ASCII, so each of these is in a string, where JSON allows
/// the escape.
pub(crate) fn line(object: &Json) -> String {
    let mut line = String::new();
    for c in write(object).chars() {
        if c.is_control() || matches!(c, '\u{2028}' | '\u{2029}') {
            line.push_str(&format!("\\u{:04x}", u32::from(c)));
        } else {
            line.push(c);
        }
    }
    line.push('\n');
    line
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use lunite::{Error, Limit, Lua, Options};
    use lunite_json::{Json, Limits, parse};
    use lunite_syntax::{Code, Diagnostic, Edit, Fix, LineMap, Severity, SourceId, Span, Tool};
    use lunite_testkit::{Config, Source};

    use super::{Place, diagnostic, error, line, test};

    /// The span from `start` to `end` in the tests' one source.
    fn span(start: u32, end: u32) -> Span {
        Span {
            source: SourceId::new(0),
            start,
            end,
        }
    }

    /// The object on `line`, which must be the line's only one and end it.
    fn object(line: &str) -> Json {
        let text = line.strip_suffix('\n').expect("the line ends");
        // The characters at which some program or other ends a line.
        let breaks = |c: char| c.is_control() || matches!(c, '\u{2028}' | '\u{2029}');
        assert!(!text.contains(breaks), "{text:?}");
        parse(text.as_bytes(), &Limits::default()).expect("the line is one JSON value")
    }

    /// The error that running `source` in a new state raises.
    fn raised(source: &[u8]) -> Error {
        let mut lua = Lua::new(Options::default()).expect("the state is made");
        lua.load(source)
            .name("=chunk")
            .exec()
            .expect_err("the chunk raises an error")
    }

    #[test]
    fn writes_every_field_of_a_diagnostic_with_offsets_in_the_file() {
        let code = Code::new(Tool::Parser, 13);
        let mut found = Diagnostic::new(code, Severity::Error, "'x' expected", span(2, 3));
        found.notes = vec![String::from("one"), String::from("two")];
        found.fixes = vec![
            Fix {
                message: String::from("both"),
                edits: vec![
                    Edit {
                        span: span(0, 1),
                        text: b"\"\\\n".to_vec(),
                    },
                    Edit {
                        span: span(2, 2),
                        text: Vec::new(),
                    },
                ],
            },
            // JSON can't hold the bytes of this one, so the object leaves it out.
            Fix {
                message: String::from("not UTF-8"),
                edits: vec![Edit {
                    span: span(0, 1),
                    text: b"caf\xe9".to_vec(),
                }],
            },
        ];
        // The tool read the source from the file's fourth byte on.
        let lines = LineMap::new(b"#!\na\nb").expect("the source is short");
        let place = Place::new(Path::new("a \"b\".lit"), &lines, 5);
        assert_eq!(
            line(&diagnostic(place, &found, 3)),
            concat!(
                r#"{"type":"diagnostic","message":"'x' expected","file":"a \"b\".lit","#,
                r#""line":3,"column":1,"code":"P0013","severity":"error","notes":["one","two"],"#,
                r#""fixes":[{"message":"both","edits":[{"start":3,"end":4,"text":"\"\\\n"},"#,
                r#"{"start":5,"end":5,"text":""}]}]}"#,
                "\n"
            )
        );
    }

    #[test]
    fn writes_a_limit_with_its_message_and_the_whole_seed() {
        assert_eq!(
            line(&error(
                &Error::Limit(Limit::Instructions(5)),
                None,
                u64::MAX
            )),
            concat!(
                r#"{"type":"limit","message":"#,
                r#""instruction limit of 5 reached in one call (Limits::instructions)","#,
                r#""seed":"18446744073709551615"}"#,
                "\n"
            )
        );
    }

    #[test]
    fn writes_an_error_that_is_not_the_scripts_without_a_place_a_hint_or_frames() {
        assert_eq!(
            line(&error(
                &Error::Syntax(b"a.lit:1: caf\xe9".to_vec()),
                None,
                0
            )),
            concat!(
                "{\"type\":\"error\",\"message\":\"a.lit:1: caf\u{fffd}\",",
                r#""file":null,"line":null,"column":null,"hint":null,"traceback":[],"seed":"0"}"#,
                "\n"
            )
        );
    }

    #[test]
    fn writes_the_frames_of_native_functions_without_a_line() {
        let raised = raised(b"local function f()\n  error('x', 0)\nend\nf()\n");
        assert_eq!(
            line(&error(&raised, None, 7)),
            concat!(
                r#"{"type":"error","message":"x","file":null,"line":null,"column":null,"#,
                r#""hint":null,"traceback":["#,
                r#"{"chunk":"[C]","line":null,"function":"global 'error'"},"#,
                r#"{"chunk":"chunk","line":2,"function":"local 'f'"},"#,
                r#"{"chunk":"chunk","line":4,"function":"main chunk"}],"seed":"7"}"#,
                "\n"
            )
        );
    }

    #[test]
    fn writes_a_test_with_its_error_and_output_only_when_it_failed() {
        let file = Path::new("tests/a.lit");
        assert_eq!(
            line(&test(file, None)),
            concat!(
                r#"{"type":"test","file":"tests/a.lit","passed":true}"#,
                "\n"
            )
        );
        let limit = error(&Error::Limit(Limit::Memory(9)), None, 1);
        assert_eq!(
            line(&test(file, Some((limit, b"caf\xe9\n\x7f")))),
            concat!(
                r#"{"type":"test","file":"tests/a.lit","passed":false,"error":"#,
                r#"{"type":"limit","message":"memory limit of 9 bytes reached (Limits::memory)","#,
                r#""seed":"1"},"output":"caf"#,
                "\u{fffd}",
                r#"\n\u007f"}"#,
                "\n"
            )
        );
    }

    #[test]
    fn writes_one_line_that_reads_back_for_every_message() {
        // Bytes that end a line for some program, that JSON escapes, or that aren't UTF-8.
        let pieces: [&[u8]; 14] = [
            b"a",
            b"\n",
            b"\r",
            b"\0",
            b"\x1b[2J",
            b"\x7f",
            b"\"",
            b"\\",
            b"\\u0041",
            b"\xff",
            b"\xe2\x80",
            b"\xe2\x80\xa8",
            b"\xe2\x80\xa9",
            b"\xc2\x85",
        ];
        Config::default().assert(
            |source: &mut Source| {
                let count = source.below(12);
                (0..count)
                    .flat_map(|_| {
                        let piece = usize::try_from(source.below(14)).expect("the index fits");
                        pieces[piece].to_vec()
                    })
                    .collect::<Vec<u8>>()
            },
            |message: &Vec<u8>| {
                let line = line(&error(&Error::Syntax(message.clone()), None, 0));
                let object = object(&line);
                let read = object.get("message").and_then(Json::as_str);
                let expected = String::from_utf8_lossy(message);
                read == Some(&*expected)
            },
        );
    }
}
