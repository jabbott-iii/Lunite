//! Each example of the grammar and of the reference prints what its comments say.

use lunite_dense::Spelling;

use crate::spaces::without_optional_spaces;
use crate::support::{Outcome, read, run};

/// What stands before the text that a line prints, and before the error that a line raises.
const PRINTS: &str = "-->";
const FAILS: &str = "-- error:";

/// The blocks of a document that say what they print or how they fail.
fn examples(document: &str) -> Vec<&str> {
    let blocks = document.split("```text\n").skip(1);
    let blocks = blocks.map(|rest| rest.split("```").next().unwrap_or(rest));
    blocks
        .filter(|block| block.contains(PRINTS) || block.contains(FAILS))
        .collect()
}

/// Runs an example without the lines that fail, and then each of those lines after the others that
/// stand before it.
fn check_example(example: &str, change: fn(&str) -> String) {
    let lines: Vec<&str> = example.lines().collect();
    let mut works = String::new();
    let mut wanted = String::new();
    for (line, number) in lines.iter().zip(1..) {
        if let Some((_, message)) = line.split_once(FAILS) {
            let error = run(&change(&format!("{works}{line}\n")), Spelling::Braces).error;
            assert_eq!(error, format!("demo.lit:{number}: {}", message.trim()));
            works.push('\n');
        } else {
            works.push_str(line);
            works.push('\n');
        }
        if let Some((_, text)) = line.split_once(PRINTS) {
            wanted.push_str(text.trim());
            wanted.push('\n');
        }
    }
    let outcome = run(&change(&works), Spelling::Braces);
    assert_eq!(outcome.error, "", "{example}");
    // The comments show the tab between two values as two spaces.
    assert_eq!(outcome.printed.replace('\t', "  "), wanted, "{example}");
}

fn check(path: &str, count: usize, change: fn(&str) -> String) {
    let document = read(path);
    let examples = examples(&document);
    assert_eq!(examples.len(), count, "the examples of {path}");
    for example in examples {
        check_example(example, change);
    }
}

#[test]
fn each_example_of_the_grammar_prints_what_it_says() {
    check("docs/specs/dense.md", 23, str::to_owned);
}

#[test]
fn each_example_of_the_reference_prints_what_it_says() {
    check("experiments/reference.md", 5, str::to_owned);
}

#[test]
fn each_example_prints_the_same_without_optional_spaces() {
    check("docs/specs/dense.md", 23, without_optional_spaces);
    check("experiments/reference.md", 5, without_optional_spaces);
}

#[test]
fn the_example_of_indentation_runs() {
    let document = read("docs/specs/dense.md");
    let (_, after) = document
        .split_once("### Indentation in place of braces")
        .unwrap();
    let example = after.split("```").nth(1).unwrap();
    let example = example.strip_prefix("text\n").unwrap();
    let outcome = run(
        &format!("{example}print(count([1, 9, 2], 5))\n"),
        Spelling::Indented,
    );
    let wanted = Outcome {
        printed: "3\n".into(),
        error: String::new(),
    };
    assert_eq!(outcome, wanted);
}
