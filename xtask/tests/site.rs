//! Checks the website: that the files `cargo xtask site` writes are the ones committed in `site/`,
//! what it writes for small pages that use each construct it knows, that each graph shows the
//! numbers it should, and that every page says what search engines and AI models need, with links
//! that lead somewhere.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

/// The website's address.
const ADDRESS: &str = "https://lunite-lang.org/";

/// The files that the task reads.
const SOURCES: [&str; 6] = [
    "site/style.css",
    "site/site.js",
    "site/live.js",
    "site/index.html",
    "site/faq/index.md",
    "crates/cli/pages/primer.md",
];

/// A small text for each of [`SOURCES`]. The versions of the first three are test vectors of the
/// FNV-1a hash.
const SMALL: [&str; 6] = ["a", "", "foobar", FRONT, QUESTIONS, PRIMER];

/// The files that the task writes, in the order of its report.
const WRITTEN: [&str; 5] = [
    "site/index.html",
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
fn workspace(name: &str, sources: [&str; 6]) -> PathBuf {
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

/// The report of a run that found the front page as `front` says, and every other file as `others`.
fn report(front: &str, others: &str) -> String {
    let line = |path| match path {
        "site/index.html" => format!("{path}: {front}\n"),
        _ => format!("{path}: {others}\n"),
    };
    WRITTEN.map(line).concat()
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
    for path in WRITTEN {
        let written = fs::read_to_string(dir.join(path)).expect("the task wrote the file");
        assert!(
            written == committed(path),
            "{path} is out of date: run `cargo xtask site`"
        );
    }
    let report = report("unchanged", "new");
    assert_eq!(String::from_utf8_lossy(&first.stdout), report);
}

#[test]
fn a_second_run_leaves_every_file_as_it_is_and_finds_cargo_on_the_path() {
    let dir = workspace("again", SMALL);
    let first = site(&dir);
    let report = report("changed", "new");
    assert_eq!(String::from_utf8_lossy(&first.stdout), report);
    let again = Command::new(env!("CARGO_BIN_EXE_xtask"))
        .arg("site")
        .current_dir(&dir)
        .env_remove("CARGO")
        .output()
        .expect("`cargo xtask` runs");
    let unchanged = WRITTEN.map(|path| format!("{path}: unchanged\n")).concat();
    assert_eq!(String::from_utf8_lossy(&again.stdout), unchanged);
    assert_eq!(again.status.code(), Some(0));
}

/// A front page with each tag that the task turns into Markdown, and parts that it leaves out.
const FRONT: &str = "\
<head><title>x</title>
<link rel=\"stylesheet\" href=\"style.css\">
<script src=\"site.js\" defer></script>
<script src=\"live.js?v=01234567\" defer></script></head>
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
<h4>Graphs</h4>
<figure data-chart=\"start\"></figure>
<figure data-chart=\"size\">an old graph</figure>
<figure data-chart=\"right\"></figure>
<figure data-chart=\"price\"></figure>
<figure data-chart=\"other\"></figure>
<figure>
  <figcaption><h4>Counts</h4></figcaption>
  <ul class=\"bars\">
    <li class=\"ours\"><span class=\"name\">Lunite</span> <i style=\"--of:1.000\"></i> <span class=\"value\">9×</span></li>
  </ul>
</figure>
<table><thead><tr><th scope=\"col\">Figure</th><th scope=\"col\">Lunite</th><th scope=\"col\">A &amp; B</th><th scope=\"col\">C</th><th scope=\"col\">D</th></tr></thead>
<tbody>
<tr data-row=\"start\"><th scope=\"row\">Start, stop, ms</th><td>1,020.5</td><td>—</td><td></td><td>510.25</td></tr>
<tr data-row=\"size\"><th scope=\"row\">Size &lt; 9</th><td>2</td><td>3</td><td>3</td><td>—</td></tr>
<tr data-row=\"right\" data-best=\"most\" data-planned=\"9\"><th scope=\"row\">Right, %</th><td>10</td><td>5</td><td>20</td><td>20</td></tr>
<tr data-row=\"price\" data-planned=\"1.5\"><th scope=\"row\">Price, ×</th><td>2.0</td><td>1.0</td><td>—</td><td>0.5</td></tr>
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
    let dir = workspace("small", SMALL);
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

#### Graphs

#### Counts

- Lunite: 9×

| Figure | Lunite | A & B | C | D |
| :- | :- | :- | :- | :- |
| Start, stop, ms | 1,020.5 | — |  | 510.25 |
| Size < 9 | 2 | 3 | 3 | — |
| Right, % | 10 | 5 | 20 | 20 |
| Price, × | 2.0 | 1.0 | — | 0.5 |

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
fn draws_each_graph_from_the_row_that_it_names() {
    let dir = workspace("graphs", SMALL);
    assert_eq!(String::from_utf8_lossy(&site(&dir).stderr), "");
    let page = fs::read_to_string(dir.join("site/index.html")).expect("the task wrote it");
    let (_, graphs) = page
        .split_once("<h4>Graphs</h4>\n")
        .expect("the page has graphs");
    let (graphs, _) = graphs
        .split_once("<figure>")
        .expect("another figure follows");
    // The best bar comes first, which is the shortest one unless the row says that it is the
    // longest, and two of the same length keep the table's order. A language with a dash or nothing
    // in its cell has no bar.
    assert_eq!(
        graphs,
        "\
<figure data-chart=\"start\">
<figcaption><h4>Start, stop</h4></figcaption>
<ul class=\"bars\">
<li><span class=\"name\">D</span> <i style=\"--of:0.500\"></i> <span class=\"value\">510.25 ms</span></li>
<li class=\"ours\"><span class=\"name\">Lunite</span> <i style=\"--of:1.000\"></i> <span class=\"value\">1,020.5 ms</span></li>
</ul>
</figure>
<figure data-chart=\"size\">
<figcaption><h4>Size &lt; 9</h4></figcaption>
<ul class=\"bars\">
<li class=\"ours\"><span class=\"name\">Lunite</span> <i style=\"--of:0.667\"></i> <span class=\"value\">2</span></li>
<li><span class=\"name\">A &amp; B</span> <i style=\"--of:1.000\"></i> <span class=\"value\">3</span></li>
<li><span class=\"name\">C</span> <i style=\"--of:1.000\"></i> <span class=\"value\">3</span></li>
</ul>
</figure>
<figure data-chart=\"right\">
<figcaption><h4>Right</h4></figcaption>
<ul class=\"bars\">
<li><span class=\"name\">C</span> <i style=\"--of:1.000\"></i> <span class=\"value\">20%</span></li>
<li><span class=\"name\">D</span> <i style=\"--of:1.000\"></i> <span class=\"value\">20%</span></li>
<li class=\"ours\"><span class=\"name\">Lunite</span> <i style=\"--of:0.500\"></i> <span class=\"value\">10%</span></li>
<li class=\"planned\"><span class=\"name\">Lunite, planned</span> <i style=\"--of:0.450\"></i> <span class=\"value\">9%</span></li>
<li><span class=\"name\">A &amp; B</span> <i style=\"--of:0.250\"></i> <span class=\"value\">5%</span></li>
</ul>
</figure>
<figure data-chart=\"price\">
<figcaption><h4>Price</h4></figcaption>
<ul class=\"bars\">
<li><span class=\"name\">D</span> <i style=\"--of:0.250\"></i> <span class=\"value\">0.5×</span></li>
<li><span class=\"name\">A &amp; B</span> <i style=\"--of:0.500\"></i> <span class=\"value\">1.0×</span></li>
<li class=\"planned\"><span class=\"name\">Lunite, planned</span> <i style=\"--of:0.750\"></i> <span class=\"value\">1.5×</span></li>
<li class=\"ours\"><span class=\"name\">Lunite</span> <i style=\"--of:1.000\"></i> <span class=\"value\">2.0×</span></li>
</ul>
</figure>
<figure data-chart=\"other\">
<figcaption><h4></h4></figcaption>
<ul class=\"bars\">
</ul>
</figure>
"
    );
    // The rest of the page stays as it was.
    let rest = |page: &str| {
        let (_, rest) = page.split_once("<figure>").expect("the figure follows");
        rest.to_owned()
    };
    assert_eq!(rest(&page), rest(FRONT));
}

#[test]
fn names_the_version_of_each_file_that_a_page_loads() {
    let dir = workspace("versions", SMALL);
    let loaded = |path: &str| -> Vec<String> {
        let page = fs::read_to_string(dir.join(path)).expect("the task wrote it");
        let addresses = page.split("=\"").filter_map(|rest| rest.split_once('"'));
        addresses
            .map(|(address, _)| address.to_owned())
            .filter(|address| address.contains(".css") || address.contains(".js"))
            .collect()
    };
    assert_eq!(String::from_utf8_lossy(&site(&dir).stderr), "");
    let [style, script, live] = ["e40c292c", "811c9dc5", "bf9cf968"];
    assert_eq!(
        loaded("site/index.html"),
        [
            format!("style.css?v={style}"),
            format!("site.js?v={script}"),
            format!("live.js?v={live}")
        ]
    );
    for (path, root) in [
        ("site/faq/index.html", "../"),
        ("site/primer/index.html", "../"),
        ("site/404.html", "/"),
    ] {
        let expected = [
            format!("{root}style.css?v={style}"),
            format!("{root}site.js?v={script}"),
        ];
        assert_eq!(loaded(path), expected, "{path}");
    }

    // A file that changes gets another address on every page.
    fs::write(dir.join("site/style.css"), "b").expect("the style sheet can be written");
    assert_eq!(String::from_utf8_lossy(&site(&dir).stderr), "");
    for path in ["site/index.html", "site/faq/index.html", "site/404.html"] {
        assert!(loaded(path)[0].ends_with("style.css?v=e70c2de5"), "{path}");
        assert!(loaded(path)[1].ends_with("site.js?v=811c9dc5"), "{path}");
    }
}

#[test]
fn writes_pages_in_html_with_the_questions_as_structured_data() {
    let dir = workspace("pages", SMALL);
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
    assert!(missing.contains("<link rel=\"icon\" href=\"/logo.svg\""));
    assert!(!missing.contains("canonical") && !missing.contains("class=\"contents\""));
}

#[test]
fn a_missing_source_stops_the_task() {
    for missing in SOURCES {
        let dir = workspace("missing", SMALL);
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
    let dir = workspace("unsaved", SMALL);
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
    let dir = workspace("outside", SMALL);
    fs::write(dir.join("Cargo.toml"), "not TOML").expect("the manifest can be written");
    let output = site(&dir);
    assert_eq!(String::from_utf8_lossy(&output.stdout), "");
    assert_eq!(output.status.code(), Some(1));
}

/// A graph on the front page: its title, and each bar's name, length, and number, as the page writes
/// them.
struct Graph {
    /// The row of the table that it shows.
    row: String,
    title: String,
    bars: Vec<[String; 3]>,
}

/// The graphs on the front page.
fn graphs() -> Vec<Graph> {
    let page = committed("site/index.html");
    let figures = between(&page, "<main>", "</main>").split("<figure");
    let figures = figures.skip(1);
    figures
        .map(|figure| Graph {
            row: between(figure, " data-chart=\"", "\">").to_owned(),
            title: between(figure, "<h4>", "</h4>").to_owned(),
            bars: between(figure, "<ul class=\"bars\">", "</ul>")
                .split("<li")
                .skip(1)
                .map(|bar| {
                    [
                        between(bar, "<span class=\"name\">", "</span>"),
                        between(bar, "<i style=\"--of:", "\"></i>"),
                        between(bar, "<span class=\"value\">", "</span>"),
                    ]
                    .map(str::to_owned)
                })
                .collect(),
        })
        .collect()
}

#[test]
fn every_row_of_the_table_has_one_graph_and_compares_languages() {
    let page = committed("site/index.html");
    let names = |start: &str| -> Vec<String> {
        let parts = page.split(start).skip(1);
        let mut names: Vec<String> = parts
            .filter_map(|part| part.split_once('"'))
            .map(|(name, _)| name.to_owned())
            .collect();
        names.sort();
        names
    };
    let mut rows = names("<tr data-row=\"");
    rows.retain(|name| name != "version");
    assert_eq!(names("<figure data-chart=\""), rows);
    // What a language adds to a project, in five rows, and the 15 programs, with the start, the
    // average time, two of memory, four of embedding, and the tokens. The last four come from the
    // test on AI models.
    assert_eq!(rows.len(), 5 + 15 + 9 + 4);

    let graphs = graphs();
    assert_eq!(graphs.len(), rows.len());
    for Graph { title, bars, .. } in graphs {
        // The syntax that is still to come has a bar only in the graphs of that test.
        let mut languages: Vec<&str> = bars.iter().map(|[name, ..]| name.as_str()).collect();
        languages.retain(|name| *name != "Lunite, planned");
        languages.sort_unstable();
        assert_eq!(languages, ["Lunite", "Monty", "Rhai", "mlua"], "{title}");
    }
}

#[test]
fn every_bar_is_as_long_as_its_number_says_and_the_best_comes_first() {
    let page = committed("site/index.html");
    // The number that a text such as "1,020.5 ms" starts with.
    let number = |text: &str| -> f64 {
        let digits = text.replace(',', "");
        let end = digits.find(|c: char| !c.is_ascii_digit() && c != '.');
        let digits = &digits[..end.unwrap_or(digits.len())];
        digits.parse().expect("the text starts with a number")
    };
    let mut longest_first = Vec::new();
    for Graph { row, title, bars } in graphs() {
        let mut bars: Vec<(f64, f64)> = bars
            .iter()
            .map(|[_, of, value]| (number(of), number(value)))
            .collect();
        // The least is best, unless the row says otherwise.
        if page.contains(&format!("<tr data-row=\"{row}\" data-best=\"most\"")) {
            bars.reverse();
            longest_first.push(row);
        }
        let most = bars.last().expect("the graph has bars").1;
        assert!(bars.is_sorted_by(|a, b| a.1 <= b.1), "{title}: {bars:?}");
        for (of, number) in bars {
            assert!((of - number / most).abs() < 0.0006, "{title}: {number}");
        }
    }
    // How often AI models were right on the first try, and within five.
    assert_eq!(longest_first, ["first", "five"]);
}

#[test]
fn the_graphs_of_the_test_on_ai_models_show_its_results() {
    let results = committed("experiments/tasks/README.md");
    let right = between(&results, "\n## How often the models were right\n", "\n## ");
    let forms = between(&results, "\n### The forms\n", "\n### ");
    // What each graph shows, and where its numbers are: the part of the page, and the cell of the
    // line for each language, with the unit that the graph adds.
    let sources = [
        ("first", right, 1, ""),
        ("five", right, 3, ""),
        ("solutions", forms, 3, ""),
        ("price", right, 6, "×"),
    ];
    // mlua runs Lua 5.5, whose results stand for it.
    let names = [
        ("Lunite", "Today's syntax"),
        ("Lunite, planned", "Dense"),
        ("Monty", "Monty"),
        ("Rhai", "Rhai"),
        ("mlua", "Lua 5.5"),
    ];
    let graphs = graphs();
    for (row, part, column, unit) in sources {
        let shown: BTreeMap<&str, String> = graphs
            .iter()
            .filter(|graph| graph.row == row)
            .flat_map(|graph| &graph.bars)
            .map(|[name, _, number]| (name.as_str(), number.clone()))
            .collect();
        let expected: BTreeMap<&str, String> = names
            .iter()
            .map(|(name, form)| {
                let start = format!("| {form} |");
                let line = part.lines().find(|line| line.starts_with(&start));
                let line = line.unwrap_or_else(|| panic!("no {form} for {row}"));
                let cell = line.split('|').nth(column + 1).expect("the line has cells");
                (*name, format!("{}{unit}", cell.trim()))
            })
            .collect();
        assert_eq!(shown, expected, "{row}");
    }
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
    // The version of a file that a page loads isn't a part of its name.
    let (link, _) = link.split_once("?v=").unwrap_or((link, ""));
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
