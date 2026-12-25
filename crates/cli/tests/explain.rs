//! Runs `lunite explain` the way a user would, and checks that each diagnostic code has a page and
//! that each page is true: the code it shows gives what it says, and the fixed code gives no error
//! (invariant 10 of `docs/specs/cli.md`).
//!
//! A page has two sections. "Code that gives it" holds the code, and what `lunite` reports for it
//! in a `text` block, and "Fixed code" holds the code without the mistake. For a `P` code, the code
//! is a script, in a `lua` block. For an `M` code, it is a script crate: a `toml` block is the part
//! of its `Cargo.toml` that matters, a `text` block of paths lists the files that do, and a `rust`
//! block is its `src/lib.rs`. [`script_crate`] adds the rest.

mod workspace;

use std::fs;
use std::path::Path;
use std::thread;

use workspace::{Workspace, native, patch};

/// The folder of the pages, in the crate.
const PAGES: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/pages/codes");

/// The page of one code, split into its parts.
#[derive(Debug)]
struct Page {
    code: String,
    text: String,
    /// The blocks of "Code that gives it".
    broken: Vec<Block>,
    /// The blocks of "Fixed code".
    fixed: Vec<Block>,
}

/// A fenced block of a page.
#[derive(Clone, Debug)]
struct Block {
    /// The tag after the fence, such as `lua`.
    tag: String,
    /// The lines between the fences, each with its line feed.
    text: String,
}

impl Block {
    /// Whether the block lists the files of a script crate, one path on each line.
    fn lists_files(&self) -> bool {
        self.tag == "text"
            && self
                .text
                .lines()
                .all(|line| line.starts_with("src/") || line == "…")
    }
}

/// The codes in the registry of the diagnostics spec, in its order, each with its name.
fn registry() -> Vec<(&'static str, &'static str)> {
    let spec = include_str!("../../../docs/specs/diagnostics.md");
    let (_, registry) = spec
        .split_once("\n### Registry\n")
        .expect("the spec holds the registry");
    registry
        .lines()
        .skip_while(|line| !line.starts_with('|'))
        .take_while(|line| line.starts_with('|'))
        .filter_map(|line| line.strip_prefix("| `")?.split_once("` | `"))
        .filter_map(|(code, rest)| Some((code, rest.split_once('`')?.0)))
        .collect()
}

/// The page of `code`, whose name in the registry is `name`, checked for its shape.
fn page(code: &str, name: &str) -> Page {
    let text = fs::read_to_string(Path::new(PAGES).join(format!("{code}.md")))
        .expect("the code has a page");
    let (start, rest) = text
        .split_once("\n## Code that gives it\n")
        .expect("the page shows code that gives the error");
    let (broken, fixed) = rest
        .split_once("\n## Fixed code\n")
        .expect("the page shows the fixed code");
    assert!(
        start.starts_with(&format!("# {code}: {name}\n\n")),
        "{start}"
    );
    assert_eq!(
        text.matches("\n## ").count(),
        2,
        "{code} has other headings"
    );
    Page {
        code: code.into(),
        broken: blocks(broken),
        fixed: blocks(fixed),
        text,
    }
}

/// The page of each code whose tool has `letter`, in the registry's order.
fn pages(letter: char) -> Vec<Page> {
    registry()
        .into_iter()
        .filter(|(code, _)| code.starts_with(letter))
        .map(|(code, name)| page(code, name))
        .collect()
}

/// The fenced blocks of `section`, in order.
fn blocks(section: &str) -> Vec<Block> {
    let mut blocks = Vec::new();
    let mut open: Option<Block> = None;
    for line in section.lines() {
        match (line.strip_prefix("```"), open.as_mut()) {
            (Some(tag), None) => {
                open = Some(Block {
                    tag: tag.into(),
                    text: String::new(),
                });
            }
            (Some(_), Some(_)) => blocks.extend(open.take()),
            (None, Some(block)) => block.text.extend([line, "\n"]),
            (None, None) => {}
        }
    }
    assert!(open.is_none(), "a block doesn't end: {section}");
    blocks
}

/// The text of the one block of `blocks` with `tag`.
fn only<'b>(blocks: &'b [Block], tag: &str) -> &'b str {
    let found: Vec<&Block> = blocks.iter().filter(|block| block.tag == tag).collect();
    assert_eq!(found.len(), 1, "{blocks:?}");
    &found[0].text
}

