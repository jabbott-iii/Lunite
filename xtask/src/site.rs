//! `cargo xtask site`: writes the website's files that come from other files, as the
//! [quality document] describes. Everything else in `site/` is written by hand.
//!
//! - Two parts of the front page, `index.html`: its graphs, which [`drawn`] makes from the page's
//!   table, and the versions in the addresses of the files that it loads ([`stamped`]).
//! - `faq/index.html`, from `faq/index.md` beside it.
//! - `primer/index.html`, from the page that `lunite primer` prints, so the two can't differ.
//! - `404.html`, the page for an address that doesn't exist.
//! - `llms-full.txt`, the text of every page in Markdown, for AI models: [`text_of`] reads the front
//!   page, and the other two pages are Markdown already.
//!
//! The files are committed, and `xtask/tests/site.rs` fails when one is out of date, so a publish
//! doesn't run this task.
//!
//! [`render`] knows only the Markdown that those pages use: headings, paragraphs, lists, tables with
//! a header, fenced code, code spans, strong text, links, and bare `https` links in angle brackets.
//! It has no nested lists. [`text_of`] knows only the tags of the front page.
//!
//! [quality document]: https://github.com/jabbott-iii/Lunite/blob/main/docs/04-quality.md#the-website

use std::env;
use std::ffi::OsString;
use std::fs;
use std::path::Path;

use crate::cargo::Workspace;
use crate::error::Error;
use crate::record::save;

/// The website's address.
const ADDRESS: &str = "https://lunite-lang.org/";

/// The files in `site/` that a page can't do without: its style and its scripts. A browser keeps its
/// copy of them for hours, so each page asks for them by addresses that hold their versions.
const LOADED: [&str; 3] = ["style.css", "site.js", "live.js"];

/// The page for an address that doesn't exist, in Markdown.
const NOT_FOUND: &str = "\
# This page isn't here

The address may be mistyped, or the page may have moved. Try [the front page](/), \
[the primer](/primer/), or [the questions and answers](/faq/).
";

/// A page written in Markdown, and what its HTML says about it besides its text.
struct Page {
    /// Its folder in `site/`, and so its address.
    folder: &'static str,
    /// The Markdown file, from the workspace's root.
    source: &'static str,
    title: &'static str,
    /// What a search result shows under the title.
    description: &'static str,
    /// The page's name in the path that a search result shows.
    name: &'static str,
    /// The page's type in schema.org's vocabulary. For an `FAQPage`, the structured data also holds
    /// each question, a heading of the second level, with its answer.
    kind: &'static str,
}

/// The pages written in Markdown, in the order `llms-full.txt` holds them.
const PAGES: [Page; 2] = [
    Page {
        folder: "faq",
        source: "site/faq/index.md",
        title: "Lunite FAQ: Speed, Safety, Lua, Python, and Rust",
        description: "What Lunite is, how it compares with Monty, Rhai, mlua, Lua, and Python, how \
                      fast it runs, how to embed it in Rust, and whether it’s ready.",
        name: "FAQ",
        kind: "FAQPage",
    },
    Page {
        folder: "primer",
        source: "crates/cli/pages/primer.md",
        title: "Lunite Primer: The Language on One Page",
        description: "Learn Lunite’s syntax from Lua or Python: operators, indexes, truth, \
                      locals, lists, and errors, with examples and exactly what each one prints.",
        name: "Primer",
        kind: "TechArticle",
    },
];

