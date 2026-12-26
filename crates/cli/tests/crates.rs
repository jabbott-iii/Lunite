//! Runs `lunite new`, `init`, `sync`, and `run` on script crates the way a user would, and checks
//! what each prints, the files it writes, and the status it exits with. Some tests also build the
//! crates with Cargo, as a host that depends on them does.

mod workspace;

#[path = "workspace/describe.rs"]
mod describe;

use std::fs;
use std::io;
use std::path::Path;
use std::process::Command;

use lunite_json::{Json, write};
use lunite_package::{Files, Limits, ModuleGraph};

use workspace::{Ran, Workspace, native};

/// The lines that expose a crate's modules, which `lunite init` asks for in a library that lacks
/// them.
const EXPOSE: &str = "mod scripts;\n\npub use scripts::PACKAGE;\n";

/// A workspace with the crate `game` that `lunite new` creates.
fn new_game(name: &str) -> Workspace {
    let workspace = Workspace::new(name);
    let created = workspace.lunite("", &["new", "game"]).printed();
    assert_eq!(
        created,
        "created the script crate `game`; `lunite run` in 'game' runs its program\n"
    );
    workspace
}

#[test]
fn a_new_crate_runs_and_compiles() {
    let workspace = new_game("new");
    let mut files: Vec<String> = fs::read_dir(workspace.path("game/src"))
        .expect("the crate has sources")
        .map(|entry| {
            let name = entry.expect("the folder can be read").file_name();
            name.into_string().expect("the name is UTF-8")
        })
        .collect();
    files.sort_unstable();
    assert_eq!(files, ["init.lit", "lib.rs", "main.lit", "scripts.rs"]);

    let greeting = workspace.lunite("game", &["run"]).printed();
    assert_eq!(greeting, "Hello, world!\n");
    let sandboxed = workspace.lunite("game", &["run", "--sandbox"]).printed();
    assert_eq!(sandboxed, "Hello, world!\n");
    // The new crate's `src/scripts.rs` is what `lunite sync` writes once Cargo lists the crate.
    let locked = workspace.lunite("game", &["sync", "--locked"]).printed();
    let path = native("src/scripts.rs");
    assert_eq!(locked, format!("'{path}' is up to date\n"));

    workspace.cargo("game", &["build", "--locked"]).printed();
    workspace.cargo("game", &["fmt", "--check"]).printed();
}

#[test]
fn a_new_module_reaches_the_scripts_file_when_the_crate_next_runs() {
    let workspace = new_game("new-module");
    workspace.lunite("game", &["run"]).printed();
    let before = workspace.read("game/src/scripts.rs");
    let lock = workspace.read("game/Cargo.lock");
    // The line that lists this module is longer than `rustfmt` keeps one.
    let long = "a_module_whose_name_is_so_long_that_its_line_does_not_fit";
    workspace.write(&format!("game/src/{long}.lit"), "return 'found'\n");
    workspace.write(
        "game/src/main.lit",
        &format!("print((require('game.{long}')))\n"),
    );

    for command in ["run", "sync"] {
        let refused = workspace.lunite("game", &[command, "--locked"]).refused(1);
        assert_eq!(
            refused,
            format!(
                "\
lunite: '{}' is out of date, and `--locked` keeps it from changing
  = hint: run `lunite sync` and commit the file
",
                native("src/scripts.rs")
            )
        );
        assert_eq!(workspace.read("game/src/scripts.rs"), before);
    }

    assert_eq!(workspace.lunite("game", &["run"]).printed(), "found\n");
    let line = format!("Module::private(\"{long}\", include_bytes!(\"{long}.lit\")),");
    let after = workspace.read("game/src/scripts.rs");
    assert!(after.contains(&line), "{after}");
    let locked = workspace.lunite("game", &["run", "--locked"]).printed();
    assert_eq!(locked, "found\n");
    assert_eq!(workspace.read("game/Cargo.lock"), lock);
    workspace.cargo("game", &["build", "--locked"]).printed();
    workspace.cargo("game", &["fmt", "--check"]).printed();

    fs::remove_file(workspace.path(&format!("game/src/{long}.lit"))).expect("it is removed");
    let synced = workspace.lunite("game", &["sync"]).printed();
    assert_eq!(synced, format!("wrote '{}'\n", native("src/scripts.rs")));
    assert_eq!(workspace.read("game/src/scripts.rs"), before);
}

