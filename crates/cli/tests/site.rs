//! Checks that the website's examples are true.
//!
//! - Each `lunite` command on `site/index.html` runs, in a folder that holds the page's scripts, and
//!   writes exactly what the page shows under it. A run is a `<pre class="run">`, which holds the
//!   command in a `<kbd>`, then what it writes in a `<samp>`: standard output, then standard error.
//! - Each web app on the page is the script of that name in `crates/lunite/examples/web/`, and the
//!   page beside it, a file in `site/apps/`, is exactly what the app answers after the forms that
//!   the page names. The tests give the requests to the example's own code, without a network, both
//!   as its server reads them and as the website's page writes them. The web harness of
//!   `cargo xtask test --target wasm32-unknown-unknown` uses the apps in a browser.
//!
//! Code on the page is a `<pre class="code" data-file="…">`, which names its file. The window beside
//! an app's code is a `<div class="window" data-address="…" data-forms="…">`, which holds the
//! address in its picture, and the forms that a reader would have sent to get there.

use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU8, Ordering};
use std::{fs, iter};

use app::App;
use lunite::Options;
use session::Session;

#[path = "../../lunite/examples/web/app.rs"]
mod app;
#[path = "../../lunite/examples/web/http.rs"]
mod http;
#[path = "../../lunite/examples/web/session.rs"]
mod session;

/// The page, as its file holds it.
const PAGE: &str = include_str!("../../../site/index.html");

/// The style sheet of the web apps.
const STYLE: &str = include_str!("../../lunite/examples/web/style.css");

/// The three web apps on the page.
const TODO: &str = include_str!("../../lunite/examples/web/todo.lit");
const POLL: &str = include_str!("../../lunite/examples/web/poll.lit");
const MOON: &str = include_str!("../../lunite/examples/web/moon.lit");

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

/// The code on the page: the name of each file, and its text.
fn code() -> impl Iterator<Item = (&'static str, String)> {
    between("<pre class=\"code\" data-file=\"", "</code>").map(|code| {
        let (tag, code) = code
            .split_once("><code>")
            .expect("the code follows its tag");
        let (file, _) = tag.split_once('"').expect("the file's name ends");
        (file, text(code))
    })
}

#[test]
fn each_command_writes_exactly_the_output_under_it() {
    let folder = Path::new(env!("CARGO_TARGET_TMPDIR")).join("site");
    if folder.exists() {
        fs::remove_dir_all(&folder).expect("the folder of an earlier run can be removed");
    }
    fs::create_dir_all(&folder).expect("the test's folder can be made");
    for (file, code) in code() {
        fs::write(folder.join(file), code).expect("the script can be written");
    }

    let mut ran = Vec::new();
    for run in between("<kbd>lunite ", "</samp>") {
        let (command, expected) = run
            .split_once("</kbd>\n<samp>")
            .expect("the output follows the command");
        let output = Command::new(env!("CARGO_BIN_EXE_lunite"))
            .args(command.split(' '))
            .current_dir(&folder)
            .env_remove("LUNITE_INIT")
            .stdin(Stdio::null())
            .output()
            .expect("the program runs");
        let written = [output.stdout, output.stderr].concat();
        let written = String::from_utf8(written).expect("the output is UTF-8");
        assert_eq!(written, text(expected), "lunite {command}");
        ran.push(command);
    }
    assert_eq!(ran, ["run hello.lit"]);
}

#[test]
fn the_code_on_the_page_is_the_code_that_runs() {
    let app = include_str!("../../lunite/examples/web/app.rs");
    let files = [
        ("todo.lit", TODO),
        ("poll.lit", POLL),
        ("moon.lit", MOON),
        ("app.rs", app),
    ];
    // The page also holds the script that `each_command_writes_exactly_the_output_under_it` runs.
    let shown: Vec<_> = code().filter(|(file, _)| *file != "hello.lit").collect();
    let shown: Vec<_> = shown.iter().map(|(file, code)| (*file, &**code)).collect();
    assert_eq!(shown, files);
}

/// An app in one of the page's windows.
struct Example {
    /// The name of its script, without `.lit`.
    name: &'static str,
    script: &'static str,
    /// The forms that lead to the page in the window.
    forms: Vec<&'static str>,
    /// The address of that page.
    address: &'static str,
}

