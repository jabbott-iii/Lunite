//! Checks that the Agent Skill in `skills/lunite/`, which teaches coding agents to write Lunite,
//! is true and can be installed: its examples run and give the text after them, each habit in its
//! tables does what the page says, its library page lists exactly the functions that a script can
//! call, its links lead somewhere, and its front matter follows the Agent Skills format
//! (<https://agentskills.io/specification>). The Rust example of its embedding page is a doc test
//! of the `lunite` crate.

mod markdown;

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use lunite_json::{Json, Limits, parse};
use markdown::{assert_fits_a_terminal, blocks};

/// The page an agent reads first.
const SKILL: &str = include_str!("../../../skills/lunite/SKILL.md");

/// The page that lists the library.
const LIBRARY: &str = include_str!("../../../skills/lunite/references/library.md");

/// The page on Rust programs that run Lunite.
const EMBEDDING: &str = include_str!("../../../skills/lunite/references/embedding.md");

/// The file that Claude Code installs the skill from.
const MARKETPLACE: &str = include_str!("../../../.claude-plugin/marketplace.json");

/// The repository's folder.
fn repository() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// An empty folder for the scripts of the test `name`.
fn folder(name: &str) -> PathBuf {
    let folder = Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join("skill")
        .join(name);
    if folder.exists() {
        fs::remove_dir_all(&folder).expect("the folder of an earlier run can be removed");
    }
    fs::create_dir_all(&folder).expect("the test's folder can be made");
    folder
}

/// Runs `script` as `main.lit` in `folder` with `flags`. Returns what it wrote, standard output and
/// then standard error, and whether it succeeded.
fn run(folder: &Path, flags: &[&str], script: &str) -> (String, bool) {
    fs::write(folder.join("main.lit"), script).expect("the script can be written");
    let output = Command::new(env!("CARGO_BIN_EXE_lunite"))
        .arg("run")
        .args(flags)
        .arg("main.lit")
        .current_dir(folder)
        .env_remove("LUNITE_INIT")
        .stdin(Stdio::null())
        .output()
        .expect("the program runs");
    let written = [output.stdout, output.stderr].concat();
    let written = String::from_utf8(written).expect("the output is UTF-8");
    (written, output.status.success())
}

