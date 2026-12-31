//! The cases the module checks: those found among the embedded files, as the conformance runner
//! finds them in the repository's folders, the test kit's scripts whose work is counted and those
//! that nest calls, the script crate compiled into the module, and the script of the functions that
//! reach files.

use lunite_testkit::expected_from_twin;

use crate::files::{Embedded, FILES, find};

/// The folder of the conformance scripts.
const CONFORMANCE: &str = "tests/conformance/";

/// The folder of the extension scripts.
const EXTENSIONS: &str = "tests/extensions/";

/// The folder of the saved fuzz inputs, one folder inside it for each target.
const REGRESSIONS: &str = "fuzz/regressions/";

/// The scripts that open files, which a browser has none of, so the module leaves them out
/// (ADR-0076).
const NEEDS_FILES: [&str; 3] = [
    "tests/conformance/io.lit",
    "tests/conformance/os.lit",
    "tests/extensions/files.lit",
];

/// The file of the test kit's scripts whose work is counted, which are compiled into the module.
const COUNTED_SCRIPTS: &str = "crates/testkit/src/units.rs";

/// The file of the test kit's scripts that nest calls, which are compiled into the module.
const NESTED_CALLS: &str = "crates/testkit/src/nesting.rs";

/// The folder of `lunite-fixture`, the script crate compiled into the module.
const SCRIPT_CRATE: &str = "xtask/webtest/fixture";

/// The script of the functions that reach files, which is compiled into the module.
const REACHES_FILES: &str = "xtask/webtest/unrestricted.lit";

/// Why the module leaves out a script of [`NEEDS_FILES`].
pub(crate) const NO_FILE_SYSTEM: &str = "it opens files, and a browser has no file system";

/// Why the module leaves out the saved inputs of the fuzzer's fixtures.
pub(crate) const FIXTURE: &str = "a fixture of the fuzzer fails on purpose";

/// One thing the module checks, by the path of its file or folder.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Case {
    /// The path from the repository's root, which names the case in the report.
    pub(crate) path: &'static str,
    /// What the module does with it.
    pub(crate) check: Check,
}

