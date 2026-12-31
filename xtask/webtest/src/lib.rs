//! `lunite-webtest` is the WebAssembly module that the browser test harness runs. In a browser, and
//! through the API of the `lunite` crate, it checks the conformance and extension scripts, their
//! stored collection logs, the saved fuzz inputs, the test kit's scripts whose work is counted and
//! those that nest calls, a script crate compiled into it, and what a script gets that asks for
//! files where there are none. It hands its report to the page that loaded it, as the [quality
//! document] describes.
//!
//! `cargo xtask test --target wasm32-unknown-unknown` builds the crate's binary for
//! `wasm32-unknown-unknown`, serves it with the page `xtask/webtest/page.html` from a local HTTP
//! server, and opens the page in a headless browser. Rust's test harness can't run in a browser,
//! so the crate's own tests run natively.
//!
//! # How the module talks to the page
//!
//! A module built for `wasm32-unknown-unknown` reaches the page only through the functions it
//! exports, and exporting one by name takes `#[unsafe(no_mangle)]`, which the workspace forbids.
//! The binary's `main` is exported without it, so the page calls `main` again and again, and
//! each call returns one byte of the report as its exit status, through [`next_byte`]. The state
//! of the run lives in a thread local between calls (ADR-0076: the module reports through repeated
//! calls of `main`, with no `unsafe`). The report is lines of text:
//!
//! - `run <path>` before the module checks a case, so that the page can name the case if the
//!   module traps while checking it;
//! - then `pass <path>`, `fail <path>: <why>`, or `skip <path>: <why>`, where `<why>` holds no
//!   control character: a line feed is written `\n`, a backslash `\\`, and any other control
//!   character `\u{...}`.
//!
//! After the last line, every call returns 0, a byte the report never holds.
//!
//! # The cases
//!
//! The build script embeds the files in the module, because a browser gives it no file system.
//!
//! - Each conformance script in `tests/conformance/` runs twice, as the conformance runner runs it,
//!   and must print its twin's recorded output both times, hold no memory address, and give the
//!   collection log stored for it in `tests/conformance/logs/` both times.
//! - Each extension script in `tests/extensions/` and the folders inside it runs twice, and must
//!   print its written output both times, hold no memory address, and give the same collection log
//!   both times.
//! - Each saved fuzz input in `fuzz/regressions/` runs once under the limits of the fuzzer's
//!   `interpreter` target, as a precompiled chunk for the `chunk` target and as source text for
//!   the others, and must run without a crash. The inputs of the fuzzer's fixtures, which fail on
//!   purpose, are left out.
//! - `tests/conformance/io.lit`, `tests/conformance/os.lit`, and `tests/extensions/files.lit` are
//!   left out, because they open files (ADR-0076).
//!
//! The case after those is `crates/testkit/src/units.rs`, the file of the test kit's counted
//! scripts, which Cargo compiles into this module. Each must take the instructions and work units
//! recorded for it, so that a script stops at the same point in a browser as anywhere else
//! (ADR-0107: one work unit for each 64 bytes in the VM). The search for what a script takes runs it
//! again and again under other instruction limits, each time in a fresh state with hash seed 0,
//! every library, a clock at the Unix epoch, and no other limit but the memory limit of the scripts
//! that need one.
//!
//! The next is `crates/testkit/src/nesting.rs`, the file of the test kit's scripts that nest calls
//! through Rust, which Cargo compiles into this module too. Each nests 200 calls through another
//! function that calls a script back, and gets `C stack overflow` from one more, on the stack that
//! the module and the browser give it (ADR-0110: 200 nested calls in 1 MB of stack). A stack that
//! overflows instead ends the module. Each runs in a fresh state with hash seed 0, every library,
//! no limits, a clock at the Unix epoch, and the modules and functions that the scripts ask for.
//!
//! The next case is `xtask/webtest/fixture`, the folder of `lunite-fixture`, a script crate: a Rust
//! crate that also holds Lunite modules, which Cargo compiles into this module as it does into any
//! host (ADR-0081). A script requires its modules, twice, each time in a fresh state with hash seed
//! 0 and otherwise the default options, which grant no file access and no loader. It must get the
//! modules that the crate exports, and be refused its private one.
//!
//! The last case is `xtask/webtest/unrestricted.lit`, which calls the functions that reach files,
//! once, in a fresh state with hash seed 0 whose host allows every file. A browser has none, and
//! some of Rust's functions panic there, such as `env::temp_dir`, which would end the module. The
//! script must get the error of each function instead.
//!
//! Each script of the other cases runs in a fresh state with hash seed 0, every library, and no
//! limits, as the conformance runner's states have them, under the chunk name `@` and its file name
//! alone. Its clock stays at the Unix epoch: a state in a browser has no clock of its own, and
//! without one its `os` library would lack the time functions, so it would count fewer bytes than
//! the runner's. Its `package` loader gives the embedded files of its own folder and the folders
//! inside it, as the runner's read-only file access policy on the script's folder gives them, and
//! it has no other file access. Warnings go into the output as `lua -W` writes them.
//!
//! [quality document]: https://github.com/jabbott-iii/Lunite/blob/main/docs/04-quality.md#lunite-webtest

mod cases;
mod check;
mod files;
mod session;

use std::cell::RefCell;

use crate::cases::every_case;
use crate::files::FILES;
use crate::session::Session;

thread_local! {
    /// The run through every case, kept from one call of `main` to the next.
    static SESSION: RefCell<Session> = RefCell::new(Session::new(FILES, every_case()));
}

/// Returns the next byte of the report of the run through every case, or 0 after its end, checking
/// the next case when the bytes so far run out.
///
/// The first call starts the run, and the run lives as long as the thread, so a module calls this
/// once from each call of its `main`.
///
/// # Example
///
/// ```
/// let mut line = Vec::new();
/// loop {
///     let byte = lunite_webtest::next_byte();
///     if byte == b'\n' {
///         break;
///     }
///     line.push(byte);
/// }
/// assert_eq!(line, b"run fuzz/regressions/chunk/a8802945eb24aa14.bin");
/// ```
pub fn next_byte() -> u8 {
    SESSION.with_borrow_mut(Session::next_byte)
}