/// The apps in the page's windows.
fn examples() -> Vec<Example> {
    between(
        "<div class=\"window\" data-address=\"127.0.0.1:8080",
        ".html\"",
    )
    .map(|window| {
        let (attributes, name) = window
            .split_once("\"><iframe src=\"apps/")
            .expect("the window shows a page");
        let (address, forms) = attributes
            .split_once("\" data-forms=\"")
            .unwrap_or((attributes, ""));
        Example {
            name,
            script: match name {
                "todo" => TODO,
                "poll" => POLL,
                "moon" => MOON,
                _ => panic!("the page shows an app that this test doesn't know: {name}"),
            },
            forms: forms.split_whitespace().collect(),
            address: if address.is_empty() { "/" } else { address },
        }
    })
    .collect()
}

/// The app of a script that runs.
fn app(name: &str, script: &str) -> App {
    App::new(name, script, Options::default()).expect("the script runs")
}

/// The request with which a browser asks for `address`.
fn get(address: &str) -> String {
    format!("GET {address} HTTP/1.1\r\nHost: 127.0.0.1:8080\r\n\r\n")
}

/// The request with which a browser sends `form`.
fn post(form: &str) -> String {
    let length = form.len();
    format!("POST / HTTP/1.1\r\nHost: 127.0.0.1:8080\r\nContent-Length: {length}\r\n\r\n{form}")
}

/// What `app` answers to `request`: the first line, the other headers, and the body.
fn ask(app: &mut App, request: &str) -> (String, String, String) {
    let request = http::read(request.as_bytes()).expect("the request is whole");
    let answer = app.answer(request);
    let (head, body) = answer.split_once("\r\n\r\n").expect("the headers end");
    let (status, headers) = head.split_once("\r\n").expect("the first line ends");
    (status.to_owned(), headers.to_owned(), body.to_owned())
}

/// The headers of an answer with a body of `length` bytes of `kind`.
fn headers(kind: &str, length: usize) -> String {
    format!("Content-Type: {kind}; charset=utf-8\r\nContent-Length: {length}\r\nConnection: close")
}

/// The page of an app that answers with an error.
fn failed(message: &str) -> String {
    format!(
        "<!DOCTYPE html>\n<html lang=\"en\">\n\
         <meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\n\
         <link rel=\"stylesheet\" href=\"style.css\">\n\
         <title>Error</title>\n<h1>Error</h1>\n<p>{message}</p>\n"
    )
}

#[test]
fn each_app_answers_with_the_page_beside_its_code() {
    let examples = examples();
    let names: Vec<_> = examples.iter().map(|example| example.name).collect();
    assert_eq!(names, ["todo", "poll", "moon"]);
    for Example {
        name,
        script,
        forms,
        address,
    } in examples
    {
        let mut app = app(&format!("{name}.lit"), script);
        for form in forms {
            let (status, headers, body) = ask(&mut app, &post(form));
            assert_eq!(status, "HTTP/1.1 303 See Other");
            // The browser then asks for the page, so reloading it doesn't send the form again.
            assert!(headers.starts_with("Location: /\r\n"), "{headers}");
            assert_eq!(body, "");
        }
        let (status, sent, page) = ask(&mut app, &get(address));
        assert_eq!(status, "HTTP/1.1 200 OK");
        assert_eq!(sent, headers("text/html", page.len()));

        let shown = format!("site/apps/{name}.html");
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let real = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("{name}.html"));
        fs::write(&real, &page).expect("the page can be written");
        assert!(
            fs::read_to_string(root.join(&shown)).is_ok_and(|shown| shown == page),
            "{shown} isn't the page that the app gives, which is in {}",
            real.display()
        );

        let style = ask(&mut app, &get("/style.css"));
        let expected = headers("text/css", STYLE.len());
        assert_eq!(style, ("HTTP/1.1 200 OK".into(), expected, STYLE.into()));
    }
    assert_eq!(include_str!("../../../site/apps/style.css"), STYLE);
}