#[test]
fn locked_keeps_the_lock_file_and_offline_keeps_cargo_off_the_network() {
    let workspace = new_game("locked");
    workspace.lunite("game", &["run"]).printed();
    workspace.add_crate("text", "text", "[]", "");
    workspace.write("text/src/init.lit", "return 'text'\n");
    let scripts = workspace.read("game/src/scripts.rs");
    let lock = workspace.read("game/Cargo.lock");
    let manifest = workspace.read("game/Cargo.toml");
    let with_text = format!("{manifest}text = {{ path = \"../text\" }}\n");
    workspace.write("game/Cargo.toml", &with_text);
    for command in ["run", "sync"] {
        // Cargo says why it failed, and `lunite` adds nothing.
        let refused = workspace.lunite("game", &[command, "--locked"]).refused(1);
        assert!(refused.starts_with("error: "), "{refused}");
        assert!(refused.contains("--locked"), "{refused}");
        assert!(!refused.contains("lunite: "), "{refused}");
        assert_eq!(workspace.read("game/Cargo.lock"), lock);
        assert_eq!(workspace.read("game/src/scripts.rs"), scripts);
    }
    workspace.lunite("game", &["sync"]).printed();
    assert_ne!(workspace.read("game/Cargo.lock"), lock);
    assert!(workspace.read("game/src/scripts.rs").contains("text"));

    // From here on, only the option keeps Cargo off the network. The crate that is missing would
    // come from a folder, so a mistake here reaches no other machine for it.
    workspace.write(".cargo/config.toml", &workspace::patch());
    let offline = workspace.lunite("game", &["run", "--offline"]).printed();
    assert_eq!(offline, "Hello, world!\n");
    let missing = "missing = { git = \"file:///lunite/no-such-folder\" }\n";
    workspace.write("game/Cargo.toml", &format!("{manifest}{missing}"));
    for command in ["run", "sync"] {
        let refused = workspace.lunite("game", &[command, "--offline"]).refused(1);
        assert!(refused.contains("--offline"), "{refused}");
    }
}

/// Makes the folder `folder` of `workspace` a Git repository with one commit, which holds every
/// file there, and returns the repository's URL. Git reads no settings but the workspace's.
fn commit(workspace: &Workspace, folder: &str) -> String {
    workspace.write(
        "gitconfig",
        "[user]\nname = Test\nemail = test@example.com\n",
    );
    for args in [
        &["init", "--quiet"][..],
        &["add", "."],
        &["commit", "--quiet", "--message", "Add the crates"],
    ] {
        let mut git = Command::new("git");
        git.args(args)
            .current_dir(workspace.path(folder))
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_CONFIG_GLOBAL", workspace.path("gitconfig"));
        // Git sets these for the hooks it runs. Tests that a hook runs would change its repository.
        for variable in ["GIT_DIR", "GIT_WORK_TREE", "GIT_INDEX_FILE"] {
            git.env_remove(variable);
        }
        Ran::of(&mut git).printed();
    }
    let path = workspace.path(folder).display().to_string();
    format!(
        "file:///{}",
        path.replace('\\', "/").trim_start_matches('/')
    )
}

