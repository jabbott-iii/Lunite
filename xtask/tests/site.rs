//! Checks the website: that the files `cargo xtask site` writes are the ones committed in `site/`,
//! what it writes for small pages that use each construct it knows, and that every page says what
//! search engines and AI models need, with links that lead somewhere.

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

/// The website's address.
const ADDRESS: &str = "https://lunite-lang.org/";

/// The files that the task reads.
const SOURCES: [&str; 3] = [
    "site/index.html",
    "site/faq/index.md",
    "crates/cli/pages/primer.md",
];

/// The files that the task writes, in the order of its report.
const WRITTEN: [&str; 4] = [
    "site/faq/index.html",
    "site/primer/index.html",
    "site/404.html",
    "site/llms-full.txt",
];

/// The pages that search engines may show.
const PAGES: [&str; 3] = [
    "site/index.html",
    "site/faq/index.html",
    "site/primer/index.html",
];

/// The text of a file of this repository.
fn committed(path: &str) -> String {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join(path);
    fs::read_to_string(&path).unwrap_or_else(|error| panic!("{}: {error}", path.display()))
}

/// Makes a workspace named `name` with no members, the folders that the task writes into, and
/// `sources`, the text of each of [`SOURCES`]. It returns its folder.
fn workspace(name: &str, sources: [&str; 3]) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join("site")
        .join(name);
    if dir.exists() {
        fs::remove_dir_all(&dir).expect("the folder of an earlier run can be removed");
    }
    for folder in ["site/faq", "site/primer", "crates/cli/pages"] {
        fs::create_dir_all(dir.join(folder)).expect("the folder can be made");
    }
    let manifest = "[workspace]\nresolver = \"3\"\nmembers = []\n";
    fs::write(dir.join("Cargo.toml"), manifest).expect("the manifest can be written");
    for (path, text) in SOURCES.iter().zip(sources) {
        fs::write(dir.join(path), text).expect("the source can be written");
    }
    dir
}

/// Runs `cargo xtask site` in `dir`.
fn site(dir: &Path) -> Output {
    Command::new(env!("CARGO_BIN_EXE_xtask"))
        .arg("site")
        .current_dir(dir)
        .output()
        .expect("`cargo xtask` runs")
}

/// The report for files that are all `change`.
fn report(change: &str) -> String {
    WRITTEN.map(|path| format!("{path}: {change}\n")).concat()
}

/// The part of `text` between `start` and the next `end`.
fn between<'a>(text: &'a str, start: &str, end: &str) -> &'a str {
    let (_, rest) = text
        .split_once(start)
        .unwrap_or_else(|| panic!("no {start}"));
    rest.split_once(end)
        .unwrap_or_else(|| panic!("no {end} after {start}"))
        .0
}

#[test]
fn the_committed_files_are_the_ones_the_task_writes() {
    let sources = SOURCES.map(committed);
    let dir = workspace("committed", sources.each_ref().map(String::as_str));
    let first = site(&dir);
    assert_eq!(String::from_utf8_lossy(&first.stderr), "");
    assert_eq!(String::from_utf8_lossy(&first.stdout), report("new"));
    for path in WRITTEN {
        let written = fs::read_to_string(dir.join(path)).expect("the task wrote the file");
        assert!(
            written == committed(path),
            "{path} is out of date: run `cargo xtask site`"
        );
    }
}

#[test]
fn a_second_run_leaves_every_file_as_it_is_and_finds_cargo_on_the_path() {
    let dir = workspace("again", [FRONT, QUESTIONS, PRIMER]);
    let first = site(&dir);
    assert_eq!(String::from_utf8_lossy(&first.stdout), report("new"));
    let again = Command::new(env!("CARGO_BIN_EXE_xtask"))
        .arg("site")
        .current_dir(&dir)
        .env_remove("CARGO")
        .output()
        .expect("`cargo xtask` runs");
    assert_eq!(String::from_utf8_lossy(&again.stdout), report("unchanged"));
    assert_eq!(again.status.code(), Some(0));
}

