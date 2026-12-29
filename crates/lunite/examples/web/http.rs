//! The part of HTTP that the example needs: it reads a request, and writes an answer.

use std::collections::HashMap;
use std::io::{self, BufRead, BufReader, Read};

/// The most bytes that a request may take.
const MOST: u64 = 64 << 10;

/// The style sheet that every page uses.
const STYLE: &str = include_str!("style.css");

/// What a browser asks for. The app's one page is at `/`.
pub(crate) enum Request {
    /// The page, with the fields after the `?` in its address.
    Get(HashMap<String, String>),
    /// A form that the page sent, with its fields.
    Post(HashMap<String, String>),
    /// The style sheet.
    Style,
    /// Anything else.
    Other,
}

/// Reads a request. One that ends early, or that is longer than [`MOST`], is an error.
pub(crate) fn read(input: impl Read) -> io::Result<Request> {
    let mut input = BufReader::new(input.take(MOST));
    let mut line = String::new();
    input.read_line(&mut line)?;
    let mut words = line.split_whitespace();
    let (method, address) = (words.next(), words.next().unwrap_or_default());
    let (path, query) = address.split_once('?').unwrap_or((address, ""));

    let mut length = 0;
    loop {
        let mut header = String::new();
        input.read_line(&mut header)?;
        match header.trim().split_once(':') {
            Some((name, value)) if name.eq_ignore_ascii_case("content-length") => {
                length = value.trim().parse().unwrap_or(0);
            }
            Some(_) => {}
            None => break,
        }
    }
    let mut body = Vec::new();
    let read = input.take(length).read_to_end(&mut body)?;
    if u64::try_from(read) != Ok(length) {
        return Err(io::ErrorKind::UnexpectedEof.into());
    }

    Ok(match (method, path) {
        (Some("GET"), "/") => Request::Get(fields(query)),
        (Some("POST"), "/") => Request::Post(fields(&String::from_utf8_lossy(&body))),
        (Some("GET"), "/style.css") => Request::Style,
        _ => Request::Other,
    })
}

/// The fields of a form, such as `text=Buy+bread&day=2026-12-24`.
fn fields(form: &str) -> HashMap<String, String> {
    form.split('&')
        .filter_map(|field| field.split_once('='))
        .map(|(name, value)| (decode(name), decode(value)))
        .collect()
}

/// The text that a form's field stands for: a `+` is a space, and `%2B` is the byte 0x2B.
fn decode(field: &str) -> String {
    let field = field.replace('+', " ");
    let mut parts = field.split('%');
    let mut bytes = parts.next().unwrap_or_default().as_bytes().to_vec();
    for part in parts {
        match part.split_at_checked(2) {
            Some((hex, rest)) if let Ok(byte) = u8::from_str_radix(hex, 16) => {
                bytes.push(byte);
                bytes.extend(rest.bytes());
            }
            _ => bytes.extend(format!("%{part}").bytes()),
        }
    }
    String::from_utf8_lossy(&bytes).into_owned()
}

/// An answer that holds the app's page. `html` goes from its title to its end.
pub(crate) fn page(html: &str) -> String {
    answer("200 OK", "text/html", &document(html))
}

/// The answer for an address that the server doesn't know.
pub(crate) fn not_found() -> String {
    let html = document("<title>Not found</title>\n<h1>Not found</h1>\n");
    answer("404 Not Found", "text/html", &html)
}

/// The answer for an app that failed.
pub(crate) fn failure(message: &str) -> String {
    let message = escape(message);
    let html = document(&format!(
        "<title>Error</title>\n<h1>Error</h1>\n<p>{message}</p>\n"
    ));
    answer("500 Internal Server Error", "text/html", &html)
}

/// An answer that sends the browser back to the page, so that reloading it doesn't send the form
/// again.
pub(crate) fn back_to_the_page() -> String {
    answer("303 See Other\r\nLocation: /", "text/plain", "")
}

/// An answer that holds the style sheet.
pub(crate) fn style() -> String {
    answer("200 OK", "text/css", STYLE)
}

/// A whole page: the lines that every page starts with, and its own.
fn document(html: &str) -> String {
    format!(
        "<!DOCTYPE html>\n<html lang=\"en\">\n\
         <meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\n\
         <link rel=\"stylesheet\" href=\"style.css\">\n{html}"
    )
}

fn answer(status: &str, kind: &str, body: &str) -> String {
    let length = body.len();
    format!(
        "HTTP/1.1 {status}\r\nContent-Type: {kind}; charset=utf-8\r\nContent-Length: {length}\r\n\
         Connection: close\r\n\r\n{body}"
    )
}

/// `text` for HTML, so that what a person typed stays text.
pub(crate) fn escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}
