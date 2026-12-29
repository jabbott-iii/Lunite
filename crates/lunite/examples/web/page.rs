//! The same apps inside a web page, where Lunite runs as WebAssembly and there is no server. The
//! website runs its examples this way: `site/live.js` calls this program, and does the browser's
//! part. `cargo xtask apps` builds it.

mod app;
mod http;
mod session;

use std::cell::RefCell;
use std::process::ExitCode;
use std::sync::atomic::AtomicU8;

use session::Session;

/// The memory that the page writes into, with room for the longest request that `http.rs` reads.
/// Its bytes are atomic because they change while the program doesn't write to them.
static INPUT: [AtomicU8; 66_000] = [const { AtomicU8::new(0) }; 66_000];

thread_local! {
    /// The session, which lasts from one call of `main` to the next.
    static SESSION: RefCell<Session> = RefCell::new(Session::new(&INPUT));
}

fn main() -> ExitCode {
    ExitCode::from(SESSION.with_borrow_mut(Session::next_byte))
}
