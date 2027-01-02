//! Runs `lunite test` the way a user would, on folders of tests and on script crates, and checks
//! what it prints and the status it exits with, as `docs/specs/cli.md` describes (ADR-0085: a test
//! is one file in `tests/`). `tests/hostile_crate.rs` runs it on hostile script crates.

mod workspace;

use lunite_json::{Json, Limits};

use workspace::{Ran, Workspace, native};

/// Makes the workspace `name`, whose folder `tests/` holds `tests`, each a file's name and what it
/// holds.
fn with_tests(name: &str, tests: &[(&str, &str)]) -> Workspace {
    let workspace = Workspace::new(name);
    for (file, source) in tests {
        workspace.write(&format!("tests/{file}"), source);
    }
    workspace
}

/// The path of the test `file`, as the command shows it.
fn test(file: &str) -> String {
    native(&format!("tests/{file}"))
}

/// Checks that `ran` exited with `status` and wrote nothing to standard error, and returns what it
/// wrote to standard output.
#[track_caller]
fn reported(ran: Ran, status: i32) -> String {
    assert_eq!(ran.status, Some(status), "{ran:?}");
    assert_eq!(ran.stderr, "", "{ran:?}");
    ran.stdout
}

/// The JSON values that the lines of `text` hold.
fn read(text: &str) -> Vec<Json> {
    text.lines()
        .map(|line| lunite_json::parse(line.as_bytes(), &Limits::default()).expect("JSON"))
        .collect()
}

/// The string that `object` holds under `key`.
fn string<'a>(object: &'a Json, key: &str) -> &'a str {
    object
        .get(key)
        .and_then(Json::as_str)
        .expect("the object has the string")
}

#[test]
fn runs_the_scripts_directly_in_tests_in_the_order_of_their_paths() {
    let workspace = with_tests(
        "order",
        &[
            ("b.lit", ""),
            ("a.lit", "print('hidden')"),
            ("c.d.lit", ""),
            ("notes.txt", "not a test"),
            ("data.lit.txt", "not a test"),
            ("helpers/shared.lit", "error('not a test')"),
            ("folder.lit/inside.lit", "error('not a test')"),
        ],
    );
    workspace.write("outside.lit", "error('not a test')");
    assert_eq!(
        workspace.lunite("", &["test"]).printed(),
        format!(
            "ok {}\nok {}\nok {}\n3 passed, 0 failed\n",
            test("a.lit"),
            test("b.lit"),
            test("c.d.lit")
        )
    );
}

#[test]
fn nothing_that_a_test_changes_reaches_the_next() {
    let workspace = with_tests(
        "states",
        &[
            (
                "a.lit",
                "\
global leaked
leaked = 1
debug.setmetatable(string, {__index = {shout = string.upper}})
assert(string.shout('a') == 'A')
package.loaded.shared = 'a'
package.path = ''
debug.setmetatable('', nil)
debug.getregistry().shared = 'a'
warn('@on')
",
            ),
            (
                "b.lit",
                "\
assert(rawget(_G, 'leaked') == nil, 'the global is there')
assert(string.shout == nil and ('x'):upper() == 'X', 'the library changed')
assert(package.loaded.shared == nil and package.path != '', 'the modules changed')
assert(debug.getregistry().shared == nil, 'the registry changed')
warn('off')
error('all as new')
",
            ),
        ],
    );
    assert_eq!(
        reported(workspace.lunite("", &["test"]), 1),
        format!(
            "ok {}\nFAILED {b}\nlunite: {b}:6: all as new\n1 passed, 1 failed\n",
            test("a.lit"),
            b = test("b.lit")
        )
    );
}

#[test]
fn a_failed_assert_shows_its_file_and_line() {
    let workspace = with_tests(
        "assert",
        &[
            ("a.lit", "local x = 1\n\nassert(x == 2)\n"),
            (
                "b.lit",
                "assert(1 == 1)\nassert(1 == 2, 'one is not two')\n",
            ),
            ("c.lit", ""),
        ],
    );
    assert_eq!(
        reported(workspace.lunite("", &["test"]), 1),
        format!(
            "\
FAILED {a}
lunite: {a}:3: assertion failed!
FAILED {b}
lunite: {b}:2: one is not two
ok {}
1 passed, 2 failed
",
            test("c.lit"),
            a = test("a.lit"),
            b = test("b.lit")
        )
    );
}