/// A script that fails, or never ends, when its page is asked for in a way that says so.
const BAD: &str = r#"
        local count = 0
        function get(query)
          nonlocal count
          count = count + 1
          if query.way == "forever" then while true do end end
          if query.way == "memory" then
            local text = "x"
            while true do text = text + text end
          end
          if query.way == "files" then io.open("secret.txt") end
          return f"{count}\n"
        end
        return {get = get}
    "#;

#[test]
fn a_script_that_fails_or_never_ends_loses_one_answer() {
    let mut app = app("bad.lit", BAD);
    for (way, message) in [
        (
            "forever",
            "instruction limit of 10000000 reached in one call (Limits::instructions)",
        ),
        (
            "memory",
            "memory limit of 16777216 bytes reached (Limits::memory)",
        ),
        (
            "files",
            "bad.lit:11: attempt to index a nil value (global 'io')",
        ),
    ] {
        let (status, _, page) = ask(&mut app, &get(&format!("/?way={way}")));
        assert_eq!(status, "HTTP/1.1 500 Internal Server Error", "{way}");
        assert_eq!(page, failed(message), "{way}");
    }
    let (status, _, page) = ask(&mut app, &get("/"));
    assert_eq!(status, "HTTP/1.1 200 OK");
    assert!(page.ends_with("\n4\n"), "{page}");
}

#[test]
fn a_poll_counts_only_the_choices_on_its_page() {
    let mut app = app("poll.lit", POLL);
    let (_, _, before) = ask(&mut app, &get("/"));
    assert!(before.ends_with("<p>0 votes</p>\n"), "{before}");
    for form in ["vote=Pluto", "vote=", "other=Mars", ""] {
        assert_eq!(ask(&mut app, &post(form)).0, "HTTP/1.1 303 See Other");
    }
    assert_eq!(ask(&mut app, &get("/")).2, before);
}

#[test]
fn the_moon_is_dark_when_new_and_bright_when_full() {
    let mut app = app("moon.lit", MOON);
    for (day, text) in [
        ("2000-01-06", "<p>About 0% lit, and shrinking</p>"),
        ("2000-01-21", "<p>About 100% lit, and growing</p>"),
    ] {
        let page = ask(&mut app, &get(&format!("/?day={day}"))).2;
        assert!(page.contains(text), "{page}");
        assert!(page.contains(&format!("value=\"{day}\"")), "{page}");
    }
}

#[test]
fn other_requests_get_no_page() {
    let mut app = app("moon.lit", MOON);
    // The moon has no form, so its script returns no `post`.
    for request in [
        get("/other"),
        get("/../secret.txt"),
        post("day=1969-07-20"),
        "PUT / HTTP/1.1\r\n\r\n".to_owned(),
        "\r\n".to_owned(),
    ] {
        let (status, ..) = ask(&mut app, &request);
        assert_eq!(status, "HTTP/1.1 404 Not Found", "{request}");
    }
}

#[test]
fn a_request_that_ends_early_or_is_too_long_is_refused() {
    let whole = post("text=Buy+bread");
    assert!(http::read(whole.as_bytes()).is_ok());
    assert!(http::read(&whole.as_bytes()[..whole.len() - 1]).is_err());

    // The headers and the form together may take 64 KB.
    let most = post(&"x".repeat(60_000));
    let longest = post(&"x".repeat(60_000 + (64 << 10) - most.len()));
    assert_eq!(longest.len(), 64 << 10);
    assert!(http::read(longest.as_bytes()).is_ok());
    let longer = post(&"x".repeat(60_001 + (64 << 10) - most.len()));
    assert!(http::read(longer.as_bytes()).is_err());
}

/// A web page that runs an app, as `site/live.js` does.
struct Page {
    session: Session,
    /// The memory that the page writes into.
    input: &'static [AtomicU8],
}

impl Page {
    /// Opens a page, whose clock shows `time`, for the script of the file `name`.
    fn open(time: i64, name: &str, script: &str) -> Self {
        let input = Vec::leak(iter::repeat_with(AtomicU8::default).take(66_000).collect());
        let mut page = Self {
            session: Session::new(input),
            input,
        };
        assert_eq!(page.read(), format!("{} 66000", input.as_ptr().addr()));
        assert_eq!(page.send(time, &format!("{name}\n{script}")), "");
        page
    }

