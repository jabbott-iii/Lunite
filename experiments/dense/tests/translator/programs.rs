//! The six programs of `experiments/programs/` print what their versions in today's syntax print.

use lunite_dense::Spelling;

use crate::spaces::without_optional_spaces;
use crate::support::{Outcome, read, run, run_today};

const PROGRAMS: [&str; 6] = [
    "cache",
    "game_loop",
    "json_encoder",
    "order_summary",
    "path_search",
    "word_count",
];

/// Reads each program of a folder, and compares what it prints with today's version.
fn check(folder: &str, spelling: Spelling, change: fn(&str) -> String) {
    for name in PROGRAMS {
        let today = run_today(&read(&format!("experiments/programs/today/{name}.lit")));
        let source = change(&read(&format!("{folder}/{name}.txt")));
        assert!(!today.printed.is_empty(), "{name} prints nothing");
        let printed = run(&source, spelling);
        assert_eq!(
            without_position(printed),
            without_position(today),
            "{folder}/{name}.txt"
        );
    }
}

/// `order_summary` prints an error, whose line differs from one version to another.
fn without_position(outcome: Outcome) -> Outcome {
    let words = outcome.printed.split_inclusive(['\t', '\n', ' ']);
    let printed = words
        .filter(|word| !word.starts_with("demo.lit:"))
        .collect();
    Outcome { printed, ..outcome }
}

#[test]
fn dense_programs_print_what_todays_print() {
    check(
        "experiments/programs/dense",
        Spelling::Braces,
        str::to_owned,
    );
}

#[test]
fn programs_with_the_denser_library_print_what_todays_print() {
    check(
        "experiments/programs/dense-library",
        Spelling::Braces,
        str::to_owned,
    );
}

#[test]
fn programs_without_optional_spaces_print_what_todays_print() {
    check(
        "experiments/programs/dense",
        Spelling::Braces,
        without_optional_spaces,
    );
    check(
        "experiments/programs/dense-library",
        Spelling::Braces,
        without_optional_spaces,
    );
}

#[test]
fn indented_programs_print_what_todays_print() {
    check(
        "experiments/dense/tests/programs/indented",
        Spelling::Indented,
        str::to_owned,
    );
}

#[test]
fn programs_of_symbols_print_what_todays_print() {
    check(
        "experiments/dense/tests/programs/symbols",
        Spelling::Symbols,
        str::to_owned,
    );
}