#[test]
fn a_test_that_goes_past_a_limit_fails_and_the_next_runs() {
    let workspace = with_tests(
        "limits",
        &[
            ("a.lit", "while true do end\n"),
            ("b.lit", "local t = {}\nfor i = 0, 10000 do t[i] = {} end\n"),
            ("c.lit", "assert(pcall(string.rep, 'x', 10))\n"),
        ],
    );
    assert_eq!(
        reported(
            workspace.lunite(
                "",
                &["test", "--instructions", "200000", "--memory", "300000"]
            ),
            1
        ),
        format!(
            "\
FAILED {}
lunite: instruction limit of 200000 reached in one call (Limits::instructions)
FAILED {}
lunite: memory limit of 300000 bytes reached (Limits::memory)
ok {}
1 passed, 2 failed
",
            test("a.lit"),
            test("b.lit"),
            test("c.lit")
        )
    );
}

#[test]
fn an_error_shows_its_source_line_and_hint_as_run_shows_it() {
    let workspace = with_tests(
        "errors",
        &[
            ("a.lit", "local t\nprint(t.x)\n"),
            ("b.lit", "if x\n"),
            ("c.lit", "print(len({}))\n"),
            ("d.lit", "error({})\n"),
        ],
    );
    let mut expected = String::new();
    for file in ["a.lit", "b.lit", "c.lit", "d.lit"] {
        let path = test(file);
        let shown = workspace.lunite("", &["run", &path]).refused(1);
        expected.push_str(&format!("FAILED {path}\n{shown}"));
    }
    expected.push_str("0 passed, 4 failed\n");
    let shown = reported(workspace.lunite("", &["test"]), 1);
    assert!(shown.contains(&format!(
        "{a}:2: attempt to index a nil value (local 't')\n --> {a}:2:7\n",
        a = test("a.lit")
    )));
    assert_eq!(shown, expected);
}

#[test]
fn shows_what_a_test_wrote_only_when_it_failed_in_the_order_it_wrote_it() {
    let workspace = with_tests(
        "output",
        &[
            (
                "a.lit",
                "print('quiet')\nio.stderr:write('quiet')\nwarn('@on')\nwarn('quiet')\n",
            ),
            (
                "b.lit",
                "\
print('one')
io.stderr:write('two\\n')
io.write('three\\n')
warn('@on')
warn('four')
setmetatable({}, {__gc = function() io.write('five') end})
error('stop', 0)
",
            ),
            // With nothing written, there is nothing to show.
            ("c.lit", "error('stop', 0)"),
            ("d.lit", "print('all')\nerror('stop', 0)"),
        ],
    );
    assert_eq!(
        reported(workspace.lunite("", &["test"]), 1),
        format!(
            "\
ok {}
FAILED {}
lunite: stop
output:
one
two
three
Lua warning: four
five
FAILED {}
lunite: stop
FAILED {}
lunite: stop
output:
all
1 passed, 3 failed
",
            test("a.lit"),
            test("b.lit"),
            test("c.lit"),
            test("d.lit")
        )
    );
}

#[test]
fn shows_only_the_end_of_a_long_output() {
    // 40,000 lines of 10 bytes, of which the last 16,384 bytes show.
    let workspace = with_tests(
        "long-output",
        &[(
            "a.lit",
            "for i = 0, 40000 do io.write(string.format('%09d\\n', i)) end\nerror('stop', 0)\n",
        )],
    );
    let written: String = (0..40_000).map(|line| format!("{line:09}\n")).collect();
    let (_, end) = written.split_at(400_000 - 16_384);
    assert_eq!(
        reported(workspace.lunite("", &["test"]), 1),
        format!(
            "FAILED {}\nlunite: stop\noutput:\n... (383616 bytes left out)\n{end}0 passed, 1 \
             failed\n",
            test("a.lit")
        )
    );
}

