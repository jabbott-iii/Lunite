//! Runs `lunite run`, `lunite test`, and `lunite sync` on hostile script crates: ones that a user
//! downloaded, or that a crate of the user's depends on. No crate gets its Rust code to run, or a
//! file outside its folder read or written, as invariants 5 and 6 of `docs/specs/package.md` say.
//!
//! Which programs a project's settings can name depends on where Cargo starts. The unit tests of
//! `src/project/cargo.rs` check that.

mod workspace;

use std::fs::{self, File};
use std::path::Path;

use workspace::{Workspace, native};

/// The commands that read the crates of a project.
const COMMANDS: [&str; 3] = ["run", "test", "sync"];

/// A workspace whose crate `game` depends on the crate `text`, with a file beside them that belongs
/// to neither. The crate has a `Cargo.lock`, so Cargo has nothing to say when `lunite` runs it, and
/// standard error holds what `lunite` writes alone.
fn game_and_text(name: &str) -> Workspace {
    let workspace = Workspace::new(name);
    let text = "text = { path = \"../text\" }\n";
    workspace.add_crate("game", "game", "[]", text);
    workspace.add_crate("text", "text", "[]", "");
    workspace.write("game/src/main.lit", "print((require('text')))\n");
    workspace.write("game/src/init.lit", "return 'game'\n");
    workspace.write("text/src/init.lit", "return 'text'\n");
    workspace.write("private/key.lit", "return 'secret'\n");
    workspace.cargo("game", &["generate-lockfile"]).printed();
    workspace
}

/// Checks that each command fails with status 2 and the message `expected`, prints nothing, and
/// writes no `src/scripts.rs`.
fn refuses(workspace: &Workspace, expected: &str) {
    for command in COMMANDS {
        assert_eq!(workspace.lunite("game", &[command]).refused(2), expected);
        assert!(!workspace.path("game/src/scripts.rs").exists());
        assert!(!workspace.path("text/src/scripts.rs").exists());
    }
}

/// Makes `link` a link to the folder `target`: a symbolic link, or on Windows a junction, which
/// needs no right that a user lacks by default.
fn link_folder(target: &Path, link: &Path) {
    #[cfg(unix)]
    std::os::unix::fs::symlink(target, link).expect("the link can be made");
    #[cfg(windows)]
    {
        let made = std::process::Command::new("cmd")
            .args(["/C", "mklink", "/J"])
            .arg(link)
            .arg(target)
            .output()
            .expect("cmd runs");
        assert!(made.status.success(), "{made:?}");
    }
}

#[test]
fn no_command_runs_a_build_script() {
    let workspace = game_and_text("build-script");
    for folder in ["game", "text"] {
        workspace.write(
            &format!("{folder}/build.rs"),
            r#"fn main() { std::fs::write("ran", "").expect("the file can be written"); }"#,
        );
    }
    workspace.write("game/tests/a.lit", "require('text')\n");
    let ran = |folder: &str| workspace.path(&format!("{folder}/ran")).exists();
    workspace.lunite("text", &["sync"]).printed();
    for args in [
        &["run"][..],
        &["sync"],
        &["run", "--locked"],
        &["run", "--sandbox"],
        &["test"],
        &["test", "--locked"],
        &["sync", "--locked"],
    ] {
        workspace.lunite("game", args).printed();
        assert!(!ran("game") && !ran("text"), "{args:?} ran a build script");
    }
    // Cargo runs both when it builds the crate, so the check above can fail.
    workspace.cargo("game", &["build"]).printed();
    assert!(ran("game") && ran("text"));
}

#[test]
fn a_crate_may_not_link_to_a_folder_outside_it() {
    let workspace = game_and_text("folder-link");
    let private = workspace.path("private");
    let link = workspace.path("game/src/ai");
    link_folder(&private, &link);
    refuses(
        &workspace,
        "lunite: cannot read 'src': a symbolic link takes the folder 'src/ai' outside its crate\n",
    );
    // Neither may a crate that the project depends on, whose folder is elsewhere.
    fs::remove_dir(&link)
        .or_else(|_| fs::remove_file(&link))
        .expect("the link can be removed");
    link_folder(&private, &workspace.path("text/src/ai"));
    refuses(
        &workspace,
        &format!(
            "lunite: cannot read '{}': a symbolic link takes the folder 'src/ai' outside its \
             crate\n",
            workspace.path("text/src").display()
        ),
    );
}