/// Writes the files of the workspace that holds the current folder. It returns the report, one line
/// for each file, which says whether the file is new, changed, or unchanged.
///
/// It runs Cargo from `CARGO`, which Cargo sets when it runs `xtask`, or finds `cargo` on the
/// `PATH`.
///
/// # Errors
///
/// Returns an error when the workspace can't be located ([`Error::Start`], [`Error::Failed`], or
/// [`Error::Output`] from `cargo metadata`), when a source can't be read ([`Error::Read`]), or when
/// a file can't be saved, after saving the ones before it ([`Error::Save`]).
pub(crate) fn run() -> Result<String, Error> {
    let cargo = env::var_os("CARGO").unwrap_or_else(|| OsString::from("cargo"));
    let root = Workspace::locate(&cargo)?.root;
    let mut versions = Vec::new();
    for file in LOADED {
        let text = read(&root, &format!("site/{file}"))?;
        versions.push((file, version(text.as_bytes())));
    }
    let front = stamped(&drawn(&read(&root, "site/index.html")?), "", &versions);
    let mut full = format!(
        "# Lunite: the text of {ADDRESS}\n\n{}",
        with_source(&text_of(&front), ADDRESS)
    );
    let mut files = vec![("site/index.html".to_owned(), front)];
    for page in &PAGES {
        let markdown = read(&root, page.source)?;
        let address = format!("{ADDRESS}{}/", page.folder);
        full.push('\n');
        full.push_str(&with_source(
            &markdown.replace("](../", &format!("]({ADDRESS}")),
            &address,
        ));
        let head = page_head(page, &address, &markdown);
        let html = document(&head, "../", &render(&markdown));
        let html = stamped(&html, "../", &versions);
        files.push((format!("site/{}/index.html", page.folder), html));
    }
    let head =
        "<title>Page not found: Lunite</title>\n<meta name=\"robots\" content=\"noindex\">\n";
    // The server gives this page at any address, so its links start at the site's root.
    let html = stamped(&document(head, "/", &render(NOT_FOUND)), "/", &versions);
    files.push(("site/404.html".to_owned(), html));
    files.push(("site/llms-full.txt".to_owned(), full));

    let mut report = String::new();
    for (name, text) in files {
        let path = root.join(&name);
        let change = save(&path, text.as_bytes()).map_err(|source| Error::Save { path, source })?;
        report.push_str(&format!("{name}: {change}\n"));
    }
    Ok(report)
}

/// The text of the file at `path`, from the workspace's root.
fn read(root: &Path, path: &str) -> Result<String, Error> {
    let path = root.join(path);
    fs::read_to_string(&path).map_err(|source| Error::Read { path, source })
}

/// The version of a file that holds `bytes`: their FNV-1a hash, which differs for different files,
/// except by a chance of 1 in 2^32.
fn version(bytes: &[u8]) -> String {
    let hash = bytes.iter().fold(0x811c_9dc5_u32, |hash, byte| {
        (hash ^ u32::from(*byte)).wrapping_mul(0x0100_0193)
    });
    format!("{hash:08x}")
}

/// `html` with a version in the address of each file that it loads, in place of an older one.
/// `root` is the way from the page's address to the site's root.
///
/// Without it, a browser that has kept an old style sheet or script would use it with a new page.
fn stamped(html: &str, root: &str, versions: &[(&str, String)]) -> String {
    let mut stamped = html.to_owned();
    for (file, version) in versions {
        let start = format!("=\"{root}{file}");
        if let Some((before, after)) = stamped.split_once(&start)
            && let Some((_, after)) = after.split_once('"')
        {
            stamped = format!("{before}{start}?v={version}\"{after}");
        }
    }
    stamped
}

/// The front page with each of its graphs drawn. A graph is a `<figure data-chart="…">`, which names
/// a row of the page's table, and this writes all that it holds.
///
/// The graphs are part of the page's HTML, so they need no JavaScript, and the table is the one
/// source of their numbers. `benches/compare.py` writes its rows, but for those of the test on AI
/// models, whose numbers are in `experiments/tasks/README.md`.
fn drawn(page: &str) -> String {
    let mut parts = page.split("<figure data-chart=\"");
    let mut drawn = parts.next().unwrap_or_default().to_owned();
    for part in parts {
        let (name, rest) = part.split_once('"').unwrap_or((part, ""));
        let (_, rest) = rest.split_once("</figure>").unwrap_or(("", rest));
        let graph = graph(page, name);
        drawn.push_str(&format!(
            "<figure data-chart=\"{name}\">\n{graph}</figure>{rest}"
        ));
    }
    drawn
}