#[test]
fn a_test_that_calls_os_exit_ends_alone_and_passes_with_status_0() {
    let workspace = with_tests(
        "exit",
        &[
            ("a.lit", "os.exit()\n"),
            ("b.lit", "os.exit(true, true)\n"),
            ("c.lit", "print('leaving')\nos.exit(3)\n"),
            ("d.lit", "os.exit(false)\n"),
            // The system keeps the low 8 bits of a status, so these are 0 and 1.
            ("e.lit", "os.exit(256)\n"),
            ("f.lit", "os.exit(257)\n"),
            // Neither `pcall` nor a coroutine keeps it from ending the test.
            ("g.lit", "pcall(os.exit, 4)\nerror('went on')\n"),
        ],
    );
    let failed = |file: &str, status: u8| {
        format!(
            "FAILED {}\nlunite: the test called os.exit with status {status}\n",
            test(file)
        )
    };
    assert_eq!(
        reported(workspace.lunite("", &["test"]), 1),
        format!(
            "ok {}\nok {}\n{}output:\nleaving\n{}ok {}\n{}{}3 passed, 4 failed\n",
            test("a.lit"),
            test("b.lit"),
            failed("c.lit", 3),
            failed("d.lit", 1),
            test("e.lit"),
            failed("f.lit", 1),
            failed("g.lit", 4)
        )
    );
}

#[test]
fn finding_no_tests_is_status_2() {
    let message = "\
lunite: found no tests in 'tests'
  = hint: a test is a `.lit` file directly in that folder, or a path after `test`
";
    let missing = Workspace::new("none");
    missing.write("a.lit", "");
    assert_eq!(missing.lunite("", &["test"]).refused(2), message);
    let others = with_tests("others", &[("a.txt", ""), ("helpers/a.lit", "")]);
    assert_eq!(others.lunite("", &["test"]).refused(2), message);
    let json = others.lunite("", &["test", "--format", "json"]);
    assert_eq!(json.refused(2), message);
}

#[test]
fn a_tests_folder_that_cannot_be_read_is_status_2() {
    let workspace = Workspace::new("file");
    workspace.write("tests", "a file");
    let refused = workspace.lunite("", &["test"]).refused(2);
    assert!(
        refused.starts_with("lunite: cannot read 'tests': "),
        "{refused}"
    );
}

#[test]
fn runs_each_path_given_in_the_order_of_the_paths() {
    let workspace = with_tests(
        "paths",
        &[("a.lit", "error('left out')"), ("deep/b.lit", "")],
    );
    workspace.write("spec.lua", "");
    workspace.write("-x.lit", "");
    let deep = test("deep/b.lit");
    assert_eq!(
        workspace
            .lunite(
                "",
                &["test", &deep, "--seed", "1", "spec.lua", "--", "-x.lit"]
            )
            .printed(),
        format!("ok -x.lit\nok spec.lua\nok {deep}\n3 passed, 0 failed\n")
    );
}

#[test]
fn a_path_that_cannot_be_read_runs_no_test() {
    let workspace = with_tests("unreadable", &[("a.lit", "io.open('ran', 'w'):close()")]);
    let a = test("a.lit");
    let refused = workspace.lunite("", &["test", &a, "missing.lit"]);
    let refused = refused.refused(2);
    assert!(
        refused.starts_with("lunite: cannot read 'missing.lit': "),
        "{refused}"
    );
    assert!(!workspace.path("ran").exists());
    // A folder is no test, so its tests need no path, or one each.
    let refused = workspace.lunite("", &["test", "tests"]).refused(2);
    assert!(
        refused.starts_with("lunite: cannot read 'tests': "),
        "{refused}"
    );
    // Alone, the first runs.
    workspace.lunite("", &["test", &a]).printed();
    assert!(workspace.path("ran").exists());
}

#[test]
fn a_test_sees_its_own_command_line_and_the_current_folder() {
    let workspace = with_tests(
        "arg",
        &[
            (
                "a.lit",
                "assert(arg[0] == FIRST and #arg == 1 and ... == nil)",
            ),
            ("b.lit", "assert(arg[-1] == 'test' and io.open('here.txt'))"),
        ],
    );
    workspace.write("here.txt", "");
    let first = test("a.lit").replace('\\', "\\\\");
    let mut command = workspace.command("", &["test", "--seed", "1"]);
    // `LUNITE_INIT` runs before each test, as before a script.
    command.env("LUNITE_INIT", format!("global FIRST FIRST = '{first}'"));
    assert_eq!(
        Ran::of(&mut command).printed(),
        format!(
            "ok {}\nok {}\n2 passed, 0 failed\n",
            test("a.lit"),
            test("b.lit")
        )
    );
}

