//! The scripts of `tests/scripts/`, each of which checks its own results. One prints a line for
//! each result that is wrong, and then `done`.

use lunite_dense::Spelling;

use crate::support::{Outcome, read, run};

fn check(name: &str, spelling: Spelling) {
    let source = read(&format!("experiments/dense/tests/scripts/{name}.txt"));
    let wanted = Outcome {
        printed: "done\n".into(),
        error: String::new(),
    };
    assert_eq!(run(&source, spelling), wanted, "{name}.txt");
}

#[test]
fn expressions_run_in_order() {
    check("expressions", Spelling::Braces);
}

#[test]
fn loops_functions_and_types_work() {
    check("control", Spelling::Braces);
}

#[test]
fn the_denser_library_works() {
    check("library", Spelling::Braces);
}

#[test]
fn indented_bodies_work() {
    check("indented", Spelling::Indented);
}

#[test]
fn symbols_work() {
    check("symbols", Spelling::Symbols);
}
