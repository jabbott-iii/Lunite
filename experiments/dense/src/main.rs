//! Translates a script in the dense syntax to today's Lunite, on standard output.
//!
//! `lunite-dense braces script.txt` reads the syntax of `docs/specs/dense.md`, with or without its
//! optional spaces. `indented` and `symbols` in place of `braces` read its two other variants. An
//! error goes to standard error as the script's name and line, then what is wrong.

use std::env;
use std::ffi::OsString;
use std::fs;
use std::io::{self, Write};
use std::path::PathBuf;
use std::process::ExitCode;

use lunite_dense::{Spelling, translate};

const USAGE: &str = "usage: lunite-dense (braces | indented | symbols) <script>";

fn main() -> ExitCode {
    match run(env::args_os().skip(1)) {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("{message}");
            ExitCode::FAILURE
        }
    }
}

fn run(args: impl Iterator<Item = OsString>) -> Result<(), String> {
    let (spelling, path) = arguments(args).ok_or(USAGE)?;
    let name = path.display();
    let source = fs::read_to_string(&path).map_err(|error| format!("{name}: {error}"))?;
    let translated = translate(&source, spelling).map_err(|error| format!("{name}:{error}"))?;
    let written = io::stdout().write_all(translated.as_bytes());
    written.map_err(|error| format!("failed to write the translation: {error}"))
}

/// The variant and the script's path, when there are exactly these two arguments.
fn arguments(mut args: impl Iterator<Item = OsString>) -> Option<(Spelling, PathBuf)> {
    let spelling = match args.next()?.to_str()? {
        "braces" => Spelling::Braces,
        "indented" => Spelling::Indented,
        "symbols" => Spelling::Symbols,
        _ => return None,
    };
    let path = args.next()?;
    args.next().is_none().then(|| (spelling, path.into()))
}