#[test]
fn an_error_in_lunite_init_fails_each_test_and_a_missing_file_runs_none() {
    let workspace = with_tests("init", &[("a.lit", "print(1)"), ("b.lit", "print(2)")]);
    let ran = |init: &str| {
        let mut command = workspace.command("", &["test"]);
        Ran::of(command.env("LUNITE_INIT", init))
    };
    assert_eq!(
        reported(ran("error('early', 0)"), 1),
        format!(
            "FAILED {}\nlunite: early\nFAILED {}\nlunite: early\n0 passed, 2 failed\n",
            test("a.lit"),
            test("b.lit")
        )
    );
    let refused = ran("@missing.lit").refused(2);
    assert!(
        refused.starts_with("lunite: cannot read 'missing.lit': "),
        "{refused}"
    );
}

#[test]
fn the_json_format_writes_an_object_for_each_test() {
    let workspace = with_tests(
        "json",
        &[
            ("a.lit", "print('quiet')"),
            ("b.lit", "io.write('half')\nlocal t\nt.x = 1\n"),
            ("c.lit", "if x"),
            ("d.lit", "while true do end"),
            ("e.lit", "os.exit(2)"),
        ],
    );
    let options = ["--format", "json", "--seed", "7", "--instructions", "1000"];
    let args = [&["test"][..], &options].concat();
    let text = reported(workspace.lunite("", &args), 1);
    let objects = read(&text);
    let files = ["a.lit", "b.lit", "c.lit", "d.lit", "e.lit"];
    assert_eq!(objects.len(), files.len(), "{text}");
    for (object, file) in objects.iter().zip(files) {
        assert_eq!(string(object, "type"), "test");
        assert_eq!(string(object, "file"), test(file));
        let passed = file == "a.lit";
        assert_eq!(object.get("passed"), Some(&Json::Bool(passed)), "{file}");
        assert_eq!(object.get("error").is_none(), passed, "{file}");
        assert_eq!(object.get("output").is_none(), passed, "{file}");
    }
    // Each error is the object that `run` writes for the same script.
    for (object, file) in objects.iter().zip(files).skip(1).take(3) {
        let path = test(file);
        let args = [&["run"][..], &options, &[path.as_str()]].concat();
        let ran = workspace.lunite("", &args);
        assert_eq!(object.get("error"), read(ran.stderr.trim_start()).first());
        assert_eq!(string(object, "output"), ran.stdout, "{file}");
    }
    let exit = objects.last().and_then(|object| object.get("error"));
    let exit = exit.expect("the last test failed");
    assert_eq!(string(exit, "type"), "error");
    assert_eq!(
        string(exit, "message"),
        "the test called os.exit with status 2"
    );
    assert_eq!(string(exit, "seed"), "7");
}

#[test]
fn a_failure_repeats_with_the_seed_it_gives() {
    let workspace = with_tests(
        "seed",
        &[("a.lit", "error(string.format('%d', math.random(0)), 0)")],
    );
    let failed = |options: &[&str]| {
        let args = [&["test", "--format", "json"][..], options].concat();
        let objects = read(&reported(workspace.lunite("", &args), 1));
        let error = objects.first().and_then(|object| object.get("error"));
        let error = error.expect("the test failed");
        (
            string(error, "message").to_owned(),
            string(error, "seed").to_owned(),
        )
    };
    let first = failed(&[]);
    assert_eq!(failed(&["--seed", &first.1]), first);
    assert_ne!(failed(&["--seed", "1"]).0, failed(&["--seed", "2"]).0);
}

/// Makes the workspace `name` with the script crate `game`, which depends on `text` and
/// dev-depends on `check`. The crate has a `Cargo.lock`, so Cargo has nothing to say when `lunite`
/// runs it.
fn game(name: &str) -> Workspace {
    let workspace = Workspace::new(name);
    workspace.add_crate(
        "game",
        "game",
        "[\"rules\"]",
        "text = { path = \"../text\" }\n\n[dev-dependencies]\ncheck = { path = \"../check\" }\n",
    );
    workspace.add_crate("text", "text", "[]", "");
    workspace.add_crate("check", "check", "[]", "");
    workspace.write(
        "game/src/init.lit",
        "return {names = require('game.names')}",
    );
    workspace.write("game/src/rules.lit", "return 'rules'");
    workspace.write("game/src/names.lit", "return 'names'");
    workspace.write("text/src/init.lit", "return 'text'");
    workspace.write(
        "check/src/init.lit",
        "return function(a, b) assert(a == b, 'not equal') end",
    );
    workspace.cargo("game", &["generate-lockfile"]).printed();
    workspace
}