/// What the page says that `lunite` reports: the one `text` block of "Code that gives it" that
/// lists no files. Its first line has the page's code.
fn reported(page: &Page) -> &str {
    let blocks: Vec<&Block> = page
        .broken
        .iter()
        .filter(|block| block.tag == "text" && !block.lists_files())
        .collect();
    assert_eq!(blocks.len(), 1, "{}", page.text);
    let text = blocks[0].text.as_str();
    let first = text.lines().next().unwrap_or_default();
    let code = format!(": error[{}]: ", page.code);
    assert!(first.contains(&code), "{first}");
    text
}

#[test]
fn every_code_in_the_registry_has_a_page_and_every_page_a_code() {
    let mut codes: Vec<String> = registry()
        .into_iter()
        .map(|(code, _)| format!("{code}.md"))
        .collect();
    codes.sort();
    let mut files: Vec<String> = fs::read_dir(PAGES)
        .expect("the folder can be read")
        .map(|entry| entry.expect("the entry can be read").file_name())
        .map(|name| name.into_string().expect("the name is UTF-8"))
        .collect();
    files.sort();
    assert_eq!(files, codes);
    // A registry read wrongly would be short, or empty.
    assert_eq!(codes.first().map(String::as_str), Some("M0001.md"));
    assert_eq!(codes.last().map(String::as_str), Some("P0028.md"));
}

#[test]
fn prints_the_page_of_each_code_outside_the_repository() {
    // The workspace is an empty folder outside this repository.
    let workspace = Workspace::new("explain");
    for page in pages('P').into_iter().chain(pages('M')) {
        for code in [page.code.clone(), page.code.to_ascii_lowercase()] {
            let ran = workspace.lunite("", &["explain", &code]);
            assert_eq!(ran.stderr, "", "{code}");
            assert_eq!(ran.printed(), page.text, "{code}");
        }
    }
}

#[test]
fn each_page_fits_a_terminal_and_says_which_command_reports_its_code() {
    for page in pages('P').into_iter().chain(pages('M')) {
        let command = if page.code.starts_with('P') {
            "parse"
        } else {
            "sync"
        };
        let output = format!(
            "\n`lunite {command}` reports:\n\n```text\n{}```\n",
            reported(&page)
        );
        assert!(page.text.contains(&output), "{}", page.text);

        let mut code = false;
        for line in page.text.lines() {
            assert_eq!(line, line.trim_end(), "{}", page.code);
            if line.starts_with("```") {
                code = !code;
            } else if !code {
                assert!(line.chars().count() <= 80, "{}: {line}", page.code);
            }
        }
    }
}

#[test]
fn each_script_that_a_page_shows_gives_the_errors_that_the_page_says() {
    let workspace = Workspace::new("explain-broken");
    for page in pages('P') {
        workspace.write("main.lit", only(&page.broken, "lua"));
        let errors = workspace.lunite("", &["parse", "main.lit"]).refused(1);
        assert_eq!(errors, reported(&page), "{}", page.code);
    }
}

#[test]
fn each_fixed_script_gives_no_error_and_runs() {
    let workspace = Workspace::new("explain-fixed");
    for page in pages('P') {
        workspace.write("main.lit", only(&page.fixed, "lua"));
        for command in ["parse", "run"] {
            let ran = workspace.lunite("", &[command, "main.lit"]);
            assert_eq!(ran.stderr, "", "{}", page.code);
            ran.printed();
        }
    }
}

/// The paths that `block` lists. A `…` within a path stands for a name of 100 letters, and one on a
/// line of its own for the paths whose numbers are between those of the lines around it.
fn paths(block: &str) -> Vec<String> {
    let lines: Vec<&str> = block.lines().collect();
    let mut paths = Vec::new();
    for (at, line) in lines.iter().enumerate() {
        if *line == "…" {
            let (name, before) = numbered(lines[at - 1]);
            let (_, after) = numbered(lines[at + 1]);
            paths.extend((before + 1..after).map(|number| format!("{name}{number}.lit")));
        } else {
            paths.push(line.replace('…', &"a".repeat(100)));
        }
    }
    paths
}

/// Splits a path such as `src/level1.lit` into `src/level` and 1.
fn numbered(path: &str) -> (&str, u32) {
    let path = path.strip_suffix(".lit").expect("the path is a module's");
    let name = path.trim_end_matches(|character: char| character.is_ascii_digit());
    let number = path[name.len()..].parse().expect("the path has a number");
    (name, number)
}