/// What the graph of the table's row `name` holds: the name that a reader sees, and a bar for each
/// language with a number in that row, the best first.
///
/// The least is best, unless the row has `data-best="most"`. A `data-planned` in the row holds the
/// number of the syntax that Lunite will have, which gets a bar too.
fn graph(page: &str, name: &str) -> String {
    let languages = cells(page, "<thead><tr>");
    let start = format!("<tr data-row=\"{name}\"");
    let row = cells(page, &start);
    let (_, tag) = page.split_once(&start).unwrap_or_default();
    let (tag, _) = tag.split_once('>').unwrap_or_default();
    let title = row.first().map_or("", String::as_str);
    let (title, unit) = title.rsplit_once(", ").unwrap_or((title, ""));
    // These two stand right behind their number.
    let space = if ["%", "×"].contains(&unit) { "" } else { " " };
    let planned = ("Lunite, planned", attribute(tag, "data-planned"));
    let mut bars: Vec<(&str, &str, f64)> = languages
        .iter()
        .zip(&row)
        .skip(1)
        .map(|(language, number)| (language.as_str(), number.as_str()))
        .chain([planned])
        .filter_map(|(language, number)| {
            // A language without a number has a dash.
            let value = number.replace(',', "").parse().ok()?;
            Some((language, number, value))
        })
        .collect();
    let most_first = attribute(tag, "data-best") == "most";
    bars.sort_by(|(.., a), (.., b)| {
        let (a, b) = if most_first { (b, a) } else { (a, b) };
        a.total_cmp(b)
    });
    let most = bars.iter().map(|(.., value)| *value).fold(0.0, f64::max);
    let bars: String = bars
        .iter()
        .map(|(language, number, value)| {
            let class = match *language {
                "Lunite" => " class=\"ours\"",
                "Lunite, planned" => " class=\"planned\"",
                _ => "",
            };
            format!(
                "<li{class}><span class=\"name\">{}</span> <i style=\"--of:{:.3}\"></i> \
                 <span class=\"value\">{}</span></li>\n",
                escape(language),
                value / most,
                format!("{number}{space}{unit}").trim_end()
            )
        })
        .collect();
    format!(
        "<figcaption><h4>{}</h4></figcaption>\n<ul class=\"bars\">\n{bars}</ul>\n",
        escape(title)
    )
}

/// The value of an attribute in what a tag holds, or nothing without it.
fn attribute<'a>(tag: &'a str, name: &str) -> &'a str {
    let (_, value) = tag.split_once(&format!(" {name}=\"")).unwrap_or_default();
    value.split_once('"').unwrap_or_default().0
}

/// The text of each cell of the first row on the page that starts with `start`, and then an empty
/// one for what follows the last cell.
fn cells(page: &str, start: &str) -> Vec<String> {
    let (_, row) = page.split_once(start).unwrap_or_default();
    let (row, _) = row.split_once("</tr>").unwrap_or_default();
    row.split("</t").map(shown).collect()
}

/// A page's Markdown with its address after its title, the first line.
fn with_source(markdown: &str, address: &str) -> String {
    let (title, text) = markdown.split_once('\n').unwrap_or((markdown, ""));
    format!("{title}\n\nSource: {address}\n{text}")
}

/// The part of a page's `<head>` that differs from page to page.
fn page_head(page: &Page, address: &str, markdown: &str) -> String {
    let Page {
        title,
        description,
        name,
        kind,
        ..
    } = page;
    let answers = match *kind {
        "FAQPage" => format!(",\n  \"mainEntity\": [\n{}\n  ]", questions(markdown)),
        _ => String::new(),
    };
    format!(
        r##"<title>{title}</title>
<meta name="description" content="{description}">
<link rel="canonical" href="{address}">
<meta name="author" content="Joseph Abbott III">
<meta name="robots" content="index, follow, max-image-preview:large, max-snippet:-1">
<meta property="og:type" content="article">
<meta property="og:site_name" content="Lunite">
<meta property="og:locale" content="en_US">
<meta property="og:title" content="{title}">
<meta property="og:description" content="{description}">
<meta property="og:url" content="{address}">
<meta property="og:image" content="{ADDRESS}social-card.png">
<meta property="og:image:width" content="1200">
<meta property="og:image:height" content="630">
<meta property="og:image:alt" content="Lunite: a scripting language for AI coding agents">
<meta name="twitter:card" content="summary_large_image">
<script type="application/ld+json">
{{"@context": "https://schema.org", "@graph": [
 {{"@type": "{kind}", "@id": "{address}#webpage", "url": "{address}", "name": "{title}",
  "headline": "{title}", "description": "{description}", "inLanguage": "en",
  "image": "{ADDRESS}social-card.png", "isPartOf": {{"@id": "{ADDRESS}#website"}},
  "about": {{"@id": "{ADDRESS}#language"}}, "author": {{"@id": "https://jabbott.dev/#person"}}{answers}}},
 {{"@type": "WebSite", "@id": "{ADDRESS}#website", "url": "{ADDRESS}", "name": "Lunite"}},
 {{"@type": "ComputerLanguage", "@id": "{ADDRESS}#language", "name": "Lunite", "url": "{ADDRESS}"}},
 {{"@type": "Person", "@id": "https://jabbott.dev/#person", "name": "Joseph Abbott III",
  "url": "https://jabbott.dev/"}},
 {{"@type": "BreadcrumbList", "itemListElement": [
  {{"@type": "ListItem", "position": 1, "name": "Lunite", "item": "{ADDRESS}"}},
  {{"@type": "ListItem", "position": 2, "name": "{name}", "item": "{address}"}}]}}
]}}
</script>
"##
    )
}