/// The part of the page `page` under the heading `heading`, to the next heading of its level.
fn section(page: &'static str, heading: &str) -> &'static str {
    let (_, rest) = page
        .split_once(&format!("\n## {heading}\n"))
        .unwrap_or_else(|| panic!("the page has no section {heading}"));
    rest.split_once("\n## ")
        .map_or(rest, |(section, _)| section)
}

/// The code between backticks in `text`, which holds no fenced block.
fn code(text: &str) -> Vec<&str> {
    text.split('`').skip(1).step_by(2).collect()
}

/// The code in each row of the table in `text`, whose every cell is code. The rows start after the
/// header's rule.
fn rows(text: &str) -> Vec<Vec<&str>> {
    text.lines()
        .filter(|line| line.starts_with("| `"))
        .map(code)
        .collect()
}

/// The skill's front matter, as pairs of a key and its value without quotes.
fn front_matter() -> Vec<(&'static str, &'static str)> {
    let (front, _) = SKILL
        .strip_prefix("---\n")
        .and_then(|rest| rest.split_once("\n---\n"))
        .expect("the page starts with front matter");
    front
        .lines()
        .map(|line| {
            let (key, value) = line
                .split_once(": ")
                .expect("each line is a key and a value");
            let quoted = value.strip_prefix('"').and_then(|v| v.strip_suffix('"'));
            // An unquoted value with a colon or a `#` in it would read as something else.
            assert!(
                quoted.is_some() || !value.contains([':', '#', '"']),
                "{line}"
            );
            (key, quoted.unwrap_or(value))
        })
        .collect()
}

#[test]
fn front_matter_follows_the_agent_skills_format() {
    let front = front_matter();
    let keys: Vec<&str> = front.iter().map(|(key, _)| *key).collect();
    assert_eq!(keys, ["name", "description", "license", "compatibility"]);
    let values: Vec<&str> = front.iter().map(|(_, value)| *value).collect();
    // The name must be that of the skill's folder.
    assert_eq!([values[0], values[2]], ["lunite", "MIT"]);
    assert!(values[1].len() <= 1_024, "{} bytes", values[1].len());
    assert!(values[3].len() <= 500, "{} bytes", values[3].len());
    for value in values {
        assert!(!value.contains(['"', '\\', '<', '>']), "{value}");
    }
}

#[test]
fn an_agent_reads_at_most_8_kb_to_start_and_10_kb_for_another_page() {
    assert!(SKILL.len() <= 8_000, "{} bytes", SKILL.len());
    for page in [LIBRARY, EMBEDDING] {
        assert!(page.len() <= 10_000, "{} bytes", page.len());
        assert_fits_a_terminal(page);
    }
}

#[test]
fn each_example_gives_exactly_the_text_after_it() {
    let folder = folder("examples");
    for page in [SKILL, LIBRARY] {
        let blocks = blocks(page);
        let mut examples = 0;
        for pair in blocks.windows(2).filter(|pair| pair[0].tag == "lua") {
            assert_eq!(pair[1].tag, "text", "{:?}", pair[0]);
            let (written, succeeded) = run(&folder, &[], &pair[0].text);
            assert_eq!(written, pair[1].text, "{}", pair[0].text);
            assert!(succeeded, "{}", pair[0].text);
            examples += 1;
        }
        assert_eq!(examples, 1);
    }
}

#[test]
fn each_habit_that_runs_without_an_error_gives_what_the_table_says() {
    let folder = folder("silent");
    let section = section(SKILL, "Runs without an error, and does something else");
    let start = "With `s = \"moon\"`, `t = {10, 20, 30}`, and `n = 0`:";
    assert!(section.contains(start), "{section}");
    let rows = rows(section);
    assert!(rows.len() >= 10, "{} rows", rows.len());
    for row in rows {
        let [habit, habit_gives, lunite, lunite_gives] = row[..] else {
            panic!("a row has other than four cells of code: {row:?}");
        };
        assert_ne!(habit_gives, lunite_gives, "{row:?}");
        for (code, gives) in [(habit, habit_gives), (lunite, lunite_gives)] {
            let script = format!(
                "s, t, n = \"moon\", {{10, 20, 30}}, 0\nlocal value = {code}\nprint(f\"{{value!r}}\")\n"
            );
            let result = run(&folder, &["--sandbox"], &script);
            assert_eq!(result, (format!("{gives}\n"), true), "{code}");
        }
    }
}

#[test]
fn each_habit_that_stops_with_an_error_does_and_its_replacement_runs() {
    let folder = folder("errors");
    let section = section(SKILL, "Stops with an error");
    assert!(section.contains("and `xs = [\"a\", \"b\"]`:"), "{section}");
    let rows = rows(section);
    assert!(rows.len() >= 10, "{} rows", rows.len());
    for row in rows {
        let [habit, lunite] = row[..] else {
            panic!("a row has other than two cells of code: {row:?}");
        };
        for (code, runs) in [(habit, false), (lunite, true)] {
            let script =
                format!("s, t, n, xs = \"moon\", {{10, 20, 30}}, 0, [\"a\", \"b\"]\n{code}\n");
            let (written, succeeded) = run(&folder, &["--sandbox"], &script);
            assert_eq!(succeeded, runs, "{code}: {written}");
        }
    }
}

/// Every name in the globals and in their tables, and each method of a file, one on each line. The
/// functions that a script reaches through `package` and `debug` aren't listed, because the page
/// says that they are as in Lua 5.5.
const NAMES: &str = r#"
for name, value in pairs(_G) do
  if type(value) != "table" or name in ("_G", "arg") then
    print(name)
  elseif name != "package" and name != "debug" then
    for key in pairs(value) do print(f"{name}.{key}") end
  end
end
if io then
  for name in pairs(getmetatable(io.stdout).__index) do print(f"f:{name}") end
end
"#;

/// The names that a script sees when it runs with `flags`.
fn names(folder: &Path, flags: &[&str]) -> BTreeSet<String> {
    let (written, succeeded) = run(folder, flags, NAMES);
    assert!(succeeded, "{written}");
    written.lines().map(str::to_owned).collect()
}

#[test]
fn the_library_page_lists_exactly_the_functions_a_script_can_call() {
    let folder = folder("library");
    let all = names(&folder, &[]);
    assert!(all.len() >= 100, "{all:?}");

    // The names in the lists of the page, whose code is a call such as `list.pop(xs, [i])`, or a
    // constant such as `math.pi`.
    let (lists, _) = LIBRARY
        .split_once("\n## Example\n")
        .expect("the page ends with an example");
    let (_, lists) = lists
        .split_once("\n## Base\n")
        .expect("the lists start with the base library");
    let listed: BTreeSet<String> = code(lists)
        .into_iter()
        .map(|code| code.split_once('(').map_or(code, |(name, _)| name))
        .map(str::to_owned)
        .collect();
    let missing: Vec<&String> = all.difference(&listed).collect();
    assert!(missing.is_empty(), "the page doesn't list {missing:?}");

    // The other way, each call of a library's function names one that exists.
    let libraries: BTreeSet<&str> = all
        .iter()
        .filter_map(|name| name.split_once(['.', ':']))
        .map(|(library, _)| library)
        .collect();
    let gone: Vec<&String> = listed
        .iter()
        .filter(|name| {
            name.split_once(['.', ':'])
                .is_some_and(|(library, _)| libraries.contains(library))
        })
        .filter(|name| !all.contains(*name))
        .collect();
    assert!(gone.is_empty(), "no script can call {gone:?}");
}

#[test]
fn the_library_page_says_what_a_sandboxed_script_goes_without() {
    let folder = folder("sandbox");
    let all = names(&folder, &[]);
    let sandboxed = names(&folder, &["--sandbox"]);
    let without: BTreeSet<&str> = all
        .difference(&sandboxed)
        .map(String::as_str)
        .filter(|name| !name.starts_with("io.") && !name.starts_with("f:"))
        .collect();
    let (os, others): (Vec<&str>, Vec<&str>) =
        without.iter().partition(|name| name.starts_with("os."));
    assert_eq!(others, ["dofile", "loadfile", "string.dump"]);
    assert!(!os.is_empty(), "{without:?}");
    let left: Vec<&String> = sandboxed
        .iter()
        .filter(|name| name.starts_with("os.") || name.starts_with("io."))
        .collect();
    assert_eq!(left, ["os.clock", "os.date", "os.difftime", "os.time"]);
    let says = "\
no `io`, `debug`, `package`, `dofile`, `loadfile`, or `string.dump`, and `os`
  has only `clock`, `date`, `difftime`, and `time`.";
    assert!(LIBRARY.contains(says), "{LIBRARY}");
}

#[test]
fn each_link_leads_to_a_file() {
    let raw = "https://raw.githubusercontent.com/jabbott-iii/Lunite/main/";
    let mut links = 0;
    for (page, folder) in [
        (SKILL, "skills/lunite"),
        (LIBRARY, "skills/lunite/references"),
        (EMBEDDING, "skills/lunite/references"),
    ] {
        for link in page.split("](").skip(1) {
            let (link, _) = link.split_once(')').expect("the link ends");
            let path = match link.strip_prefix(raw) {
                Some(path) => repository().join(path),
                None => repository().join(folder).join(link),
            };
            assert!(path.is_file(), "{link}");
            links += 1;
        }
    }
    assert!(links >= 4, "{links} links");
}

#[test]
fn the_marketplace_installs_the_skill_s_folder_and_nothing_else() {
    let marketplace =
        parse(MARKETPLACE.as_bytes(), &Limits::default()).expect("the file holds JSON");
    let text = |json: &Json, key: &str| json.get(key).and_then(Json::as_str).map(str::to_owned);
    assert_eq!(text(&marketplace, "name").as_deref(), Some("lunite"));
    let plugins = marketplace
        .get("plugins")
        .and_then(Json::as_array)
        .expect("the marketplace lists its plugins");
    let [plugin] = plugins else {
        panic!("the marketplace holds one plugin: {plugins:?}");
    };
    assert_eq!(text(plugin, "name").as_deref(), Some("lunite"));
    let source = text(plugin, "source").expect("the plugin has a folder");
    assert_eq!(source, "./skills/lunite");

    // Whoever installs it gets the whole folder, so it holds the skill's pages and no other file.
    let files = |folder: &str| {
        let mut files: Vec<String> = fs::read_dir(repository().join(folder))
            .expect("the folder can be read")
            .map(|entry| {
                let name = entry.expect("the entry can be read").file_name();
                name.into_string().expect("the name is UTF-8")
            })
            .collect();
        files.sort();
        files
    };
    assert_eq!(files("skills/lunite"), ["SKILL.md", "references"]);
    assert_eq!(
        files("skills/lunite/references"),
        ["embedding.md", "library.md"]
    );
}
