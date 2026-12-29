//! A web server for one app written in Lunite, with nothing but `lunite` and the standard library.
//! From the repository's root:
//!
//! ```text
//! cargo run --release -p lunite --example web -- crates/lunite/examples/web/todo.lit
//! ```
//!
//! It serves only this computer, and takes one request at a time.

#![expect(
    clippy::print_stdout,
    clippy::print_stderr,
    reason = "the program tells its user where the app is, or why it stopped"
)]

mod app;
mod http;

use std::io::Write;
use std::net::TcpListener;
use std::time::Duration;
use std::{env, fs, process};

use app::App;
use lunite::Options;

fn main() {
    if let Err(error) = serve() {
        eprintln!("web: {error}");
        process::exit(1);
    }
}

fn serve() -> Result<(), Box<dyn std::error::Error>> {
    let path = env::args()
        .nth(1)
        .ok_or("give the path of an app, such as todo.lit")?;
    let script = fs::read_to_string(&path)?;
    let mut app = App::new(&path, &script, Options::default())?;
    let listener = TcpListener::bind("127.0.0.1:8080")?;
    println!("{path} is at http://127.0.0.1:8080");
    for stream in listener.incoming() {
        let mut stream = stream?;
        // A browser may open a connection and send nothing, which mustn't hold up the next one.
        stream.set_read_timeout(Some(Duration::from_secs(1)))?;
        let Ok(request) = http::read(&stream) else {
            continue;
        };
        // A browser that left before its answer came changes nothing for the others.
        let _ = stream.write_all(app.answer(request).as_bytes());
    }
    Ok(())
}