#[test]
fn a_crate_may_not_link_its_source_folder_to_one_outside_it() {
    let workspace = game_and_text("source-link");
    fs::remove_dir_all(workspace.path("text/src")).expect("the folder can be removed");
    // Cargo finds the library in the linked folder, so only `lunite` refuses the crate.
    workspace.write("private/lib.rs", "");
    link_folder(&workspace.path("private"), &workspace.path("text/src"));
    refuses(
        &workspace,
        &format!(
            "lunite: cannot read '{}': a symbolic link takes the folder 'src/' outside its \
             crate\n",
            workspace.path("text/src").display()
        ),
    );
}

#[test]
fn init_reads_no_folder_outside_the_crate() {
    let workspace = game_and_text("init-link");
    let manifest = "[package]\nname = \"other\"\n";
    workspace.write("other/Cargo.toml", manifest);
    workspace.write("other/src/lib.rs", "");
    link_folder(&workspace.path("private"), &workspace.path("other/src/ai"));
    assert_eq!(
        workspace.lunite("other", &["init"]).refused(2),
        "lunite: cannot read 'src': a symbolic link takes the folder 'src/ai' outside its crate\n"
    );
    assert_eq!(workspace.read("other/Cargo.toml"), manifest);
    assert!(!workspace.path("other/src/scripts.rs").exists());
}

#[test]
fn folders_that_a_link_repeats_end_in_an_error() {
    let workspace = game_and_text("link-loop");
    let source = workspace.path("game/src");
    link_folder(&source, &source.join("again"));
    for command in COMMANDS {
        let refused = workspace.lunite("game", &[command]).refused(2);
        let start = "lunite: cannot read 'src': it holds a path longer than the limit of 1024 \
                     bytes, 'again/again/";
        assert!(refused.starts_with(start), "{refused}");
    }
}

#[test]
fn a_module_over_16_mb_is_refused_and_one_of_16_mb_is_read() {
    let workspace = game_and_text("long-module");
    let long = File::create(workspace.path("text/src/long.lit")).expect("the file can be made");
    let limit = 16 * 1024 * 1024;
    long.set_len(limit + 1).expect("the file can grow");
    refuses(
        &workspace,
        &format!(
            "lunite: cannot read '{}': the file is longer than the limit of {limit} bytes\n",
            workspace.path("text/src/long.lit").display()
        ),
    );
    long.set_len(limit).expect("the file can shrink");
    assert_eq!(workspace.lunite("game", &["run"]).printed(), "text\n");
}

#[test]
fn a_module_that_is_a_folder_is_refused() {
    let workspace = game_and_text("folder-module");
    workspace.write("game/src/rules.lit/file", "");
    let path = native("src/rules.lit");
    refuses(
        &workspace,
        &format!("lunite: cannot read '{path}': it isn't a regular file\n"),
    );
}