#[test]
fn a_test_of_a_crate_requires_what_a_dependent_can_and_the_dev_dependencies() {
    let workspace = game("crate");
    workspace.write(
        "game/tests/a.lit",
        "\
local same = require('check')
same(require('game').names, 'names')
same(require('game.rules'), 'rules')
same(require('text'), 'text')
",
    );
    workspace.write("game/tests/b.lit", "require('game.names')");
    workspace.write(
        "game/tests/c.lit",
        "package.path = 'tests/?.lit'\nassert(require('shared.near') == 'names')\n",
    );
    workspace.write(
        "game/tests/shared/near.lit",
        "require('check')\nreturn require('game').names\n",
    );
    workspace.write("game/tests/d.lit", "require('other')");
    assert_eq!(
        reported(workspace.lunite("game", &["test"]), 1),
        format!(
            "\
ok {}
FAILED {b}
lunite: {b}:1: module 'game.names' is private to crate 'game'
ok {}
FAILED {d}
lunite: {d}:1: module 'other' not found:
\tno field package.preload['other']
\tno file './other.lit'
\tno file './other/init.lit'
  = hint: add the script crate `other` to `[dev-dependencies]` in the `Cargo.toml` of `game`
2 passed, 2 failed
",
            test("a.lit"),
            test("c.lit"),
            b = test("b.lit"),
            d = test("d.lit"),
        )
    );
    // The crate's list of modules is up to date after the run, as after `lunite run`.
    assert!(workspace.path("game/src/scripts.rs").exists());
}

#[test]
fn a_program_and_a_loose_script_find_no_dev_dependency() {
    let workspace = game("dev-only");
    workspace.write("game/src/main.lit", "print((pcall(require, 'check')))");
    assert_eq!(workspace.lunite("game", &["run"]).printed(), "false\n");
    workspace.write("game/tests/a.lit", "print((pcall(require, 'game')))");
    let a = test("a.lit");
    assert_eq!(workspace.lunite("game", &["run", &a]).printed(), "false\n");
}

#[test]
fn the_tests_of_a_crate_are_found_from_a_folder_inside_it() {
    let workspace = game("inside");
    workspace.write("game/tests/a.lit", "require('game')");
    let path = workspace.path("game/tests/a.lit");
    assert_eq!(
        workspace.lunite("game/src", &["test"]).printed(),
        format!("ok {}\n1 passed, 0 failed\n", path.display())
    );
    // A path is one from the current folder, and the test still sees the crate.
    assert_eq!(
        workspace.lunite("game/tests", &["test", "a.lit"]).printed(),
        "ok a.lit\n1 passed, 0 failed\n"
    );
}

#[test]
fn locked_and_a_broken_manifest_stop_the_tests_of_a_crate() {
    let workspace = game("locked");
    workspace.write("game/tests/a.lit", "io.open('ran', 'w'):close()");
    let stale = workspace
        .lunite("game", &["test", "--locked", "--offline"])
        .refused(1);
    assert_eq!(
        stale,
        workspace.lunite("game", &["run", "--locked"]).refused(1)
    );
    assert!(stale.contains("scripts.rs"), "{stale}");
    assert!(!workspace.path("game/src/scripts.rs").exists());
    let manifest = workspace.read("game/Cargo.toml");
    workspace.write("game/Cargo.toml", &manifest.replace("rules", "nothing"));
    let broken = workspace.lunite("game", &["test"]).refused(1);
    assert!(broken.contains("error[M0003]"), "{broken}");
    assert!(!workspace.path("game/ran").exists());

    workspace.write("game/Cargo.toml", &manifest);
    workspace.lunite("game", &["sync"]).printed();
    workspace.lunite("game", &["test", "--locked"]).printed();
    assert!(workspace.path("game/ran").exists());
}
