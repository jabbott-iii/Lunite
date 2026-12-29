//! What a web page and an app say to each other when Lunite runs inside the page.
//!
//! A module for `wasm32-unknown-unknown` exports its memory and `main`, and it can't export another
//! function without `unsafe`. So the page writes its text into memory that this program sets aside
//! for it, and then calls `main` again and again. Each call returns one byte of the answer, and 0
//! after the last one.

use std::cell::Cell;
use std::rc::Rc;
use std::sync::atomic::{AtomicU8, Ordering};
use std::time::Duration;
use std::vec;

use lunite::{Clock, Options};

use crate::app::App;
use crate::http;

/// One app, and the answer that the page is reading.
pub(crate) struct Session {
    /// The memory that the page writes into: its text in UTF-8, and a 0 after it.
    input: &'static [AtomicU8],
    /// The app, once the page has given its script, or why the script failed.
    app: Option<Result<App, String>>,
    /// The time that the page gave last.
    time: Rc<Cell<i64>>,
    /// The bytes that the page has yet to read, or `None` once it has read the 0 after them.
    answer: Option<vec::IntoIter<u8>>,
}

impl Session {
    /// Starts a session. Its first answer tells the page where `input` is: its address, a space,
    /// and its length in bytes.
    pub(crate) fn new(input: &'static [AtomicU8]) -> Self {
        let place = format!("{} {}", input.as_ptr().expose_provenance(), input.len());
        Self {
            input,
            app: None,
            time: Rc::default(),
            answer: Some(place.into_bytes().into_iter()),
        }
    }

    /// Returns the next byte of the answer, or 0 after the last one. The call after that reads what
    /// the page has written since, and starts the answer to it.
    pub(crate) fn next_byte(&mut self) -> u8 {
        let answer = self.answer.take();
        let mut answer = answer.unwrap_or_else(|| self.reply().into_bytes().into_iter());
        // A 0 in a page would end the answer early. Browsers ignore it, so the page goes without.
        let byte = answer.find(|byte| *byte != 0);
        self.answer = byte.map(|_| answer);
        byte.unwrap_or(0)
    }

    /// Answers what the page wrote: the time on a line, in seconds since 1970, and then the app or
    /// a request. The app comes first, as the name of its file on a line and then its script. Each
    /// request after it is the text that a browser would send to the server.
    fn reply(&mut self) -> String {
        let bytes = self.input.iter().map(|byte| byte.load(Ordering::Relaxed));
        let bytes: Vec<u8> = bytes.take_while(|byte| *byte != 0).collect();
        let text = String::from_utf8_lossy(&bytes);
        let (time, text) = text.split_once('\n').unwrap_or_default();
        self.time.set(time.parse().unwrap_or_default());

        match &mut self.app {
            None => {
                let (name, script) = text.split_once('\n').unwrap_or_default();
                let options = Options::default().clock(PageClock(Rc::clone(&self.time)));
                let app = App::new(name, script, options);
                self.app = Some(app.map_err(|error| error.to_string()));
                String::new()
            }
            Some(Ok(app)) => match http::read(text.as_bytes()) {
                Ok(request) => app.answer(request),
                Err(_) => http::failure("the request is too long"),
            },
            Some(Err(error)) => http::failure(error),
        }
    }
}

/// The page's clock. Rust's standard library has none in a browser.
#[derive(Debug)]
struct PageClock(Rc<Cell<i64>>);

impl Clock for PageClock {
    fn time(&self) -> i64 {
        self.0.get()
    }

    fn processor_time(&self) -> Duration {
        Duration::ZERO
    }
}