#[test]
fn a_project_with_vendored_crates_runs_and_compiles_with_nothing_fetched() {
    let workspace = Workspace::new("vendored");
    // `cargo vendor` copies no crate that a path leads to, so these two come from a repository.
    let words = "words = { path = \"../words\" }\n";
    workspace.add_crate("library/text", "text", "[\"split\"]", words);
    workspace.write("library/text/src/init.lit", "return require('words')\n");
    workspace.write(
        "library/text/src/split.lit",
        "return require('text.lexer')\n",
    );
    workspace.write("library/text/src/lexer.lit", "return 'lexer'\n");
    workspace.add_crate("library/words", "words", "[]", "");
    workspace.write("library/words/src/init.lit", "return 'words'\n");
    for library in ["library/text", "library/words"] {
        workspace.lunite(library, &["sync"]).printed();
    }
    let url = commit(&workspace, "library");
    let text = format!("text = {{ git = \"{url}\" }}\n");
    workspace.add_crate("game", "game", "[]", &text);
    workspace.write(
        "game/src/main.lit",
        "\
print((require('text')), (require('text.split')))
print(select(1, pcall(require, 'text.lexer')))
",
    );
    let printed = "words\tlexer\nmodule 'text.lexer' is private to crate 'text'\n";

    // Cargo clones the repository only when it isn't told to stay off the network. An empty folder
    // stands in for crates.io, so it reaches no other machine.
    workspace.write("nothing/README.md", "This folder holds no crate.\n");
    workspace.write(
        ".cargo/config.toml",
        &format!(
            "{}[source.crates-io]\nreplace-with = \"nothing\"\n\
             [source.nothing]\ndirectory = \"nothing\"\n",
            workspace::patch()
        ),
    );
    assert_eq!(workspace.lunite("game", &["run"]).printed(), printed);
    let vendor = ["vendor", "--locked", "--offline"];
    let settings = workspace.cargo("game", &vendor).printed();

    // The repository is gone, and Cargo's home folder is empty, as on a machine that has only the
    // project. Nothing else holds the crates.
    fs::rename(workspace.path("library"), workspace.path("moved")).expect("it can be moved");
    fs::rename(workspace.path("home"), workspace.path("old-home")).expect("it can be moved");
    fs::create_dir(workspace.path("home")).expect("the folder can be made");
    workspace.write(".cargo/config.toml", &workspace::patch());
    let refused = workspace.lunite("game", &["run", "--offline"]).refused(1);
    assert!(refused.contains(&url), "{refused}");

    // With the settings that `cargo vendor` prints, Cargo reads the copies in the project.
    workspace.write("game/.cargo/config.toml", &settings);
    for args in [&["run", "--offline"][..], &["run", "--offline", "--locked"]] {
        assert_eq!(workspace.lunite("game", args).printed(), printed);
    }
    let build = ["build", "--offline", "--locked"];
    workspace.cargo("game", &build).printed();
}

#[test]
fn the_script_crate_of_the_web_harness_lists_its_modules() {
    let workspace = Workspace::new("web-harness");
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../xtask/webtest/fixture");
    let mut sync = workspace.command("", &["sync", "--locked", "--offline"]);
    assert_eq!(
        Ran::of(sync.current_dir(folder)).printed(),
        format!("'{}' is up to date\n", native("src/scripts.rs"))
    );
}

#[test]
fn a_program_requires_what_its_crate_can() {
    let workspace = Workspace::new("program");
    workspace.add_crate(
        "game",
        "game",
        "[]",
        "words = { package = \"text\", path = \"../text\" }\n",
    );
    workspace.add_crate("text", "text", "[\"split\"]", "");
    workspace.write(
        "game/src/init.lit",
        "return { rules = require('game.rules') }\n",
    );
    workspace.write("game/src/rules.lit", "return require('words.split')\n");
    workspace.write("text/src/init.lit", "return 'text'\n");
    workspace.write("text/src/split.lit", "return require('text.lexer') + '!'\n");
    workspace.write("text/src/lexer.lit", "return 'lexer'\n");
    workspace.write(
        "game/src/main.lit",
        "\
print(require('game').rules, require('game.rules'), (require('words')))
for _, name in ipairs({'words.lexer', 'text', 'string', 'game.main'}) do
  print(select(1, pcall(require, name)))
end
",
    );
    assert_eq!(
        workspace.lunite("game", &["run"]).printed(),
        "\
lexer!\tlexer!\ttext
module 'words.lexer' is private to crate 'text'
module 'text' not found
module 'string' not found
module 'game.main' not found
"
    );
}