/// What the module does with a case.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Check {
    /// Runs a script twice and compares what it prints with `expected`, and its collection log
    /// with `log`, the stored one, which only a conformance script has.
    Script {
        source: &'static [u8],
        expected: Vec<u8>,
        log: Option<&'static [u8]>,
    },
    /// Runs a saved fuzz input, which must run without a crash, as a precompiled chunk when
    /// `binary` is set and as source text otherwise.
    Input { bytes: &'static [u8], binary: bool },
    /// Runs the test kit's scripts whose work is counted, each of which must take the instructions
    /// and work units recorded for it.
    WorkUnits,
    /// Runs the test kit's scripts that nest calls through Rust, each of which must nest them as
    /// deep as the VM's limit allows on the stack that the module has, and no deeper.
    NestedCalls,
    /// Uses the script crate compiled into the module, as a host does.
    ScriptCrate,
    /// Runs the script of the functions that reach files, in a state that may reach every file.
    ReachesFiles,
    /// Leaves the case out, for the reason given.
    Skip(&'static str),
    /// Fails the case at once, for the problem given, such as a script without its output.
    Missing(&'static str),
}

/// Returns every case of the module: those among the embedded files, then the test kit's scripts
/// whose work is counted, then those that nest calls, then the script crate, then the script of the
/// functions that reach files. Cargo compiles the last four into the module, so none of them is an
/// embedded file.
pub(crate) fn every_case() -> Vec<Case> {
    let mut every = cases(FILES);
    every.push(Case {
        path: COUNTED_SCRIPTS,
        check: Check::WorkUnits,
    });
    every.push(Case {
        path: NESTED_CALLS,
        check: Check::NestedCalls,
    });
    every.push(Case {
        path: SCRIPT_CRATE,
        check: Check::ScriptCrate,
    });
    every.push(Case {
        path: REACHES_FILES,
        check: Check::ReachesFiles,
    });
    every
}

/// Returns the cases among `files`, which are in the order of their paths, in that order: each
/// conformance script directly in `tests/conformance/`, each extension script in
/// `tests/extensions/` and the folders inside it, and each saved fuzz input.
pub(crate) fn cases(files: &'static [Embedded]) -> Vec<Case> {
    files
        .iter()
        .filter_map(|file| {
            let check = if NEEDS_FILES.contains(&file.path) {
                Check::Skip(NO_FILE_SYSTEM)
            } else if let Some(name) = conformance_script(file.path) {
                conformance(files, file, name)
            } else if let Some(stem) = extension_script(file.path) {
                find(files, &format!("{stem}.out")).map_or(
                    Check::Missing("has no written output beside it"),
                    |expected| Check::Script {
                        source: file.bytes,
                        expected: expected.to_vec(),
                        log: None,
                    },
                )
            } else {
                input(file)?
            };
            Some(Case {
                path: file.path,
                check,
            })
        })
        .collect()
}

/// Returns the name of the conformance script at `path`, such as `base` for
/// `tests/conformance/base.lit`, or `None` for any other file.
fn conformance_script(path: &str) -> Option<&str> {
    path.strip_prefix(CONFORMANCE)?
        .strip_suffix(".lit")
        .filter(|name| !name.contains('/'))
}

/// Returns the path without `.lit` of the extension script at `path`, or `None` for any other
/// file.
fn extension_script(path: &str) -> Option<&str> {
    path.strip_prefix(EXTENSIONS).and(path.strip_suffix(".lit"))
}

/// The check of the conformance script `file`, named `name`, with what its twin's recorded output
/// makes it print and its stored log.
fn conformance(files: &[Embedded], file: &Embedded, name: &str) -> Check {
    let expected = find(files, &format!("{CONFORMANCE}reference/{name}.out"));
    let log = find(files, &format!("{CONFORMANCE}logs/{name}.log"));
    match (expected, log) {
        (Some(expected), Some(log)) => Check::Script {
            source: file.bytes,
            expected: expected_from_twin(expected),
            log: Some(log),
        },
        (None, _) => Check::Missing("has no recorded output in reference/"),
        (Some(_), None) => Check::Missing("has no stored collection log in logs/"),
    }
}

/// The check of `file` when it is a saved fuzz input, or `None` for any other file. The `chunk`
/// target's inputs are precompiled chunks, and every other target's are source text.
fn input(file: &Embedded) -> Option<Check> {
    let (target, _) = file.path.strip_prefix(REGRESSIONS)?.split_once('/')?;
    Some(if target.starts_with("fixture-") {
        Check::Skip(FIXTURE)
    } else {
        Check::Input {
            bytes: file.bytes,
            binary: target == "chunk",
        }
    })
}

#[cfg(test)]
mod tests {
    use super::{Case, Check, FIXTURE, NO_FILE_SYSTEM, cases, every_case};
    use crate::files::{Embedded, FILES};

    #[test]
    fn pairs_each_script_with_its_output_and_a_conformance_script_with_its_log() {
        static FILES: &[Embedded] = &[
            Embedded {
                path: "fuzz/regressions/README.md",
                bytes: b"not an input",
            },
            Embedded {
                path: "fuzz/regressions/chunk/1.bin",
                bytes: b"chunk",
            },
            Embedded {
                path: "fuzz/regressions/fixture-panic/2.bin",
                bytes: b"fixture",
            },
            Embedded {
                path: "fuzz/regressions/lexer/3.bin",
                bytes: b"text",
            },
            Embedded {
                path: "tests/conformance/a.lit",
                bytes: b"a",
            },
            Embedded {
                path: "tests/conformance/logs/a.log",
                bytes: b"log",
            },
            Embedded {
                path: "tests/conformance/reference/a.out",
                bytes: b"a.lua:1: out",
            },
            Embedded {
                path: "tests/conformance/require/m.lit",
                bytes: b"module",
            },
            Embedded {
                path: "tests/extensions/g/b.lit",
                bytes: b"b",
            },
            Embedded {
                path: "tests/extensions/g/b.out",
                bytes: b"b.lua:1: out",
            },
        ];
        assert_eq!(
            cases(FILES),
            [
                Case {
                    path: "fuzz/regressions/chunk/1.bin",
                    check: Check::Input {
                        bytes: b"chunk",
                        binary: true,
                    },
                },
                Case {
                    path: "fuzz/regressions/fixture-panic/2.bin",
                    check: Check::Skip(FIXTURE),
                },
                Case {
                    path: "fuzz/regressions/lexer/3.bin",
                    check: Check::Input {
                        bytes: b"text",
                        binary: false,
                    },
                },
                Case {
                    path: "tests/conformance/a.lit",
                    check: Check::Script {
                        source: b"a",
                        expected: b"a.lit:1: out".to_vec(),
                        log: Some(b"log"),
                    },
                },
                Case {
                    path: "tests/extensions/g/b.lit",
                    check: Check::Script {
                        source: b"b",
                        expected: b"b.lua:1: out".to_vec(),
                        log: None,
                    },
                },
            ]
        );
    }

    #[test]
    fn fails_a_script_without_its_output_or_log() {
        static FILES: &[Embedded] = &[
            Embedded {
                path: "tests/conformance/a.lit",
                bytes: b"a",
            },
            Embedded {
                path: "tests/conformance/b.lit",
                bytes: b"b",
            },
            Embedded {
                path: "tests/conformance/reference/b.out",
                bytes: b"out",
            },
            Embedded {
                path: "tests/extensions/c.lit",
                bytes: b"c",
            },
        ];
        assert_eq!(
            cases(FILES),
            [
                Case {
                    path: "tests/conformance/a.lit",
                    check: Check::Missing("has no recorded output in reference/"),
                },
                Case {
                    path: "tests/conformance/b.lit",
                    check: Check::Missing("has no stored collection log in logs/"),
                },
                Case {
                    path: "tests/extensions/c.lit",
                    check: Check::Missing("has no written output beside it"),
                },
            ]
        );
    }

    #[test]
    fn leaves_out_the_scripts_that_open_files() {
        static FILES: &[Embedded] = &[
            Embedded {
                path: "tests/conformance/io.lit",
                bytes: b"io",
            },
            Embedded {
                path: "tests/conformance/os.lit",
                bytes: b"os",
            },
            Embedded {
                path: "tests/extensions/files.lit",
                bytes: b"files",
            },
        ];
        assert_eq!(
            cases(FILES),
            FILES
                .iter()
                .map(|file| Case {
                    path: file.path,
                    check: Check::Skip(NO_FILE_SYSTEM),
                })
                .collect::<Vec<_>>()
        );
    }

    #[test]
    fn finds_every_conformance_and_extension_script_and_saved_input() {
        let found = cases(FILES);
        let count = |prefix: &str| {
            found
                .iter()
                .filter(|case| case.path.starts_with(prefix))
                .count()
        };
        assert_eq!(count("tests/conformance/"), 22);
        assert_eq!(count("tests/extensions/"), 15);
        assert_eq!(count("fuzz/regressions/"), 2);
    }

    #[test]
    fn checks_the_scripts_and_the_crate_compiled_into_it_after_every_embedded_file() {
        let mut every = every_case();
        assert_eq!(
            every.pop(),
            Some(Case {
                path: "xtask/webtest/unrestricted.lit",
                check: Check::ReachesFiles,
            })
        );
        assert_eq!(
            every.pop(),
            Some(Case {
                path: "xtask/webtest/fixture",
                check: Check::ScriptCrate,
            })
        );
        assert_eq!(
            every.pop(),
            Some(Case {
                path: "crates/testkit/src/nesting.rs",
                check: Check::NestedCalls,
            })
        );
        assert_eq!(
            every.pop(),
            Some(Case {
                path: "crates/testkit/src/units.rs",
                check: Check::WorkUnits,
            })
        );
        assert_eq!(every, cases(FILES));
    }
}