/// A front page with each tag that the task turns into Markdown, and parts that it leaves out.
const FRONT: &str = "\
<head><title>x</title></head>
<nav><a href=\"#top\">Menu</a></nav>
<h1>A &lt;b&gt; language</h1>
<p class=\"lede\">Two
   lines, <b>bold</b>, <code>a &amp; b</code>, and <a class=\"x\" href=\"faq/\">a link</a>.</p>
<p class=\"actions\"><a href=\"#try\">Try</a></p>
<ul>
  <li><h3>Point</h3><p>Text.</p></li>
</ul>
<ul>
  <li>One</li>
  <li><a href=\"https://example.com/\">Two</a></li>
</ul>
<pre class=\"code\" data-file=\"a.lit\"><code>if x then
  y()
end
</code></pre>
<pre class=\"run\"><kbd>lunite run a.lit</kbd>
<samp>1
</samp></pre>
<pre class=\"code\" data-language=\"rust\"><code>let x = 1;
</code></pre>
<pre class=\"shell\"><code>cargo run</code></pre>
<noscript><p>No script.</p></noscript>
<div class=\"bars\" data-chart=\"start\"></div>
<p>Counts:</p>
<div class=\"bars\">
  <div class=\"row ours\"><span class=\"name\">Lunite</span><span class=\"track\"></span><span class=\"value\">9</span></div>
</div>
<table><thead><tr><th scope=\"col\">A</th><th scope=\"col\">B</th></tr></thead>
<tbody>
<tr><th scope=\"row\">1</th><td>2</td></tr>
</tbody></table>
<h2 id=\"end\">End</h2>
<dl>
  <div><dt>To try</dt><dd><b>Yes.</b> Run it.</dd></div>
</dl>
</main>
<footer>Foot</footer>
";

/// Questions with each kind of answer.
const QUESTIONS: &str = "\
# Questions & answers

Intro.

## What is \"it\"?