#[test]
fn a_program_runs_as_a_script_does() {
    let workspace = new_game("arguments");
    workspace.write(
        "game/src/main.lit",
        "print(arg[0], arg[-1], arg[-2], #arg, ..., game.greeting('you'))\nwarn('on')\n",
    );
    workspace.lunite("game", &["sync"]).printed();
    let ran = workspace.lunite("game", &["run", "-W", "-l", "game", "--locked"]);
    assert_eq!(ran.stderr, "Lua warning: on\n");
    let main = native("src/main.lit");
    assert_eq!(
        ran.printed(),
        format!("{main}\t--locked\tgame\t1\tnil\tHello, you!\n")
    );

    // From a folder inside the crate, the path is the one that leads there.
    workspace.write("game/src/main.lit", "print(arg[0])\n");
    workspace.write("game/notes/a.txt", "");
    let inside = workspace.lunite("game/src", &["run"]).printed();
    assert_eq!(inside, "main.lit\n");
    let beside = workspace.lunite("game/notes", &["run"]).printed();
    let path = workspace.path("game/src/main.lit");
    assert_eq!(beside, format!("{}\n", path.display()));

    // With `-e`, `run` runs that code alone, as outside a crate.
    let code = workspace
        .lunite("game", &["run", "-e", "print(1)"])
        .printed();
    assert_eq!(code, "1\n");
}

#[test]
fn a_program_takes_a_seed_and_limits() {
    let workspace = new_game("limits");
    workspace.write("game/src/main.lit", "print(math.random(0))\n");
    workspace.lunite("game", &["sync"]).printed();
    let seeded = || workspace.lunite("game", &["run", "--seed", "7"]).printed();
    assert_eq!(seeded(), seeded());

    workspace.write("game/src/main.lit", "while true do end\n");
    let stopped = workspace
        .lunite("game", &["run", "--instructions", "1000"])
        .refused(1);
    assert_eq!(
        stopped,
        "lunite: instruction limit of 1000 reached in one call (Limits::instructions)\n"
    );
}

#[test]
fn an_error_in_a_program_shows_its_line() {
    let workspace = new_game("errors");
    let main = native("src/main.lit");
    for (source, status, expected) in [
        (
            "local game = require('game')\ngame.greet()\n",
            1,
            format!(
                "\
lunite: {main}:2: attempt to call a nil value (field 'greet')
 --> {main}:2:1
2 | game.greet()
  | ^^^^^^^^^^
"
            ),
        ),
        (
            "if x\nprint(x)\n",
            1,
            format!(
                "\
lunite: {main}:2: 'then' expected near 'print'
 --> {main}:2:1
2 | print(x)
  | ^^^^^
"
            ),
        ),
        ("os.exit(7)\n", 7, String::new()),
    ] {
        workspace.write("game/src/main.lit", source);
        workspace.lunite("game", &["sync"]).printed();
        let ran = workspace.lunite("game", &["run"]).refused(status);
        assert_eq!(ran, expected);
    }
}

#[test]
fn an_error_in_a_program_is_an_object_in_the_json_format() {
    let workspace = new_game("json");
    let main = native("src/main.lit");
    // `write` escapes the backslashes that a path on Windows holds.
    let file = write(&Json::String(main.clone()));
    workspace.write(
        "game/src/main.lit",
        "local game = require('game')\ngame.greet()\n",
    );
    workspace.lunite("game", &["sync"]).printed();
    let ran = workspace
        .lunite("game", &["run", "--format", "json", "--seed", "7"])
        .refused(1);
    let chunk = file.trim_matches('"');
    assert_eq!(
        ran,
        format!(
            "{{\"type\":\"error\",\
             \"message\":\"{chunk}:2: attempt to call a nil value (field 'greet')\",\
             \"file\":{file},\"line\":2,\"column\":1,\"hint\":null,\
             \"traceback\":[{{\"chunk\":{file},\"line\":2,\"function\":\"main chunk\"}}],\
             \"seed\":\"7\"}}\n"
        )
    );
}

#[test]
fn a_crate_without_a_program_does_not_run() {
    let workspace = new_game("no-program");
    workspace.lunite("game", &["sync"]).printed();
    fs::remove_file(workspace.path("game/src/main.lit")).expect("it is removed");
    assert_eq!(
        workspace.lunite("game", &["run"]).refused(1),
        format!(
            "\
lunite: the script crate has no program, '{}'
  = hint: add the file, or run a script by its path
",
            native("src/main.lit")
        )
    );
    fs::create_dir(workspace.path("game/src/main.lit")).expect("the folder can be made");
    assert_eq!(
        workspace.lunite("game", &["run"]).refused(2),
        format!(
            "lunite: cannot read '{}': it isn't a regular file\n",
            native("src/main.lit")
        )
    );
}

