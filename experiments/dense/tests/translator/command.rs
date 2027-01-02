//! The `lunite-dense` program, run as a person runs it.

use std::path::Path;
use std::process::{Command, Output};
use std::{fs, str};

fn command(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_lunite-dense"))
        .args(args)
        .output()
        .unwrap()
}

/// Writes a script under this name, and gives its path.
fn script(name: &str, source: &str) -> String {
    let path = Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
    fs::write(&path, source).unwrap();
    path.to_str().unwrap().to_owned()
}

#[test]
fn writes_the_translation_to_standard_output() {
    let output = command(&["indented", &script("good.txt", "x = 1\nif x: print(x)\n")]);
    assert!(output.status.success());
    let wanted = "local _ENV = __globals; x = 1; \nif x then do return (print(x)) end; end; \n";
    assert_eq!(str::from_utf8(&output.stdout).unwrap(), wanted);
    assert_eq!(str::from_utf8(&output.stderr).unwrap(), "");
}

#[test]
fn names_the_script_and_the_line_of_an_error() {
    let path = script("bad.txt", "x = 1\ny = f\"{x}\"\n");
    let output = command(&["braces", &path]);
    assert_eq!(output.status.code(), Some(1));
    assert_eq!(str::from_utf8(&output.stdout).unwrap(), "");
    let wanted = format!(
        "{path}:2: a string needs no `f` before it\n  = hint: every string holds fields, so write \
         the string alone\n"
    );
    assert_eq!(str::from_utf8(&output.stderr).unwrap(), wanted);
}

#[test]
fn shows_its_usage_for_wrong_arguments() {
    let usage = "usage: lunite-dense (braces | indented | symbols) <script>\n";
    for args in [
        &[][..],
        &["braces"],
        &["tabs", "a.txt"],
        &["braces", "a.txt", "b.txt"],
    ] {
        let output = command(args);
        assert_eq!(output.status.code(), Some(1), "{args:?}");
        assert_eq!(str::from_utf8(&output.stderr).unwrap(), usage, "{args:?}");
    }
}

#[test]
fn names_a_script_that_it_cannot_read() {
    let output = command(&["braces", "no-such-file.txt"]);
    assert_eq!(output.status.code(), Some(1));
    let error = str::from_utf8(&output.stderr).unwrap();
    assert!(error.starts_with("no-such-file.txt: "), "{error}");
}