#[test]
fn a_dependency_may_not_hide_a_library_or_another_name() {
    let workspace = game_and_text("hidden-library");
    let manifest = workspace.read("game/Cargo.toml");
    let renamed = "string = { package = \"text\", path = \"../text\" }\n";
    workspace.write(
        "game/Cargo.toml",
        &manifest.replace("text = { path = \"../text\" }\n", renamed),
    );
    for command in COMMANDS {
        assert_eq!(
            workspace.lunite("game", &[command]).refused(1),
            "\
Cargo.toml:11:1: error[M0010]: the dependency `string` of the crate `game` has the name of a \
standard library
11 | string = { package = \"text\", path = \"../text\" }
   | ^^^^^^
   = hint: rename the dependency in `Cargo.toml`: change its key under `[dependencies]`, and give \
the package's own name with `package`
"
        );
    }
}

/// Tests of links to files, which Windows lets only some users make, and of pipes.
#[cfg(unix)]
mod unix {
    use std::fs;
    use std::os::unix::fs::symlink;
    use std::process::Command;

    use super::{game_and_text, refuses};

    #[test]
    fn a_module_may_not_link_to_a_file_outside_its_crate() {
        let workspace = game_and_text("file-link");
        let link = workspace.path("game/src/key.lit");
        symlink("../../private/key.lit", &link).expect("the link can be made");
        let reason = "a symbolic link takes it outside its crate";
        refuses(
            &workspace,
            &format!("lunite: cannot read 'src/key.lit': {reason}\n"),
        );
        fs::remove_file(link).expect("the link can be removed");
        let link = workspace.path("text/src/key.lit");
        symlink(workspace.path("private/key.lit"), &link).expect("the link can be made");
        refuses(
            &workspace,
            &format!("lunite: cannot read '{}': {reason}\n", link.display()),
        );
        // A link to a file of the same crate is a module like any other.
        fs::remove_file(&link).expect("the link can be removed");
        symlink("init.lit", &link).expect("the link can be made");
        assert_eq!(workspace.lunite("game", &["run"]).printed(), "text\n");
    }

    #[test]
    fn a_program_may_not_link_to_a_file_outside_its_crate() {
        let workspace = game_and_text("main-link");
        let main = workspace.path("game/src/main.lit");
        fs::remove_file(&main).expect("the file can be removed");
        symlink("../../private/key.lit", main).expect("the link can be made");
        assert_eq!(
            workspace.lunite("game", &["run"]).refused(2),
            "lunite: cannot read 'src/main.lit': a symbolic link takes it outside its crate\n"
        );
    }

    #[test]
    fn the_scripts_file_may_not_be_a_link() {
        let workspace = game_and_text("scripts-link");
        let scripts = workspace.path("game/src/scripts.rs");
        // One link leads to a file outside the crate, and the other to a place for a new one.
        for target in ["../../private/key.lit", "../../private/new"] {
            symlink(target, &scripts).expect("the link can be made");
            for command in ["run", "sync"] {
                assert_eq!(
                    workspace.lunite("game", &[command]).refused(2),
                    "lunite: cannot read 'src/scripts.rs': it isn't a regular file\n"
                );
            }
            fs::remove_file(&scripts).expect("the link can be removed");
        }
        assert_eq!(workspace.read("private/key.lit"), "return 'secret'\n");
        assert!(!workspace.path("private/new").exists());
    }

    #[test]
    fn a_pipe_is_refused_without_waiting_for_it() {
        let workspace = game_and_text("pipe");
        let pipe = workspace.path("text/src/pipe.lit");
        let made = Command::new("mkfifo")
            .arg(&pipe)
            .status()
            .expect("mkfifo runs");
        assert!(made.success());
        let path = pipe.display();
        refuses(
            &workspace,
            &format!("lunite: cannot read '{path}': it isn't a regular file\n"),
        );
    }

    #[test]
    fn new_and_init_write_no_file_through_a_link() {
        let workspace = game_and_text("create-link");
        fs::create_dir(workspace.path("other")).expect("the folder can be made");
        let link = workspace.path("other/Cargo.toml");
        symlink("../private/new", &link).expect("the link can be made");
        workspace.lunite("other", &["init"]).refused(2);
        fs::remove_file(link).expect("the link can be removed");
        fs::create_dir(workspace.path("other/src")).expect("the folder can be made");
        symlink("../../private/new", workspace.path("other/src/main.lit"))
            .expect("the link can be made");
        workspace.lunite("other", &["init"]).refused(2);
        symlink("private/new", workspace.path("linked")).expect("the link can be made");
        workspace.lunite("", &["new", "linked"]).refused(1);
        assert!(!workspace.path("private/new").exists());
        assert!(!workspace.path("other/Cargo.toml").exists());
    }
}