    /// Writes the time and `text`, as much as fits before a 0, and returns the answer.
    fn send(&mut self, time: i64, text: &str) -> String {
        self.write(format!("{time}\n{text}").as_bytes());
        self.read()
    }

    fn write(&mut self, bytes: &[u8]) {
        let (last, places) = self.input.split_last().expect("the memory has room");
        for (place, byte) in places.iter().zip(bytes.iter().chain(iter::repeat(&0))) {
            place.store(*byte, Ordering::Relaxed);
        }
        last.store(0, Ordering::Relaxed);
    }

    fn read(&mut self) -> String {
        let answer = iter::repeat_with(|| self.session.next_byte());
        let answer = answer.take_while(|byte| *byte != 0).collect();
        String::from_utf8(answer).expect("the answer is UTF-8")
    }
}

#[test]
fn an_app_in_a_web_page_gives_the_answers_that_the_server_gives() {
    let ways = ["forever", "memory", "files", ""].map(|way| get(&format!("/?way={way}")));
    let mut cases = vec![("bad", BAD, ways.to_vec())];
    for example in examples() {
        let forms = example.forms.iter().map(|form| post(form));
        let others = [get(example.address), get("/style.css"), get("/other")];
        cases.push((example.name, example.script, forms.chain(others).collect()));
    }
    for (name, script, requests) in cases {
        let name = format!("{name}.lit");
        let mut app = app(&name, script);
        let mut page = Page::open(0, &name, script);
        for request in requests {
            let read = http::read(request.as_bytes()).expect("the request is whole");
            assert_eq!(
                page.send(0, &request),
                app.answer(read),
                "{name}: {request}"
            );
        }
    }
}

#[test]
fn an_app_in_a_web_page_has_the_time_of_the_page() {
    let mut page = Page::open(0, "moon.lit", MOON);
    for (time, day) in [
        (0, "January 01, 1970"),
        (1_798_502_399, "December 28, 2026"),
        (1_798_502_400, "December 29, 2026"),
    ] {
        let answer = page.send(time, &get("/"));
        assert!(answer.contains(&format!("<h1>{day}</h1>")), "{answer}");
    }
}

#[test]
fn a_web_page_refuses_a_request_that_is_too_long_and_goes_on() {
    let mut page = Page::open(0, "todo.lit", TODO);
    let head = post(&"x".repeat(60_000)).len() - 60_000;
    let longest = post(&"x".repeat((64 << 10) - head));
    assert_eq!(longest.len(), 64 << 10);
    let answer = page.send(i64::from(u32::MAX), &longest);
    assert!(answer.starts_with("HTTP/1.1 303 See Other\r\n"), "{answer}");

    let refused = http::failure("the request is too long");
    assert!(refused.ends_with(&failed("the request is too long")));
    for more in [1, 1_000, 100_000] {
        let longer = post(&"x".repeat((64 << 10) - head + more));
        assert_eq!(page.send(0, &longer), refused);
    }
    let answer = page.send(0, &get("/"));
    assert!(answer.ends_with("<p>0 of 0 left</p>\n"), "{answer}");
}

#[test]
fn a_script_that_does_not_run_answers_each_request_of_a_web_page_with_its_error() {
    for (script, error) in [
        ("return {get = }", "bad.lit:1: unexpected symbol near '}'"),
        ("error(\"no\")", "bad.lit:1: no"),
        (
            "while true do end",
            "instruction limit of 10000000 reached in one call (Limits::instructions)",
        ),
    ] {
        let mut page = Page::open(0, "bad.lit", script);
        for _ in 0..2 {
            let answer = page.send(0, &get("/"));
            assert_eq!(answer, http::failure(error), "{script}");
        }
    }
}

#[test]
fn a_web_page_gets_an_answer_to_whatever_it_writes() {
    let script = r#"return {get = function() return "a\0b\n" end}"#;
    let mut page = Page::open(0, "nul.lit", script);
    let answer = page.send(0, &get("/"));
    // The 0 in the page would end the answer.
    assert!(answer.ends_with("ab\n"), "{answer}");
    for bytes in [&b""[..], b"\n", b"\xff\xfe\n\xff", b"0", b"later\nGET"] {
        page.write(bytes);
        assert_eq!(page.read(), http::not_found(), "{}", bytes.escape_ascii());
    }
}
