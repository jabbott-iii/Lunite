//! Runs `lunite run` and `lunite parse` with `--format json` the way a program would, on real
//! scripts, and checks each object they write to standard error, that standard output holds the
//! same bytes as in the text format, and that a run with an object's seed gives the same object.
//! `docs/specs/diagnostics.md` gives the format. `tests/crates.rs` runs a script crate's program
//! this way.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

use lunite_json::{Json, Limits};

/// An empty folder of the test's own.
fn folder(name: &str) -> PathBuf {
    let folder = Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join("json")
        .join(name);
    if folder.exists() {
        fs::remove_dir_all(&folder).expect("the folder of an earlier run can be removed");
    }
    fs::create_dir_all(&folder).expect("the test's folder can be made");
    folder
}

/// Writes `contents` to `a.lit` in a folder of the test's own, `name`, and returns the folder.
fn script(name: &str, contents: impl AsRef<[u8]>) -> PathBuf {
    let folder = folder(name);
    fs::write(folder.join("a.lit"), contents).expect("the script can be written");
    folder
}

/// Runs `lunite` with `args` in `folder`, with no input.
fn lunite(folder: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_lunite"))
        .args(args)
        .current_dir(folder)
        .env_remove("RUST_BACKTRACE")
        .env_remove("LUNITE_INIT")
        .stdin(Stdio::null())
        .output()
        .expect("the binary runs")
}

fn stderr(output: &Output) -> &str {
    std::str::from_utf8(&output.stderr).expect("the errors are UTF-8")
}

/// Runs `a.lit` in `folder` with `--format json`, the seed 7, and `options`, checks that it exits
/// with status 1, and returns what it wrote to standard error.
fn run_json(folder: &Path, options: &[&str]) -> String {
    let mut args = vec!["run", "--format", "json", "--seed", "7"];
    args.extend_from_slice(options);
    args.push("a.lit");
    let output = lunite(folder, &args);
    assert_eq!(output.status.code(), Some(1), "{output:?}");
    stderr(&output).to_owned()
}

/// The JSON value that `line` holds.
fn read(line: &str) -> Json {
    lunite_json::parse(line.as_bytes(), &Limits::default())
        .unwrap_or_else(|error| panic!("{line:?} isn't JSON: {error}"))
}

/// The number that `value` holds.
fn number(value: Option<&Json>) -> usize {
    match value {
        Some(Json::Number(number)) => format!("{number}").parse().expect("a whole number"),
        other => panic!("{other:?} isn't a number"),
    }
}

/// `source` after the edits of the first fix of `object`, a diagnostic's.
fn fixed(object: &Json, source: &[u8]) -> Vec<u8> {
    let fixes = object
        .get("fixes")
        .and_then(Json::as_array)
        .expect("a list");
    let edits = fixes[0].get("edits").and_then(Json::as_array);
    let mut source = source.to_vec();
    // From the last edit to the first, so that each offset still holds.
    for edit in edits.expect("a list").iter().rev() {
        let text = edit.get("text").and_then(Json::as_str).expect("a string");
        let range = number(edit.get("start"))..number(edit.get("end"));
        source.splice(range, text.bytes());
    }
    source
}

#[test]
fn standard_output_and_the_status_are_the_same_in_both_formats() {
    let folder = script("same-output", "");
    for (source, status) in [
        (&b"print('done')\n"[..], 0),
        (
            b"io.write('caf\xe9\\0\\n{\"type\":1}\\nhalf')\nlocal t\nt.x = 1\n",
            1,
        ),
        (
            b"setmetatable({}, {__gc = function() print('gc') end})\nerror('x')\n",
            1,
        ),
        (b"print(1)\nx = = 1\n", 1),
        (b"print(1)\nos.exit(7)\n", 7),
    ] {
        fs::write(folder.join("a.lit"), source).expect("the script can be written");
        let source = String::from_utf8_lossy(source);
        for command in [&["run"][..], &["parse", "--tree"]] {
            let run = |format: &[&str]| {
                let args: Vec<&str> = [command, format, &["a.lit"]].concat();
                lunite(&folder, &args)
            };
            let plain = run(&[]);
            let text = run(&["--format", "text"]);
            let json = run(&["--format", "json"]);
            assert_eq!(plain, text, "{command:?} {source}");
            assert_eq!(json.stdout, plain.stdout, "{command:?} {source}");
            assert_eq!(json.status, plain.status, "{command:?} {source}");
            // Only a command that failed reports anything, in either format.
            assert_eq!(
                json.stderr.is_empty(),
                plain.stderr.is_empty(),
                "{command:?} {source}"
            );
            if command == ["run"] {
                assert_eq!(json.status.code(), Some(status), "{source}");
            }
        }
    }
}