/// The questions of a page and their answers, as schema.org's `Question` values in JSON.
fn questions(markdown: &str) -> String {
    let questions: Vec<String> = markdown
        .split("\n## ")
        .skip(1)
        .map(|part| {
            let (question, answer) = part.split_once('\n').unwrap_or((part, ""));
            format!(
                r#"   {{"@type": "Question", "name": "{}",
    "acceptedAnswer": {{"@type": "Answer", "text": "{}"}}}}"#,
                json(question),
                json(&shown(&render(answer).html))
            )
        })
        .collect();
    questions.join(",\n")
}

/// The text that a browser shows for `html`, on one line.
fn shown(html: &str) -> String {
    let mut text = String::new();
    for part in html.split('<') {
        text.push_str(part.split_once('>').map_or(part, |(_, after)| after));
    }
    let words: Vec<&str> = text.split_whitespace().collect();
    unescape(&words.join(" "))
}

/// `text` for a JSON string in a `<script>`, where `</` would end the script.
fn json(text: &str) -> String {
    text.replace('\\', "\\\\")
        .replace('"', "\\\"")
        .replace('<', "\\u003c")
}

/// `text` for HTML, outside a tag.
fn escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

/// The opposite of [`escape`].
fn unescape(html: &str) -> String {
    html.replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&amp;", "&")
}

/// A whole HTML document. `root` is the way from its address to the site's root.
fn document(head: &str, root: &str, body: &Body) -> String {
    let Body {
        title,
        html,
        contents,
    } = body;
    let contents = match contents.as_str() {
        "" => String::new(),
        contents => format!(
            "<nav class=\"contents\" aria-label=\"On this page\">\n<ul>\n{contents}</ul>\n</nav>\n"
        ),
    };
    format!(
        r##"<!DOCTYPE html>
<html lang="en">
<!-- `cargo xtask site` writes this file. -->
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
{head}<meta name="color-scheme" content="dark">
<meta name="theme-color" content="#0b0c2a">
<link rel="icon" href="{root}icon-32.png" sizes="32x32" type="image/png">
<link rel="icon" href="{root}logo.svg" type="image/svg+xml">
<link rel="apple-touch-icon" href="{root}icon-180.png">
<link rel="manifest" href="{root}site.webmanifest">
<link rel="alternate" href="{root}llms.txt" type="text/markdown" title="Lunite for language models">
<link rel="stylesheet" href="{root}style.css">
<script src="{root}site.js" defer></script>
</head>
<body>

<header class="top">
  <nav aria-label="Main">
    <a class="brand" href="{root}"><img src="{root}logo.svg" alt="" width="34" height="34">Lunite</a>
    <a href="{root}#examples">Examples</a>
    <a href="{root}#benchmarks">Benchmarks</a>
    <a href="{root}#status">Status</a>
    <a href="{root}primer/">Primer</a>
    <a href="{root}faq/">FAQ</a>
    <a href="https://github.com/jabbott-iii/Lunite">GitHub</a>
  </nav>
  <h1>{title}</h1>
</header>

<main class="wrap page">
{contents}<article>
{html}</article>
</main>

<footer>
  <div class="wrap">
    <a class="brand" href="{root}"><img src="{root}logo.svg" alt="" width="34" height="34">Lunite</a>
    <nav aria-label="Documents">
      <a href="{root}primer/">Primer</a>
      <a href="{root}faq/">FAQ</a>
      <a href="{root}#try">Try it</a>
      <a href="https://github.com/jabbott-iii/Lunite">Source</a>
    </nav>
    <p>Made by <a href="https://jabbott.dev/" rel="author">Joseph Abbott III</a>, under the <a href="https://github.com/jabbott-iii/Lunite/blob/main/LICENSE">MIT License</a>. For AI models: <a href="{root}llms.txt">llms.txt</a>.</p>
  </div>
</footer>
</body>
</html>
"##
    )
}