A `<b>` [link `x`](../#end), **strong `y`**, and
<https://example.com/a>. An * and a [ and 1 < 2.

## How?

1. First,
   still first.
2. Second.
";

/// A page with a table, code, output, and a list.
const PRIMER: &str = "\
# Primer

| A | B |
| :- | :- |
| `a & b` | text |

## Part

### C's `d`

- one
- two

```lua
x = 1 < 2

```

```text
<1>
```
";

#[test]
fn writes_the_text_of_every_page_in_markdown() {
    let dir = workspace("small", [FRONT, QUESTIONS, PRIMER]);
    let output = site(&dir);
    assert_eq!(String::from_utf8_lossy(&output.stderr), "");
    let text = fs::read_to_string(dir.join("site/llms-full.txt")).expect("the task wrote it");
    assert_eq!(
        text,
        "\
# Lunite: the text of https://lunite-lang.org/

# A <b> language

Source: https://lunite-lang.org/

Two lines, **bold**, `a & b`, and [a link](https://lunite-lang.org/faq/).

### Point

Text.

- One
- [Two](https://example.com/)

`a.lit`:

```lua
if x then
  y()
end
```

```text
$ lunite run a.lit
1
```

```rust
let x = 1;
```

```bash
cargo run
```

Counts:

- Lunite: 9

| A | B |
| :- | :- |
| 1 | 2 |

## End

- To try: **Yes.** Run it.

# Questions & answers

Source: https://lunite-lang.org/faq/

Intro.

## What is \"it\"?

A `<b>` [link `x`](https://lunite-lang.org/#end), **strong `y`**, and
<https://example.com/a>. An * and a [ and 1 < 2.

## How?

1. First,
   still first.
2. Second.

# Primer

Source: https://lunite-lang.org/primer/

| A | B |
| :- | :- |
| `a & b` | text |

## Part

### C's `d`

- one
- two

```lua
x = 1 < 2

```

```text
<1>
```
"
    );
}

#[test]
fn writes_pages_in_html_with_the_questions_as_structured_data() {
    let dir = workspace("pages", [FRONT, QUESTIONS, PRIMER]);
    assert_eq!(String::from_utf8_lossy(&site(&dir).stderr), "");
    let page = |path: &str| fs::read_to_string(dir.join(path)).expect("the task wrote it");

    let faq = page("site/faq/index.html");
    assert_eq!(between(&faq, "<h1>", "</h1>"), "Questions &amp; answers");
    assert_eq!(
        between(&faq, "<main class=\"wrap page\">\n", "</main>"),
        "\
<nav class=\"contents\" aria-label=\"On this page\">
<ul>
<li><a href=\"#what-is-it\">What is \"it\"?</a></li>
<li><a href=\"#how\">How?</a></li>
</ul>
</nav>
<article>
<p>Intro.</p>
<h2 id=\"what-is-it\">What is \"it\"?</h2>
<p>A <code>&lt;b&gt;</code> <a href=\"../#end\">link <code>x</code></a>, <strong>strong <code>y</code></strong>, and
<a href=\"https://example.com/a\">example.com/a</a>. An * and a [ and 1 &lt; 2.</p>
<h2 id=\"how\">How?</h2>
<ol>
<li>First,
still first.</li>
<li>Second.</li>
</ol>
</article>
"
    );
    assert_eq!(
        between(&faq, "\"mainEntity\": [\n", "\n  ]"),
        r#"   {"@type": "Question", "name": "What is \"it\"?",
    "acceptedAnswer": {"@type": "Answer", "text": "A \u003cb> link x, strong y, and example.com/a. An * and a [ and 1 \u003c 2."}},
   {"@type": "Question", "name": "How?",
    "acceptedAnswer": {"@type": "Answer", "text": "First, still first. Second."}}"#
    );

    let primer = page("site/primer/index.html");
    assert!(!primer.contains("mainEntity"));
    assert_eq!(
        between(&primer, "<article>\n", "</article>"),
        "\
<div class=\"scroll\"><table>
<thead><tr><th scope=\"col\">A</th><th scope=\"col\">B</th></tr>
</thead>
<tbody>
<tr><td><code>a &amp; b</code></td><td>text</td></tr>
</tbody>
</table></div>
<h2 id=\"part\">Part</h2>
<h3 id=\"cs-d\">C's <code>d</code></h3>
<ul>
<li>one</li>
<li>two</li>
</ul>
<pre class=\"code\"><code>x = 1 &lt; 2

</code></pre>
<pre class=\"run\"><samp>&lt;1&gt;
</samp></pre>
"
    );

    // The server gives this page at any address, so its links start at the site's root.
    let missing = page("site/404.html");
    assert!(missing.contains("<meta name=\"robots\" content=\"noindex\">"));
    assert!(missing.contains("<link rel=\"stylesheet\" href=\"/style.css\">"));
    assert!(!missing.contains("canonical") && !missing.contains("class=\"contents\""));
}

#[test]
fn a_missing_source_stops_the_task() {
    for missing in SOURCES {
        let dir = workspace("missing", [FRONT, QUESTIONS, PRIMER]);
        let path = dir.join(missing);
        fs::remove_file(&path).expect("the source can be removed");
        let output = site(&dir);
        let error = String::from_utf8_lossy(&output.stderr);
        let start = format!("error: couldn't read `{}`: ", path.display());
        assert!(error.starts_with(&start), "{error}");
        assert_eq!(output.status.code(), Some(1));
        assert!(!dir.join("site/llms-full.txt").exists());
    }
}

#[test]
fn a_file_that_cannot_be_saved_stops_the_task() {
    let dir = workspace("unsaved", [FRONT, QUESTIONS, PRIMER]);
    let path = dir.join("site/404.html");
    fs::create_dir(&path).expect("a folder can take the file's name");
    let output = site(&dir);
    let error = String::from_utf8_lossy(&output.stderr);
    let start = format!("error: couldn't save `{}`: ", path.display());
    assert!(error.starts_with(&start), "{error}");
    assert_eq!(output.status.code(), Some(1));
}

#[test]
fn a_folder_outside_a_workspace_stops_the_task() {
    let dir = workspace("outside", [FRONT, QUESTIONS, PRIMER]);
    fs::write(dir.join("Cargo.toml"), "not TOML").expect("the manifest can be written");
    let output = site(&dir);
    assert_eq!(String::from_utf8_lossy(&output.stdout), "");
    assert_eq!(output.status.code(), Some(1));
}

#[test]
fn every_page_describes_itself_to_search_engines() {
    let mut addresses = BTreeSet::new();
    let mut titles = BTreeSet::new();
    let mut descriptions = BTreeSet::new();
    for path in PAGES {
        let page = committed(path);
        let title = between(&page, "<title>", "</title>").to_owned();
        let description = between(&page, "<meta name=\"description\" content=\"", "\"").to_owned();
        let folder = between(path, "site/", "index.html");
        let address = format!("{ADDRESS}{folder}");

        // Search results cut a longer title or description off.
        assert!(title.chars().count() <= 60, "{path}: {title}");
        assert!(description.chars().count() <= 160, "{path}: {description}");
        assert_eq!(page.matches("<h1").count(), 1, "{path}");
        assert_eq!(
            between(&page, "<link rel=\"canonical\" href=\"", "\""),
            address
        );
        for (property, value) in [
            ("title", &title),
            ("description", &description),
            ("url", &address),
            ("image", &format!("{ADDRESS}social-card.png")),
        ] {
            let start = format!("<meta property=\"og:{property}\" content=\"");
            assert_eq!(between(&page, &start, "\""), value, "{path}");
        }
        assert!(!page.contains("noindex"), "{path}");
        addresses.insert(address);
        titles.insert(title);
        descriptions.insert(description);
    }
    assert_eq!((titles.len(), descriptions.len()), (3, 3));

    let sitemap = committed("site/sitemap.xml");
    let listed: BTreeSet<String> = sitemap
        .split("<loc>")
        .skip(1)
        .filter_map(|rest| rest.split_once("</loc>"))
        .map(|(address, _)| address.to_owned())
        .collect();
    assert_eq!(listed, addresses);
    let robots = committed("site/robots.txt");
    assert!(robots.contains(&format!("Sitemap: {ADDRESS}sitemap.xml\n")));
    let llms = committed("site/llms.txt");
    for address in &addresses {
        assert!(llms.contains(&format!("]({address})")), "{address}");
    }
}

/// The file in `site/` that `link` on the page at `path` leads to, or `None` when it leads to
/// another site.
fn target(path: &str, link: &str) -> Option<PathBuf> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../site");
    let page = Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join(path);
    let file = if let Some(file) = link.strip_prefix(ADDRESS) {
        root.join(file)
    } else if link.starts_with("https:") {
        return None;
    } else if let Some(file) = link.strip_prefix('/') {
        root.join(file)
    } else if link.is_empty() {
        page
    } else {
        page.with_file_name(link)
    };
    Some(if file.is_dir() {
        file.join("index.html")
    } else {
        file
    })
}

#[test]
fn every_link_within_the_site_leads_to_a_file_and_an_anchor() {
    let html = [" href=\"", " src=\"", " content=\"https:"];
    let mut checked = 0;
    for path in PAGES.into_iter().chain(["site/404.html"]) {
        let page = committed(path);
        for start in html {
            for rest in page.split(start).skip(1) {
                let (link, _) = rest.split_once('"').expect("the link ends");
                let link = match start {
                    " content=\"https:" => format!("https:{link}"),
                    _ => link.to_owned(),
                };
                checked += check(path, &link);
            }
        }
    }
    for path in ["site/llms.txt", "site/llms-full.txt"] {
        for rest in committed(path).split("](").skip(1) {
            let (link, _) = rest.split_once(')').expect("the link ends");
            checked += check(path, link);
        }
    }
    // A page read wrongly would hold few links, or none.
    assert!(checked > 100, "{checked}");
}

/// Checks that `link` on the page at `path` leads to a file, and to an anchor in it when it names
/// one. It returns how many links it checked: none for a link to another site.
fn check(path: &str, link: &str) -> usize {
    let (address, anchor) = link.split_once('#').unwrap_or((link, ""));
    let Some(file) = target(path, address) else {
        return 0;
    };
    let found = fs::read(&file).unwrap_or_else(|error| panic!("{path}: {link}: {error}"));
    let id = format!(" id=\"{anchor}\"");
    let found = String::from_utf8_lossy(&found);
    assert!(anchor.is_empty() || found.contains(&id), "{path}: {link}");
    1
}
