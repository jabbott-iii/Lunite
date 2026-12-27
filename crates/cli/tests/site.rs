//! Checks that the website's examples are true: each `lunite` command on `site/index.html` runs, in
//! a folder that holds the page's scripts, and writes exactly what the page shows under it.
//!
//! A script is a `<pre class="code" data-file="…">`. A run is a `<pre class="run">`, which holds
//! the command in a `<kbd>`, then what it writes in a `<samp>`: standard output, then standard
//! error.

use std::fs;
use std::path::Path;
use std::process::{Command, Stdio};

/// The page, as its file holds it.
const PAGE: &str = include_str!("../../../site/index.html");

/// Each part of the page that starts after `start` and stops before `end`.
fn between(start: &'static str, end: &'static str) -> impl Iterator<Item = &'static str> {
    PAGE.split(start).skip(1).map(move |rest| {
        let (part, _) = rest.split_once(end).expect("the part ends");
        part
    })
}

/// The text that a browser shows for `html`, which holds no tags.
fn text(html: &str) -> String {
    assert!(!html.contains(['<', '>']), "a tag in the text: {html}");
    html.replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&amp;", "&")
}

#[test]
fn each_command_writes_exactly_the_output_under_it() {
    let folder = Path::new(env!("CARGO_TARGET_TMPDIR")).join("site");
    if folder.exists() {
        fs::remove_dir_all(&folder).expect("the folder of an earlier run can be removed");
    }
    fs::create_dir_all(&folder).expect("the test's folder can be made");

    let mut files = Vec::new();
    for script in between("<pre class=\"code\" data-file=\"", "</code>") {
        let (file, code) = script
            .split_once("\"><code>")
            .expect("the code follows the file's name");
        fs::write(folder.join(file), text(code)).expect("the script can be written");
        files.push(file);
    }

    let mut ran = Vec::new();
    for run in between("<kbd>lunite ", "</samp>") {
        let (command, expected) = run
            .split_once("</kbd>\n<samp>")
            .expect("the output follows the command");
        let args: Vec<&str> = command.split(' ').collect();
        let output = Command::new(env!("CARGO_BIN_EXE_lunite"))
            .args(&args)
            .current_dir(&folder)
            .env_remove("LUNITE_INIT")
            .stdin(Stdio::null())
            .output()
            .expect("the program runs");
        let written = [output.stdout, output.stderr].concat();
        let written = String::from_utf8(written).expect("the output is UTF-8");
        assert_eq!(written, text(expected), "lunite {command}");
        ran.extend(args.last().copied());
    }

    // A page read wrongly would hold few scripts, or none.
    assert!(files.len() >= 6, "{files:?}");
    ran.dedup();
    assert_eq!(ran, files, "each script runs, in the page's order");
}