/// What [`render`] makes of a Markdown document.
#[derive(Debug, PartialEq, Eq)]
struct Body {
    /// The heading of the first level, in HTML.
    title: String,
    /// The rest of the document, in HTML.
    html: String,
    /// A list item with a link for each heading of the second level.
    contents: String,
}

/// Turns a Markdown document into HTML.
fn render(markdown: &str) -> Body {
    let mut body = Body {
        title: String::new(),
        html: String::new(),
        contents: String::new(),
    };
    let mut lines = markdown.lines().peekable();
    while let Some(line) = lines.next() {
        if line.is_empty() {
            continue;
        }
        if let Some(title) = line.strip_prefix("# ") {
            body.title = inline(title);
        } else if let Some(heading) = line.strip_prefix("## ") {
            let (id, heading) = (slug(heading), inline(heading));
            body.html
                .push_str(&format!("<h2 id=\"{id}\">{heading}</h2>\n"));
            body.contents
                .push_str(&format!("<li><a href=\"#{id}\">{heading}</a></li>\n"));
        } else if let Some(heading) = line.strip_prefix("### ") {
            let (id, heading) = (slug(heading), inline(heading));
            body.html
                .push_str(&format!("<h3 id=\"{id}\">{heading}</h3>\n"));
        } else if let Some(tag) = line.strip_prefix("```") {
            let code: String = lines
                .by_ref()
                .take_while(|line| *line != "```")
                .map(|line| format!("{}\n", escape(line)))
                .collect();
            body.html.push_str(&match tag {
                "text" => format!("<pre class=\"run\"><samp>{code}</samp></pre>\n"),
                _ => format!("<pre class=\"code\"><code>{code}</code></pre>\n"),
            });
        } else {
            let mut block = vec![line];
            while let Some(line) = lines.next_if(|line| !line.is_empty()) {
                block.push(line);
            }
            body.html.push_str(&match item(line) {
                Some(_) => list(&block),
                None if line.starts_with('|') => table(&block),
                None => format!("<p>{}</p>\n", inline(&block.join("\n"))),
            });
        }
    }
    body
}

/// A heading's anchor, as GitHub makes it.
fn slug(heading: &str) -> String {
    heading
        .to_lowercase()
        .replace(' ', "-")
        .replace(|c: char| !c.is_alphanumeric() && c != '-', "")
}

/// The text of a list item's first line, after its `-` or its number.
fn item(line: &str) -> Option<&str> {
    line.trim_start_matches(|c: char| c.is_ascii_digit())
        .strip_prefix(". ")
        .or_else(|| line.strip_prefix("- "))
}

/// A list, numbered when its first line starts with a digit.
fn list(lines: &[&str]) -> String {
    let mut items: Vec<String> = Vec::new();
    for line in lines {
        match (item(line), items.last_mut()) {
            (None, Some(last)) => {
                last.push('\n');
                last.push_str(line.trim_start());
            }
            (text, _) => items.push(text.unwrap_or(line).to_owned()),
        }
    }
    let tag = if lines[0].starts_with('-') {
        "ul"
    } else {
        "ol"
    };
    let items: String = items
        .iter()
        .map(|item| format!("<li>{}</li>\n", inline(item)))
        .collect();
    format!("<{tag}>\n{items}</{tag}>\n")
}

/// A table: its header, the line of dashes under it, and its rows.
fn table(lines: &[&str]) -> String {
    let row = |line: &str, tag: &str| {
        let cells: String = line
            .trim_matches('|')
            .split('|')
            .map(|cell| format!("<{tag}>{}</{tag}>", inline(cell.trim())))
            .collect();
        format!("<tr>{cells}</tr>\n")
    };
    let head = row(lines[0], "th scope=\"col\"").replace("</th scope=\"col\">", "</th>");
    let rows: String = lines.iter().skip(2).map(|line| row(line, "td")).collect();
    format!(
        "<div class=\"scroll\"><table>\n<thead>{head}</thead>\n<tbody>\n{rows}</tbody>\n</table></div>\n"
    )
}

