//! Mistakes: scripts that the translator refuses, and scripts that fail as they run. The files
//! `refused*.txt` and `runtime.txt` in `tests/scripts/` hold one script after each line of `---`,
//! with its error after it.

use lunite_dense::{Spelling, translate};

use crate::support::{read, run};

/// Each script of a file, with its error and the hint on the line after it.
fn cases(name: &str) -> Vec<(String, String)> {
    let text = read(&format!("experiments/dense/tests/scripts/{name}.txt"));
    let cases = text.split("\n---\n").skip(1);
    let cases: Vec<_> = cases
        .map(|case| {
            let (script, error) = case
                .split_once("\nerror: ")
                .expect("an error after each script");
            let error = error.trim_end().replace("\nhint: ", "\n  = hint: ");
            (format!("{script}\n"), error)
        })
        .collect();
    assert!(!cases.is_empty(), "{name}.txt holds no script");
    cases
}

fn check_refused(name: &str, spelling: Spelling) {
    for (script, wanted) in cases(name) {
        let error = translate(&script, spelling).map_err(|error| error.to_string());
        assert_eq!(error, Err(wanted), "{script}");
    }
}

#[test]
fn refuses_mistakes_with_their_line() {
    check_refused("refused", Spelling::Braces);
}

#[test]
fn refuses_mistakes_of_indentation() {
    check_refused("refused_indented", Spelling::Indented);
}

#[test]
fn refuses_the_words_that_symbols_replace() {
    check_refused("refused_symbols", Spelling::Symbols);
}

#[test]
fn errors_of_a_running_script_name_its_line() {
    for (script, wanted) in cases("runtime") {
        let error = run(&script, Spelling::Braces).error;
        assert_eq!(error, format!("demo.lit:{wanted}"), "{script}");
    }
}

/// A script of `count` levels: `open` and `close` as often, around `middle`.
fn nested(count: usize, open: &str, middle: &str, close: &str) -> String {
    format!(
        "x = 1\n{}{middle}{}\n",
        open.repeat(count),
        close.repeat(count)
    )
}

#[test]
fn refuses_deep_nesting_without_overflowing_the_stack() {
    let levels = [
        ("print(", "1", ")"),
        ("x = [", "1", " for i in [1]]"),
        ("x = {a: ", "1", "}"),
        ("if x { ", "x = 1", " }"),
        ("match x { _ => ", "x = 1", " }"),
        ("try { ", "x = 1", " } catch { x = 2 }"),
        ("(", "x, x", ", x) = x"),
        ("for (", "a, b", ", c) in x { }"),
        ("x = - ", "1", ""),
        ("x = \"{", "x", "}\""),
        ("x = fn() ", "1", ""),
    ];
    for (open, middle, close) in levels {
        // Only the first level is a statement, so the ones inside it leave out what starts one.
        let inside = open.trim_start_matches("x = ").trim_start_matches("for ");
        let deep = nested(10_000, inside, middle, close.trim_end_matches(" = x"));
        let script = deep.replacen(inside, open, 1);
        let error = translate(&script, Spelling::Braces).expect_err(open);
        assert_eq!(
            error.to_string(),
            "2: the script nests too deeply",
            "{open}"
        );
    }
}

#[test]
fn refuses_a_long_chain_of_operators() {
    for operator in ["+", "and", "or"] {
        let chain = |count| format!("x = 1{}\n", format!(" {operator} 1").repeat(count));
        assert!(
            translate(&chain(200), Spelling::Braces).is_ok(),
            "{operator}"
        );
        let error = translate(&chain(201), Spelling::Braces).expect_err(operator);
        let wanted =
            "1: the expression has too many operators\n  = hint: give a part of it a name first";
        assert_eq!(error.to_string(), wanted, "{operator}");
    }
}