#[test]
fn a_runtime_error_has_its_message_place_hint_traceback_and_seed() {
    let folder = script(
        "runtime",
        "\
local function greet(name)
  pirnt('hello', name)
end

print('start')
greet('you')
",
    );
    assert_eq!(
        run_json(&folder, &[]),
        concat!(
            r#"{"type":"error","#,
            r#""message":"a.lit:2: attempt to call a nil value (global 'pirnt')","#,
            r#""file":"a.lit","line":2,"column":3,"hint":"did you mean `print`?","#,
            r#""traceback":[{"chunk":"a.lit","line":2,"function":"local 'greet'"},"#,
            r#"{"chunk":"a.lit","line":6,"function":"main chunk"}],"seed":"7"}"#,
            "\n"
        )
    );
}

#[test]
fn a_run_with_the_seed_of_an_object_gives_the_same_object_and_output() {
    // The message and the output hold what only the state's seed decides: the order of a table's
    // keys, and random numbers.
    let folder = script(
        "seed",
        "\
words, order = {}, {}
for i = 0, 50 do words[f'key{i}'] = i end
for key in pairs(words) do order[#order] = key end
print(table.concat(order, ' '), math.random(0))
error(f'first {order[0]}, random {math.random(0)}')
",
    );
    let drawn = |_| lunite(&folder, &["run", "--format", "json", "a.lit"]);
    let runs: Vec<Output> = (0..2).map(drawn).collect();
    let seeds: Vec<String> = runs
        .iter()
        .map(|run| {
            let object = read(stderr(run));
            let seed = object.get("seed").and_then(Json::as_str);
            seed.expect("the object has a seed").to_owned()
        })
        .collect();
    // Two runs draw the same 64-bit seed once in 2^64.
    assert_ne!(seeds[0], seeds[1]);
    for (run, seed) in runs.iter().zip(&seeds) {
        let again = lunite(
            &folder,
            &["run", "--seed", seed, "--format", "json", "a.lit"],
        );
        assert_eq!(&again, run);
    }
}

#[test]
fn a_place_counts_lines_and_columns_in_the_whole_file() {
    // The byte order mark's three bytes come before the first character of line 1, and `run` skips
    // them, and a first line that starts with `#`, when it reads the code.
    for (name, source, line, column) in [
        ("mark", &b"\xEF\xBB\xBFlocal t; t.x = 1\n"[..], 1, 13),
        ("hash", b"#!/usr/bin/env lunite\nlocal t; t.x = 1\n", 2, 10),
        ("both", b"\xEF\xBB\xBF#!x\nlocal t; t.x = 1\n", 2, 10),
        // A column counts bytes, so the two of `é` count as two.
        ("bytes", "local t, s = nil, 'é' t.x = 1\n".as_bytes(), 1, 24),
    ] {
        let object = read(&run_json(&script(name, source), &[]));
        assert_eq!(
            (number(object.get("line")), number(object.get("column"))),
            (line, column),
            "{name}"
        );
    }
}

#[test]
fn an_error_that_points_at_no_place_in_the_script_has_null_for_its_place() {
    let folder = script("no-place", "");
    fs::write(
        folder.join("module.lit"),
        "local t\n\nreturn function() return t.x end\n",
    )
    .expect("the module can be written");
    for (source, message, traceback) in [
        // An error that `error` raised.
        (
            "error('stop')\n",
            "a.lit:1: stop",
            r#"[{"chunk":"[C]","line":null,"function":"global 'error'"},{"chunk":"a.lit","line":1,"function":"main chunk"}]"#,
        ),
        // An error value that isn't a string.
        (
            "error({})\n",
            "(error object is a table value)",
            r#"[{"chunk":"[C]","line":null,"function":"global 'error'"},{"chunk":"a.lit","line":1,"function":"main chunk"}]"#,
        ),
        // An error in another chunk, whose name and line the first frame gives.
        (
            "load('local t\\nt.x = 1', '=other')()\n",
            "other:2: attempt to index a nil value (local 't')",
            r#"[{"chunk":"other","line":2,"function":"main chunk"},{"chunk":"a.lit","line":1,"function":"main chunk"}]"#,
        ),
    ] {
        fs::write(folder.join("a.lit"), source).expect("the script can be written");
        assert_eq!(
            run_json(&folder, &[]),
            format!(
                "{{\"type\":\"error\",\"message\":\"{message}\",\"file\":null,\"line\":null,\
                 \"column\":null,\"hint\":null,\"traceback\":{traceback},\"seed\":\"7\"}}\n"
            ),
            "{source}"
        );
    }

    // The same for an error in a module.
    fs::write(folder.join("a.lit"), "local f = require('module')\nf()\n")
        .expect("the script can be written");
    let object = read(&run_json(&folder, &[]));
    for field in ["file", "line", "column"] {
        assert_eq!(object.get(field), Some(&Json::Null), "{field}");
    }
    let frames = object.get("traceback").and_then(Json::as_array);
    let first = &frames.expect("a list")[0];
    let chunk = first.get("chunk").and_then(Json::as_str);
    assert!(chunk.is_some_and(|chunk| chunk.ends_with("module.lit")));
    assert_eq!(number(first.get("line")), 3);
}

#[test]
fn an_error_in_a_precompiled_script_has_null_for_its_place() {
    let folder = script(
        "precompiled",
        "\
local dumped = string.dump(load('local t; t.x = 1', '@a.lit'))
io.open('a.lit', 'wb'):write(dumped):close()
",
    );
    let written = lunite(&folder, &["run", "a.lit"]);
    assert_eq!(written.status.code(), Some(0), "{written:?}");
    assert_eq!(
        run_json(&folder, &[]),
        concat!(
            r#"{"type":"error","message":"a.lit:1: attempt to index a nil value (local 't')","#,
            r#""file":null,"line":null,"column":null,"hint":null,"#,
            r#""traceback":[{"chunk":"a.lit","line":1,"function":"main chunk"}],"seed":"7"}"#,
            "\n"
        )
    );
}

#[test]
fn a_limit_has_its_message_and_the_seed() {
    let folder = script("limits", "print('start')\nwhile true do end\n");
    assert_eq!(
        run_json(&folder, &["--instructions", "1000"]),
        concat!(
            r#"{"type":"limit","message":"#,
            r#""instruction limit of 1000 reached in one call (Limits::instructions)","seed":"7"}"#,
            "\n"
        )
    );
    // The memory limit can stop the state before the script starts.
    assert_eq!(
        run_json(&folder, &["--memory", "1"]),
        concat!(
            r#"{"type":"limit","message":"memory limit of 1 bytes reached (Limits::memory)","#,
            r#""seed":"7"}"#,
            "\n"
        )
    );
    // A drawn seed is reported too.
    let output = lunite(
        &folder,
        &["run", "--format", "json", "--memory", "1", "a.lit"],
    );
    let object = read(stderr(&output));
    let seed = object.get("seed").and_then(Json::as_str);
    assert!(seed.is_some_and(|seed| seed.parse::<u64>().is_ok()));
}

#[test]
fn a_syntax_error_is_a_diagnostic_with_its_code_notes_and_fixes() {
    let folder = script("syntax", "print(1)\nif x:\n  print(2)\nend\n");
    let expected = concat!(
        r#"{"type":"diagnostic","message":"'then' expected near 'end'","#,
        r#""file":"a.lit","line":4,"column":1,"code":"P0013","severity":"error","#,
        r#""notes":["write `then` in place of the `:` at the end of line 2"],"#,
        r#""fixes":[{"message":"replace ':' with 'then'","#,
        r#""edits":[{"start":13,"end":14,"text":" then"}]}]}"#,
        "\n"
    );
    assert_eq!(run_json(&folder, &[]), expected);
    // `parse` writes the same object for the same error.
    let parsed = lunite(&folder, &["parse", "--format", "json", "a.lit"]);
    assert_eq!(stderr(&parsed), expected);
}

#[test]
fn a_fix_counts_its_offsets_from_the_start_of_the_file() {
    for (name, before) in [
        ("fix-plain", &b""[..]),
        ("fix-mark", b"\xEF\xBB\xBF"),
        ("fix-hash", b"#!/usr/bin/env lunite\n"),
        ("fix-both", b"\xEF\xBB\xBF#!/usr/bin/env lunite\n"),
    ] {
        let source = [before, b"local x = 1\nif x:\n  print('fixed')\nend\n"].concat();
        let folder = script(name, &source);
        for args in [
            &["run", "--format", "json", "a.lit"][..],
            &["parse", "--format", "json", "a.lit"],
        ] {
            let output = lunite(&folder, args);
            let object = read(stderr(&output));
            let expected = [before, b"local x = 1\nif x then\n  print('fixed')\nend\n"].concat();
            assert_eq!(fixed(&object, &source), expected, "{name} {args:?}");
        }
    }
}

#[test]
fn parse_writes_an_object_on_a_line_of_its_own_for_each_error() {
    let folder = script("several", "x = = 1\nprint('a)\ny = 2 2\n");
    let text = lunite(&folder, &["parse", "a.lit"]);
    let json = lunite(&folder, &["parse", "--format", "json", "a.lit"]);
    assert_eq!(json.status.code(), Some(1));
    // Each error of the text format starts with a line of this form, which the object's fields make.
    let headers: Vec<&str> = stderr(&text)
        .lines()
        .filter(|line| line.starts_with("a.lit:"))
        .collect();
    let objects: Vec<String> = stderr(&json)
        .lines()
        .map(|line| {
            let object = read(line);
            let string = |field| object.get(field).and_then(Json::as_str).expect("a string");
            format!(
                "{}:{}:{}: {}[{}]: {}",
                string("file"),
                number(object.get("line")),
                number(object.get("column")),
                string("severity"),
                string("code"),
                string("message")
            )
        })
        .collect();
    assert!(headers.len() > 2, "{headers:?}");
    assert_eq!(objects, headers);
}

#[test]
fn an_error_of_the_compiler_has_no_code() {
    for (name, source, message) in [
        (
            "goto",
            &b"goto done\n"[..],
            "a.lit:1: no visible label 'done' for <goto> at line 1",
        ),
        (
            "damaged",
            b"\x1bLunite",
            "a.lit: bad binary format (truncated chunk)",
        ),
    ] {
        assert_eq!(
            run_json(&script(name, source), &[]),
            format!(
                "{{\"type\":\"error\",\"message\":\"{message}\",\"file\":null,\"line\":null,\
                 \"column\":null,\"hint\":null,\"traceback\":[],\"seed\":\"7\"}}\n"
            ),
            "{name}"
        );
    }
}

#[test]
fn a_hostile_message_stays_on_one_line_and_parses() {
    // A forged object after a line feed, a terminal's escape sequence, the characters that end a
    // line for some programs, and bytes that aren't UTF-8.
    let folder = script(
        "hostile",
        "error('\\n{\"type\":\"error\"}\\r\\x1b[2J\\u{85}\\u{2028}\\u{2029}\\x7fcaf\\xe9', 0)\n",
    );
    let written = run_json(&folder, &[]);
    let line = written.strip_suffix('\n').expect("the line ends");
    assert!(line.starts_with(concat!(
        r#"{"type":"error","message":"\n{\"type\":\"error\"}\r\u001b[2J"#,
        r"\u0085\u2028\u2029\u007fcaf",
        "\u{fffd}\",\"file\":null,"
    )));
    assert!(!line.contains(char::is_control));
    let object = read(line);
    assert_eq!(
        object.get("message").and_then(Json::as_str),
        Some("\n{\"type\":\"error\"}\r\u{1b}[2J\u{85}\u{2028}\u{2029}\u{7f}caf\u{fffd}")
    );
}

#[test]
fn an_object_starts_a_line_whatever_the_script_wrote_to_standard_error() {
    for (name, source, before) in [
        ("nothing", "error('x', 0)", ""),
        ("half", "io.stderr:write('half') error('x', 0)", "half\n"),
        (
            "whole",
            "io.stderr:write('whole\\n') error('x', 0)",
            "whole\n",
        ),
        // Writing no bytes changes nothing.
        ("empty", "io.stderr:write('a', '') error('x', 0)", "a\n"),
        ("fed", "io.stderr:write('a\\n', '') error('x', 0)", "a\n"),
        // The state's finalizers run before the object is written.
        (
            "finalizer",
            "t = setmetatable({}, {__gc = function() io.stderr:write('gc') end}) error('x', 0)",
            "gc\n",
        ),
        // A warning ends its line itself.
        (
            "warning",
            "warn('@on') io.stderr:write('half ') warn('w') error('x', 0)",
            "half Lua warning: w\n",
        ),
    ] {
        let written = run_json(&script(name, source), &[]);
        let object = written
            .strip_prefix(before)
            .unwrap_or_else(|| panic!("{name}: {written:?}"));
        assert!(
            object.starts_with(r#"{"type":"error","message":"x","#),
            "{name}: {written:?}"
        );
        assert_eq!(object.matches('\n').count(), 1, "{name}: {written:?}");
        read(object);
    }
}

#[test]
fn a_syntax_error_and_a_limit_start_a_line_too() {
    for (name, code, script_source, kind) in [
        (
            "half-syntax",
            "io.stderr:write('half')",
            "x = = 1",
            "diagnostic",
        ),
        (
            "half-compiler",
            "io.stderr:write('half')",
            "goto x",
            "error",
        ),
        (
            "half-limit",
            "io.stderr:write('half')",
            "while true do end",
            "limit",
        ),
    ] {
        let folder = script(name, script_source);
        let written = run_json(&folder, &["--instructions", "10000", "-e", code]);
        assert!(
            written.starts_with(&format!("half\n{{\"type\":\"{kind}\",")),
            "{written:?}"
        );
    }
}

#[test]
fn the_code_of_e_names_itself_in_a_diagnostic() {
    let folder = folder("command-line");
    let output = lunite(&folder, &["run", "--format", "json", "-e", "x = = 1"]);
    assert_eq!(output.status.code(), Some(1));
    assert_eq!(
        stderr(&output),
        concat!(
            r#"{"type":"diagnostic","message":"unexpected symbol near '='","#,
            r#""file":"(command line)","line":1,"column":5,"code":"P0015","severity":"error","#,
            r#""notes":[],"fixes":[]}"#,
            "\n"
        )
    );
}

#[test]
fn a_file_that_can_not_be_read_keeps_its_text_and_status_2() {
    let folder = folder("missing");
    for command in ["run", "parse"] {
        let text = lunite(&folder, &[command, "missing.lit"]);
        let json = lunite(&folder, &[command, "--format", "json", "missing.lit"]);
        assert_eq!(json.status.code(), Some(2), "{command}");
        assert!(stderr(&json).starts_with("lunite: cannot read 'missing.lit': "));
        assert_eq!(json, text, "{command}");
    }
}