/// The text of a paragraph, a list item, or a cell, in HTML.
fn inline(text: &str) -> String {
    let mut html = String::new();
    let mut rest = text;
    while let Some(at) = rest.find(['`', '*', '[', '<']) {
        let (before, here) = rest.split_at(at);
        html.push_str(&escape(before));
        if let Some((code, after)) = between(here, "`", "`") {
            html.push_str(&format!("<code>{}</code>", escape(code)));
            rest = after;
        } else if let Some((strong, after)) = between(here, "**", "**") {
            html.push_str(&format!("<strong>{}</strong>", inline(strong)));
            rest = after;
        } else if let Some((label, after)) = between(here, "[", "](")
            && let Some((address, after)) = after.split_once(')')
        {
            html.push_str(&format!("<a href=\"{address}\">{}</a>", inline(label)));
            rest = after;
        } else if let Some((address, after)) = between(here, "<https://", ">") {
            html.push_str(&format!("<a href=\"https://{address}\">{address}</a>"));
            rest = after;
        } else {
            let (mark, after) = here.split_at(1);
            html.push_str(&escape(mark));
            rest = after;
        }
    }
    html.push_str(&escape(rest));
    html
}

/// The text between `open`, which starts `text`, and the next `close`, and the text after it.
fn between<'a>(text: &'a str, open: &str, close: &str) -> Option<(&'a str, &'a str)> {
    text.strip_prefix(open)?.split_once(close)
}

/// The front page's text in Markdown, from its title to the end of its `<main>`, without the parts
/// that only a person needs: the buttons, and the graphs of the page's table, which holds the same
/// numbers.
fn text_of(page: &str) -> String {
    let (_, page) = page.split_once("<h1").unwrap_or(("", page));
    let (page, _) = page.split_once("</main>").unwrap_or((page, ""));
    let page = format!("<h1{page}");
    let mut text = Text::default();
    let mut rest = page.as_str();
    while let Some((words, after)) = rest.split_once('<') {
        text.words(words);
        let (tag, after) = after.split_once('>').unwrap_or((after, ""));
        let end = match tag {
            "p class=\"actions\"" => "</p>",
            _ if tag.starts_with("figure data-chart=") => "</figure>",
            _ => "",
        };
        // Every text holds an empty one at its start, so a tag that stays in ends there.
        rest = after.split_once(end).map_or("", |(_, rest)| rest);
        text.tag(tag, rest);
    }
    format!("{}\n", text.markdown.trim())
}

/// The Markdown that [`text_of`] has written so far.
#[derive(Default)]
struct Text {
    markdown: String,
    /// Whether the text is inside a `<pre>`, where each space and line break counts.
    pre: bool,
    /// The address of the link that the text is inside.
    link: String,
    /// How many columns the table has.
    columns: usize,
}

impl Text {
    /// Adds the text between two tags.
    fn words(&mut self, html: &str) {
        for c in unescape(html).chars() {
            if self.pre || !c.is_whitespace() {
                self.markdown.push(c);
            } else if !self.markdown.ends_with(char::is_whitespace) {
                self.markdown.push(' ');
            }
        }
    }

    /// Starts a new line, and after a line of another kind, a new block.
    fn line(&mut self, start: &str) {
        let text = self.markdown.trim_end_matches(' ');
        let end = if text.ends_with("\n\n") { "" } else { "\n" };
        self.markdown = format!("{text}{end}{start}");
    }

    /// Starts a new block.
    fn block(&mut self, start: &str) {
        self.markdown = format!("{}\n\n{start}", self.markdown.trim_end());
    }