/// Writes the script crate that `blocks` shows, a part of `page`, in the folder `page` of a
/// workspace of its own, with the crates it depends on beside it.
///
/// The page shows only what matters, so this adds what it leaves out: each table that every script
/// crate needs, after those of the page, so that the line numbers stay the page's; and, when the
/// page lists no files, a library and the module `init`. The fixed `Cargo.toml` of a page that
/// lists files goes with the same files.
fn script_crate(page: &Page, blocks: &[Block], name: &str) -> Workspace {
    let workspace = Workspace::new(name);
    let toml = blocks.iter().find(|block| block.tag == "toml");
    let mut toml = toml.map_or_else(String::new, |block| block.text.clone());

    if toml.contains("lunite-package = \"1.0.0\"") {
        // No crate of Lunite has this version yet, so an empty one stands in for it.
        workspace.write(
            "newer/Cargo.toml",
            "[package]\nname = \"lunite-package\"\nversion = \"1.0.0\"\nedition = \"2024\"\n",
        );
        workspace.write("newer/src/lib.rs", "");
        let newer = workspace.path("newer").display().to_string();
        let config = workspace.read(".cargo/config.toml").replace(
            &patch(),
            &format!("[patch.crates-io]\nlunite-package = {{ path = '{newer}' }}\n"),
        );
        workspace.write(".cargo/config.toml", &config);
    }

    let mut tables = vec![
        (
            "[package]",
            "name = \"game\"\nversion = \"0.1.0\"\nedition = \"2024\"\n".to_owned(),
        ),
        ("[package.metadata.lunite]", "exports = []\n".to_owned()),
    ];
    if page.code == "M0005" && !toml.contains("lunite-package =") {
        // Cargo would warn that nothing uses the patch.
        let config = workspace.read(".cargo/config.toml").replace(&patch(), "");
        workspace.write(".cargo/config.toml", &config);
    } else if !toml.contains("lunite-package =") {
        let version = format!("version = \"{}\"\n", env!("CARGO_PKG_VERSION"));
        tables.push(("[dependencies.lunite-package]", version));
    }
    for (table, keys) in tables {
        if !toml.lines().any(|line| line == table) {
            toml.push_str(&format!("\n{table}\n{keys}"));
        }
    }
    workspace.write("page/Cargo.toml", toml.trim_start());

    let files = [blocks, &page.broken]
        .into_iter()
        .flatten()
        .find(|block| block.lists_files());
    let files = files.map_or("src/init.lit\nsrc/lib.rs\n", |block| &block.text);
    let library = blocks.iter().find(|block| block.tag == "rust");
    for path in paths(files) {
        let text = match path.as_str() {
            "src/lib.rs" => library.map_or("", |block| &block.text),
            "src/main.rs" => "fn main() {}\n",
            _ => "",
        };
        workspace.write(&format!("page/{path}"), text);
    }

    for dependency in toml.split("path = \"../").skip(1) {
        let (name, _) = dependency.split_once('"').expect("the path ends");
        workspace.add_crate(name, name, "[]", "");
    }
    if page.code == "M0014" {
        workspace.add_crate("game", "game", "[]", "");
        workspace.write(
            "Cargo.toml",
            "[workspace]\nmembers = [\"game\", \"page\"]\nresolver = \"3\"\n",
        );
    }

    // Otherwise, `lunite sync` would show that Cargo writes the lock file.
    workspace.cargo("page", &["generate-lockfile"]).printed();
    workspace
}

/// Runs `check` on the page of each `M` code, on several pages at once, because most of the time
/// goes to waiting for Cargo.
fn check_script_crates(check: impl Fn(&Page) + Sync) {
    let pages = pages('M');
    thread::scope(|scope| {
        for pages in pages.chunks(5) {
            scope.spawn(|| pages.iter().for_each(&check));
        }
    });
}

#[test]
fn each_script_crate_that_a_page_shows_gives_the_error_that_the_page_says() {
    check_script_crates(|page| {
        // A unit test in `src/explain.rs` covers M0018, whose crate would need 10,000 others.
        if page.code != "M0018" {
            let name = format!("explain-broken-{}", page.code);
            let workspace = script_crate(page, &page.broken, &name);
            let errors = workspace.lunite("page", &["sync"]).refused(1);
            assert_eq!(errors, reported(page), "{}", page.code);
        }
    });
}

#[test]
fn each_fixed_script_crate_gives_no_error() {
    let wrote = format!("wrote '{}'\n", native("src/scripts.rs"));
    check_script_crates(|page| {
        let name = format!("explain-fixed-{}", page.code);
        let workspace = script_crate(page, &page.fixed, &name);
        let ran = workspace.lunite("page", &["sync"]);
        assert_eq!(ran.stderr, "", "{}", page.code);
        assert_eq!(ran.printed(), wrote, "{}", page.code);
        if page.fixed.iter().any(|block| block.tag == "rust") {
            workspace.cargo("page", &["check"]).printed();
        }
    });
}