#[test]
fn cargo_runs_only_for_a_script_crate() {
    let workspace = Workspace::new("no-cargo");
    workspace.write("Cargo.toml", "[workspace]\n");
    workspace.write("other/Cargo.toml", "[package]\nname = \"other\"\n");
    workspace.write("other/src/lib.rs", "");
    workspace.lunite("", &["new", "game"]).printed();
    let run = |folder: &str, command: &str| {
        let mut command = workspace.command(folder, &[command]);
        // The folder holds no `cargo`.
        command.env("PATH", workspace.path("home"));
        let output = command.output().expect("the binary runs");
        let errors = String::from_utf8(output.stderr).expect("the output is UTF-8");
        (output.status.code(), errors)
    };
    for folder in ["", "other", "other/src"] {
        let (status, errors) = run(folder, "run");
        assert_eq!(status, Some(2), "{errors}");
        assert!(
            errors.starts_with("lunite: no script to run\n\nusage: "),
            "{errors}"
        );
        let (status, errors) = run(folder, "sync");
        assert_eq!(status, Some(1), "{errors}");
        let start = "lunite: the current folder isn't in a script crate\n";
        assert!(errors.starts_with(start), "{errors}");
    }
    for command in ["run", "sync"] {
        let (status, errors) = run("game", command);
        assert_eq!(status, Some(1), "{errors}");
        let start = "lunite: cannot find `cargo`, which a script crate needs\n";
        assert!(errors.starts_with(start), "{errors}");
    }
}

#[test]
fn a_manifest_that_only_cargo_reads_is_asked_about() {
    let workspace = new_game("only-cargo");
    let version = env!("CARGO_PKG_VERSION");
    let manifest = |metadata: &str| {
        format!(
            "\
[package]
name = \"game\"
metadata = {{
  {metadata},
}}

[dependencies]
lunite-package = \"{version}\"
"
        )
    };
    workspace.write("game/Cargo.toml", &manifest("lunite = { exports = [] }"));
    assert_eq!(
        workspace.lunite("game", &["run"]).printed(),
        "Hello, world!\n"
    );

    // The place of an error in the file is its start, with the key for an error that has one.
    workspace.write("game/Cargo.toml", &manifest("lunite = { exports = 3 }"));
    let refused = workspace.lunite("game", &["run"]).refused(1);
    assert_eq!(
        refused,
        "\
Cargo.toml:1:1: error[M0002]: `exports` isn't an array of module names \
(at `package.metadata.lunite.exports`)
1 | [package]
  | ^
"
    );
    workspace.write("game/Cargo.toml", &manifest("lunite = { exports = [] }"));
    workspace.write("game/src/a.lit", "");
    workspace.write("game/src/a/init.lit", "");
    let refused = workspace.lunite("game", &["run"]).refused(1);
    assert_eq!(
        refused,
        "\
Cargo.toml:1:1: error[M0015]: the crate `game` holds two modules named `a`
1 | [package]
  | ^
  = hint: keep only one of `src/a.lit` and `src/a/init.lit`
"
    );

    workspace.write("game/Cargo.toml", &manifest("other = { exports = [] }"));
    let refused = workspace.lunite("game", &["run"]).refused(2);
    assert!(refused.contains("lunite: no script to run\n"), "{refused}");
}