    /// Adds what a tag stands for. `rest` is the page after it.
    fn tag(&mut self, tag: &str, rest: &str) {
        match tag.split_once(' ').map_or(tag, |(name, _)| name) {
            "h1" => self.block("# "),
            "h2" => self.block("## "),
            "h3" => self.block("### "),
            "h4" => self.block("#### "),
            "p" | "ul" | "ol" | "dl" | "table" | "summary" | "/h1" | "/h2" | "/h3" | "/h4" => {
                self.block("");
            }
            // An item with a heading reads as a part of the page, not as a line of a list.
            "li" if rest.trim_start().starts_with("<h3") => {}
            "li" | "dt" => self.line("- "),
            "/dt" => self.words(": "),
            "b" | "/b" => self.markdown.push_str("**"),
            "code" | "/code" if !self.pre => self.markdown.push('`'),
            "pre" => {
                let file = attribute(tag, "data-file");
                if !file.is_empty() {
                    self.block(&format!("`{file}`:"));
                }
                let kind = (attribute(tag, "class"), attribute(tag, "data-language"));
                self.block(match kind {
                    ("code", "rust") => "```rust\n",
                    ("code", _) => "```lua\n",
                    ("shell", _) => "```bash\n",
                    _ => "```text\n",
                });
                self.pre = true;
            }
            "/pre" => {
                self.pre = false;
                self.markdown = format!("{}\n```\n\n", self.markdown.trim_end());
            }
            "kbd" => self.markdown.push_str("$ "),
            "a" => {
                self.markdown.push('[');
                self.link = attribute(tag, "href").to_owned();
            }
            "/a" => {
                let site = if self.link.starts_with("https:") {
                    ""
                } else {
                    ADDRESS
                };
                self.markdown.push_str(&format!("]({site}{})", self.link));
            }
            "tr" => self.line("|"),
            "th" | "td" => {
                self.markdown.push(' ');
                self.columns += 1;
            }
            "/th" | "/td" => self.markdown.push_str(" |"),
            "/thead" => {
                let rule = "|".to_owned() + &" :- |".repeat(self.columns);
                self.line(&rule);
            }
            // A bar has a name, and then its number.
            "span" if attribute(tag, "class") == "value" => {
                self.markdown = format!("{}: ", self.markdown.trim_end());
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{shown, text_of};
    use crate::json::{Value, parse};

    /// Each page that holds structured data.
    const PAGES: [&str; 3] = [
        include_str!("../../site/index.html"),
        include_str!("../../site/faq/index.html"),
        include_str!("../../site/primer/index.html"),
    ];

    /// The values of a page's structured data, each with its type.
    fn graph(page: &str) -> Vec<(String, Value)> {
        let (_, data) = page
            .split_once("<script type=\"application/ld+json\">")
            .expect("the page has structured data");
        let (data, _) = data.split_once("</script>").expect("the data ends");
        let data = parse(data.as_bytes()).expect("the data is JSON");
        let context = data.get("@context").and_then(Value::as_str);
        assert_eq!(context, Some("https://schema.org"));
        let values = data.get("@graph").and_then(Value::as_array);
        values
            .expect("the data is a graph")
            .iter()
            .map(|value| {
                let kind = value.get("@type").and_then(Value::as_str);
                (kind.expect("a value has a type").to_owned(), value.clone())
            })
            .collect()
    }

    #[test]
    fn every_page_describes_the_language_and_itself_in_structured_data() {
        let kinds = PAGES.map(|page| {
            let kinds = graph(page).into_iter().map(|(kind, _)| kind);
            kinds.collect::<Vec<String>>()
        });
        let front: Vec<String> = [
            "WebSite",
            "WebPage",
            "ComputerLanguage",
            "SoftwareSourceCode",
            "Person",
        ]
        .map(str::to_owned)
        .into();
        let text = |kind: &str| -> Vec<String> {
            [
                kind,
                "WebSite",
                "ComputerLanguage",
                "Person",
                "BreadcrumbList",
            ]
            .map(str::to_owned)
            .into()
        };
        assert_eq!(kinds, [front, text("FAQPage"), text("TechArticle")]);
    }

    #[test]
    fn the_structured_answers_are_the_ones_the_page_shows() {
        let page = PAGES[1];
        let (_, faq) = graph(page).swap_remove(0);
        let questions = faq.get("mainEntity").and_then(Value::as_array);
        let text = |value: Option<&Value>| {
            let text = value.and_then(Value::as_str);
            text.expect("the value is text").to_owned()
        };
        let questions: Vec<(String, String)> = questions
            .expect("the page has questions")
            .iter()
            .map(|question| {
                let answer = question.get("acceptedAnswer");
                let answer = answer.expect("a question has an answer");
                (text(question.get("name")), text(answer.get("text")))
            })
            .collect();
        let shown: Vec<(String, String)> = page
            .split("<h2 id=")
            .skip(1)
            .map(|part| {
                let (question, answer) = part.split_once("</h2>").expect("the heading ends");
                let (answer, _) = answer.split_once("</article>").unwrap_or((answer, ""));
                (super::shown(&format!("<h2 id={question}")), shown(answer))
            })
            .collect();
        assert_eq!(shown.len(), 16);
        assert_eq!(questions, shown);
    }

    #[test]
    fn a_page_cut_short_gives_the_text_it_has() {
        assert_eq!(text_of("<h1>Title</h1><p>Text <b"), "# Title\n\nText **\n");
        assert_eq!(text_of("<h1>Title</h1><p class=\"actions\">x"), "# Title\n");
        let graph = "<h1>Title</h1><figure data-chart=\"start\">x";
        assert_eq!(text_of(graph), "# Title\n");
    }
}
