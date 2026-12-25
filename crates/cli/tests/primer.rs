//! Runs `lunite primer` the way a user would, and checks that its page is true: each example runs
//! as a script and gives exactly the text after it (invariant 10 of `docs/specs/cli.md`), and the
//! page names each habit from Lua that the linter will find in library positions, and each one from
//! Python that an error has a hint for.
//!
//! An example is a `lua` block, a whole script, and the `text` block right after it, what
//! `lunite run main.lit` writes: standard output, then standard error.

mod markdown;

use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

use markdown::{assert_fits_a_terminal, blocks};

/// The page, as its file holds it.
const PAGE: &str = include_str!("../pages/primer.md");

/// Runs `lunite` with `args` in `folder`, with no input, and without the `LUNITE_INIT` of the
/// environment the tests run in. Returns what it wrote to standard output and to standard error,
/// and the status it exited with.
fn lunite(folder: &Path, args: &[&str]) -> (String, String, Option<i32>) {
    let Output {
        status,
        stdout,
        stderr,
    } = Command::new(env!("CARGO_BIN_EXE_lunite"))
        .args(args)
        .current_dir(folder)
        .env_remove("LUNITE_INIT")
        .stdin(Stdio::null())
        .output()
        .expect("the program runs");
    let text = |bytes| String::from_utf8(bytes).expect("the output is UTF-8");
    (text(stdout), text(stderr), status.code())
}

/// An empty folder for the scripts.
fn folder() -> PathBuf {
    let folder = Path::new(env!("CARGO_TARGET_TMPDIR")).join("primer");
    if folder.exists() {
        fs::remove_dir_all(&folder).expect("the folder of an earlier run can be removed");
    }
    fs::create_dir_all(&folder).expect("the test's folder can be made");
    folder
}

/// The part of the page for a reader who knows Lua, and the one for a reader who knows Python.
fn parts() -> (&'static str, &'static str) {
    let (_, rest) = PAGE
        .split_once("\n## If you know Lua\n")
        .expect("the page has a part on Lua");
    let (lua, python) = rest
        .split_once("\n## If you know Python\n")
        .expect("the part on Python comes after the one on Lua");
    (lua, python)
}

/// The code in column `column` of each table in `text`, such as `x` and `y` for a cell that holds
/// "`x`, `y`".
fn code_in_column(text: &str, column: usize) -> Vec<&str> {
    text.lines()
        .filter_map(|line| line.strip_prefix("| ")?.strip_suffix(" |"))
        .filter_map(|row| row.split(" | ").nth(column))
        .flat_map(|cell| cell.split('`').skip(1).step_by(2))
        .collect()
}

/// The part of `document` from the line `start` to the next empty line after a table.
fn table_after<'d>(document: &'d str, start: &str) -> &'d str {
    let (_, rest) = document
        .split_once(start)
        .expect("the document has the table");
    let table = rest.find("\n| ").expect("the table has rows");
    let end = rest[table..]
        .find("\n\n")
        .expect("something follows the table");
    &rest[table..table + end]
}

#[test]
fn prints_the_page_outside_the_repository() {
    assert_eq!(
        lunite(&env::temp_dir(), &["primer"]),
        (PAGE.to_owned(), String::new(), Some(0))
    );
}

#[test]
fn each_example_gives_exactly_the_text_after_it() {
    let folder = folder();
    let blocks = blocks(PAGE);
    let (examples, rest) = blocks.as_chunks::<2>();
    assert!(rest.is_empty(), "{rest:?}");
    for [script, expected] in examples {
        assert_eq!([&script.tag, &expected.tag], ["lua", "text"], "{script:?}");
        let example = format!(
            "\n```lua\n{}```\n\n```text\n{}```\n",
            script.text, expected.text
        );
        assert!(PAGE.contains(&example), "text parts the blocks: {example}");

        fs::write(folder.join("main.lit"), &script.text).expect("the script can be written");
        let (stdout, stderr, status) = lunite(&folder, &["run", "main.lit"]);
        assert_eq!(stdout + &stderr, expected.text, "{}", script.text);
        let failed = !stderr.is_empty();
        assert_eq!(status, Some(i32::from(failed)), "{}", script.text);
    }
    // A page read wrongly would hold few examples, or none.
    assert!(examples.len() >= 10, "{} examples", examples.len());
}

#[test]
fn names_each_lua_habit_that_the_linter_will_find_in_library_positions() {
    let spec = include_str!("../../../docs/specs/lint.md");
    let habits = code_in_column(table_after(spec, "\n### Library positions\n"), 1);
    assert!(habits.contains(&"s:sub(1, j)"), "{habits:?}");
    assert!(habits.contains(&"if s:find(p) then"), "{habits:?}");
    let named = code_in_column(parts().0, 0);
    for habit in habits {
        assert!(named.contains(&habit), "the page doesn't name {habit}");
    }
}

#[test]
fn names_each_python_habit_that_an_error_has_a_hint_for() {
    let spec = include_str!("../../../docs/specs/vm.md");
    let names = code_in_column(table_after(spec, "\nBuilt in M15.2,"), 0);
    assert_eq!(names, ["True", "False", "None", "len", "str", "range"]);
    let named = code_in_column(parts().1, 0);
    for name in names {
        let called = format!("{name}(");
        assert!(
            named
                .iter()
                .any(|code| *code == name || code.starts_with(&called)),
            "the page doesn't name {name}"
        );
    }
    // The habits of `docs/specs/syntax.md`: `elif`, `def`, and each header that a `:` can end.
    for habit in [
        "if a:",
        "elif b:",
        "else:",
        "while a:",
        "for v in xs:",
        "def f(x):",
    ] {
        assert!(named.contains(&habit), "the page doesn't name {habit}");
    }
}

#[test]
fn is_one_page_of_at_most_12_kb_that_fits_a_terminal() {
    assert!(PAGE.len() <= 12_000, "{} bytes", PAGE.len());
    assert_fits_a_terminal(PAGE);
}