#[test]
fn an_error_in_a_manifest_stops_run_and_sync_and_writes_nothing() {
    let workspace = new_game("manifest-error");
    workspace.lunite("game", &["run"]).printed();
    let scripts = workspace.read("game/src/scripts.rs");
    let manifest = workspace.read("game/Cargo.toml");
    let broken = manifest.replace("exports = []", "exports = [\"rules\"]");
    workspace.write("game/Cargo.toml", &broken);
    for command in ["run", "sync"] {
        assert_eq!(
            workspace.lunite("game", &[command]).refused(1),
            "\
Cargo.toml:9:1: error[M0003]: `exports` names `rules`, but the crate `game` has no such module
9 | exports = [\"rules\"]
  | ^^^^^^^
  = hint: add the file `src/rules.lit`, or take the name out of `exports`
"
        );
        assert_eq!(workspace.read("game/src/scripts.rs"), scripts);
    }
}

#[test]
fn a_member_of_a_workspace_is_a_crate_of_its_own() {
    let workspace = Workspace::new("member");
    workspace.add_crate("game", "game", "[]", "text = { path = \"../text\" }\n");
    workspace.add_crate("text", "text", "[]", "");
    workspace.write("game/src/init.lit", "");
    workspace.write("game/src/main.lit", "print((require('text')))\n");
    workspace.write("text/src/init.lit", "return 'text'\n");
    workspace.write(
        "Cargo.toml",
        "[workspace]\nresolver = \"3\"\nmembers = [\"game\", \"text\"]\n",
    );
    assert_eq!(workspace.lunite("game", &["run"]).printed(), "text\n");
    // Only the crate of the current folder gets its file.
    assert!(workspace.path("game/src/scripts.rs").exists());
    assert!(!workspace.path("text/src/scripts.rs").exists());
    workspace.lunite("text", &["sync"]).printed();
    workspace.cargo("", &["build", "--locked"]).printed();
}

#[test]
fn new_refuses_a_folder_that_exists_and_a_name_no_crate_can_have() {
    let workspace = new_game("new-refused");
    for (path, expected) in [
        ("game", "'game' exists already"),
        (".", "'.' exists already"),
        ("my.game", "the crate name `my.game` isn't a Lua name"),
        ("2d", "the crate name `2d` isn't a Lua name"),
        (
            "string",
            "the crate `string` has the name of a standard library",
        ),
    ] {
        let refused = workspace.lunite("", &["new", "--", path]).refused(1);
        let start = format!("lunite: {expected}\n  = hint: ");
        assert!(refused.starts_with(&start), "{refused}");
        assert!(path == "game" || path == "." || !workspace.path(path).exists());
    }
    // Windows drops `missing/..` from a path before it looks for the folder, so it finds the folder
    // above. A path that ends in `..` gets the same answer on every system.
    for path in ["-game", "missing/..", "game/..", ".."] {
        let refused = workspace.lunite("", &["new", "--", path]).refused(1);
        let folder = workspace.path("").join(path);
        let start = format!("lunite: '{}' gives a crate no name\n", folder.display());
        assert!(refused.starts_with(&start), "{refused}");
    }
    assert!(!workspace.path("missing").exists());
}

#[test]
fn new_creates_the_folders_above_the_crate() {
    let workspace = Workspace::new("new-nested");
    let path = native("other/my-game");
    assert_eq!(
        workspace.lunite("", &["new", &path]).printed(),
        format!("created the script crate `my_game`; `lunite run` in '{path}' runs its program\n")
    );
    assert_eq!(
        workspace.lunite("other/my-game", &["run"]).printed(),
        "Hello, world!\n"
    );
    // A file is no folder to create a crate in.
    workspace.write("text", "");
    let refused = workspace.lunite("", &["new", "text/game"]).refused(2);
    let start = format!("lunite: cannot write '{}': ", native("text/game/src"));
    assert!(refused.starts_with(&start), "{refused}");
}

#[test]
fn init_makes_an_empty_folder_a_crate() {
    let workspace = Workspace::new("init-empty");
    fs::create_dir(workspace.path("game")).expect("the folder can be made");
    assert_eq!(
        workspace.lunite("game", &["init"]).printed(),
        "the current folder is now the script crate `game`\n"
    );
    assert_eq!(
        workspace.lunite("game", &["run"]).printed(),
        "Hello, world!\n"
    );
    let refused = workspace.lunite("game", &["init"]).refused(1);
    assert_eq!(
        refused,
        "\
lunite: the current folder is a script crate already
  = hint: `lunite sync` brings its 'src/scripts.rs' up to date
"
    );
}

#[test]
fn init_keeps_every_file_that_is_there() {
    let workspace = Workspace::new("init-files");
    let library = "pub fn answer() -> u32 {\n    42\n}\n";
    workspace.write("game/src/lib.rs", library);
    workspace.write("game/src/rules.lit", "return 'rules'\n");
    assert_eq!(
        workspace.lunite("game", &["init"]).printed(),
        format!(
            "\
the current folder is now the script crate `game`
add these lines to 'src/lib.rs', so that other crates can use it:

{EXPOSE}"
        )
    );
    assert_eq!(workspace.read("game/src/lib.rs"), library);
    // The crate has a module, so it gets no template.
    assert!(!workspace.path("game/src/init.lit").exists());
    assert!(!workspace.path("game/src/main.lit").exists());
    let scripts = workspace.read("game/src/scripts.rs");
    assert!(
        scripts.contains("include_bytes!(\"rules.lit\")"),
        "{scripts}"
    );
    workspace.lunite("game", &["sync", "--locked"]).refused(1);
    workspace.write("game/src/lib.rs", &format!("{EXPOSE}\n{library}"));
    workspace.lunite("game", &["sync"]).printed();
    workspace.cargo("game", &["build"]).printed();
}

#[test]
fn init_keeps_the_comments_and_the_layout_of_a_manifest() {
    let workspace = Workspace::new("init-manifest");
    let manifest = "\
# The rules of a game.
[package]
name    = 'tile-game'   # The library is `tile_game`.
version = \"0.3.1\"
edition = \"2018\"

[dependencies]
# Fast words.
text = {path = \"../text\"}   # Not a script crate yet.

[profile.dev]
opt-level = 1
";
    workspace.write("game/Cargo.toml", manifest);
    workspace.write("game/src/lib.rs", EXPOSE);
    workspace.write("text/Cargo.toml", "[package]\nname = \"text\"\n");
    workspace.write("text/src/lib.rs", "");
    assert_eq!(
        workspace.lunite("game", &["init"]).printed(),
        "the current folder is now the script crate `tile_game`\n"
    );
    let version = env!("CARGO_PKG_VERSION");
    let edited = manifest.replace(
        "script crate yet.\n",
        &format!("script crate yet.\nlunite-package = \"{version}\"\n"),
    ) + "\n[package.metadata.lunite]\nexports = []\n";
    assert_eq!(workspace.read("game/Cargo.toml"), edited);
    assert_eq!(
        workspace.lunite("game", &["run"]).printed(),
        "Hello, world!\n"
    );
    let init = workspace.read("game/src/init.lit");
    assert!(init.contains("require(\"tile_game\")"), "{init}");
    workspace.cargo("game", &["build"]).printed();
}

#[test]
fn init_reads_the_library_and_the_dependency_that_a_manifest_names() {
    let workspace = Workspace::new("init-library");
    let manifest = "\
[package]
name = \"example-game\"

[lib]
name = \"rules\"
path = \"src/rules.rs\"

[dependencies.lunite-package]
version = \"0\"
";
    workspace.write("game/Cargo.toml", manifest);
    workspace.write("game/src/rules.rs", "");
    assert_eq!(
        workspace.lunite("game", &["init"]).printed(),
        format!(
            "\
the current folder is now the script crate `rules`
add these lines to 'src/rules.rs', so that other crates can use it:

{EXPOSE}"
        )
    );
    assert_eq!(
        workspace.read("game/Cargo.toml"),
        format!("{manifest}\n[package.metadata.lunite]\nexports = []\n")
    );
    assert!(!workspace.path("game/src/lib.rs").exists());
    let main = workspace.read("game/src/main.lit");
    assert!(main.contains("require(\"rules\")"), "{main}");
    let scripts = workspace.read("game/src/scripts.rs");
    assert!(scripts.contains("\n    \"rules\",\n"), "{scripts}");
}

#[test]
fn init_refuses_what_it_can_not_make_a_crate_and_changes_nothing() {
    let workspace = Workspace::new("init-refused");
    let package = "[package]\nname = \"game\"\n";
    for (manifest, expected) in [
        (
            "[workspace]\n",
            "lunite: 'Cargo.toml' names no package\n  = hint: ",
        ),
        (
            "[package]\nmetadata = {\n}\n",
            "lunite: cannot edit 'Cargo.toml': line 2, column 13: ",
        ),
        (
            "[package]\nname = \"game\"\nmetadata = 3\n",
            "lunite: cannot edit 'Cargo.toml': `package.metadata` isn't a table\n",
        ),
        (
            "[package]\nname = \"io\"\n",
            "\
lunite: the crate `io` has the name of a standard library
  = hint: give the crate's library another name, with `name` under `[lib]` in its `Cargo.toml`
",
        ),
    ] {
        workspace.write("game/Cargo.toml", manifest);
        let refused = workspace.lunite("game", &["init"]).refused(1);
        assert!(refused.starts_with(expected), "{refused}");
        assert_eq!(workspace.read("game/Cargo.toml"), manifest);
        assert!(!workspace.path("game/src").exists());
    }

    workspace.write("game/Cargo.toml", package);
    workspace.write("game/src/a.lit", "");
    workspace.write("game/src/a/init.lit", "");
    let refused = workspace.lunite("game", &["init"]).refused(1);
    assert_eq!(
        refused,
        "lunite: the crate `game` holds two modules named `a`\n"
    );
    fs::remove_file(workspace.path("game/src/a.lit")).expect("it is removed");
    workspace.write("game/src/scripts.rs", "fn main() {}\n");
    let refused = workspace.lunite("game", &["init"]).refused(1);
    assert!(
        refused.contains("holds code that `lunite sync` didn't write"),
        "{refused}"
    );
    assert_eq!(workspace.read("game/Cargo.toml"), package);
    assert!(!workspace.path("game/src/lib.rs").exists());

    fs::remove_file(workspace.path("game/Cargo.toml")).expect("it is removed");
    fs::create_dir(workspace.path("game/Cargo.toml")).expect("the folder can be made");
    let refused = workspace.lunite("game", &["init"]).refused(2);
    assert!(
        refused.starts_with("lunite: cannot read 'Cargo.toml': "),
        "{refused}"
    );
}

/// The files of a crate, read with nothing but the standard library.
struct Folder;

impl Files for Folder {
    fn list(&mut self, folder: &Path) -> io::Result<Vec<String>> {
        let mut paths = Vec::new();
        for prefix in ["", "ai/"] {
            let folder = folder.join("src").join(prefix);
            if folder.exists() {
                for entry in fs::read_dir(folder)? {
                    paths.push(format!("{prefix}{}", entry?.file_name().to_string_lossy()));
                }
            }
        }
        Ok(paths)
    }

    fn read(&mut self, folder: &Path, path: &str) -> io::Result<Vec<u8>> {
        fs::read(folder.join("src").join(path))
    }
}

#[test]
fn a_crate_gives_a_host_the_graph_that_it_gives_the_tools() {
    let workspace = Workspace::new("both-graphs");
    // A Rust keyword is a name like any other in `require`.
    let dependency = "match = { package = \"example-text\", path = \"../text\" }\n";
    workspace.add_crate("game", "game", "[\"ai\"]", dependency);
    workspace.add_crate("text", "example-text", "[\"split\"]", "");
    for (path, source) in [
        ("game/src/init.lit", "game"),
        ("game/src/ai/init.lit", "game ai"),
        ("game/src/ai/planner.lit", "game planner"),
        ("game/src/main.lit", "the program"),
        ("text/src/init.lit", "text"),
        ("text/src/split.lit", "text split"),
        ("text/src/lexer.lit", "text lexer"),
    ] {
        workspace.write(path, source);
    }
    workspace.lunite("text", &["sync"]).printed();
    workspace.lunite("game", &["sync"]).printed();

    workspace.write(
        "host/Cargo.toml",
        &format!(
            "\
[package]
name = \"host\"
edition = \"2024\"

[dependencies]
game = {{ path = \"../game\" }}
lunite-package = \"{}\"
",
            env!("CARGO_PKG_VERSION")
        ),
    );
    workspace.write(
        "host/src/describe.rs",
        include_str!("workspace/describe.rs"),
    );
    workspace.write(
        "host/src/main.rs",
        "\
mod describe;

fn main() {
    let graph = lunite_package::ModuleGraph::of(&[&game::PACKAGE]);
    print!(\"{}\", describe::describe(&graph.expect(\"the crates make a graph\")));
}
",
    );
    let host = workspace.cargo("host", &["run"]).printed();

    let json = workspace
        .cargo("game", &["metadata", "--format-version", "1"])
        .printed();
    let graph = ModuleGraph::from_metadata(json.as_bytes(), &mut Folder, &Limits::default())
        .expect("the crates make a graph");
    assert_eq!(host, describe::describe(&graph));
    let line = "match.split from game: \"split\" of Some(\"example_text\"), which holds";
    assert!(host.contains(line), "{host}");
}
