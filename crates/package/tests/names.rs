//! Tests of the names of modules and crates: which files are modules and under what name, for each
//! rule of `docs/specs/package.md` and for generated paths, and which names are reserved.

use lunite_package::{NameError, Package, module_name};
use lunite_testkit::{Config, Source};

/// Checks that the file at `path` holds the module `name`.
#[track_caller]
fn is_module(path: &str, name: &str) {
    assert_eq!(module_name(path).as_deref(), Some(name), "{path:?}");
}

/// Checks that none of the files at `paths` holds a module.
#[track_caller]
fn are_no_modules(paths: &[&str]) {
    for path in paths {
        assert_eq!(module_name(path), None, "{path:?}");
    }
}

#[test]
fn file_in_a_folder_is_named_with_dots() {
    is_module("rules.lua", "rules");
    is_module("a/b.lua", "a.b");
    is_module("a/b/c.lua", "a.b.c");
}

#[test]
fn init_file_holds_the_module_of_its_folder() {
    is_module("init.lua", "");
    is_module("a/init.lua", "a");
    is_module("a/b/init.lua", "a.b");
}

#[test]
fn folder_named_init_is_a_part_of_the_name() {
    is_module("init/init.lua", "init");
    is_module("a/init/init.lua", "a.init");
    is_module("init/a.lua", "init.a");
}

#[test]
fn name_that_only_ends_in_init_is_a_name_of_its_own() {
    is_module("reinit.lua", "reinit");
    is_module("a/_init.lua", "a._init");
    is_module("Init.lua", "Init");
}

#[test]
fn parts_are_lua_names() {
    is_module("_.lua", "_");
    is_module("_2/B3_c.lua", "_2.B3_c");
    is_module("end.lua", "end");
    are_no_modules(&[
        "my-module.lua",
        "my-folder/a.lua",
        "2d.lua",
        "a b.lua",
        " a.lua",
        "a.b.lua",
        "a.b/c.lua",
        "caf\u{e9}.lua",
        "\u{e9}t\u{e9}.lua",
        "a\0.lua",
        "a\n.lua",
    ]);
}

#[test]
fn only_files_that_end_in_lua_are_modules() {
    are_no_modules(&["", "lib.rs", "a", "a.LUA", "a.luac", "a.lua.bak", "alua"]);
}

#[test]
fn main_file_of_the_crate_is_no_module() {
    are_no_modules(&["main.lua"]);
    is_module("ai/main.lua", "ai.main");
    is_module("main/init.lua", "main");
    is_module("main/a.lua", "main.a");
    is_module("domain.lua", "domain");
}

#[test]
fn paths_with_empty_parts_or_out_of_the_folder_are_no_modules() {
    are_no_modules(&[
        ".lua",
        "a/.lua",
        "/a.lua",
        "/init.lua",
        "a//b.lua",
        "a//init.lua",
        "./a.lua",
        "../a.lua",
        "a/../b.lua",
        "../init.lua",
        "a\\b.lua",
        "C:/a.lua",
    ]);
}

#[test]
fn path_with_100_000_folders_gives_its_name() {
    let path = "a/".repeat(100_000) + "b.lua";
    let name = "a.".repeat(100_000) + "b";
    assert_eq!(module_name(&path), Some(name));
}

/// A generated path, with the name its parts should give.
#[derive(Clone, Debug)]
struct Case {
    path: String,
    name: Option<String>,
}

/// Builds a path of one to four parts, with the name the rules give it. About two paths in five are
/// broken, by a first part that isn't a Lua name or by an extension other than `.lua`, and give no
/// name.
fn case(source: &mut Source) -> Case {
    const NAMES: [&str; 6] = ["a", "b", "init", "main", "_9", "end"];
    const OTHERS: [&str; 5] = ["", "..", "x-y", "9", "a.b"];
    let mut pick = |choices: &[&'static str]| {
        let index = source.below(choices.len() as u64);
        choices[usize::try_from(index).expect("an index into a short list fits")]
    };
    let folders = pick(&["", "/", "//", "///"]).len();
    let mut parts: Vec<&str> = (0..=folders).map(|_| pick(&NAMES)).collect();
    let broken = pick(&["", "", "", "part", "extension"]);
    if broken == "part" {
        parts[0] = pick(&OTHERS);
    }
    let extension = if broken == "extension" {
        pick(&["", ".rs", ".LUA"])
    } else {
        ".lua"
    };
    let path = parts.join("/") + extension;
    let name = (broken.is_empty() && path != "main.lua").then(|| {
        let folder = parts.split_last().map_or(&[][..], |(_, folder)| folder);
        let named = if parts.last() == Some(&"init") {
            folder
        } else {
            &parts[..]
        };
        named.join(".")
    });
    Case { path, name }
}

#[test]
fn generated_paths_give_the_names_their_parts_make() {
    Config::default().assert(case, |case: &Case| module_name(&case.path) == case.name);
}

#[test]
fn every_module_name_leads_back_to_its_file() {
    Config::default().assert(case, |case: &Case| {
        module_name(&case.path).is_none_or(|name| {
            let folder = name.replace('.', "/");
            let init = if name.is_empty() {
                "init.lua".to_owned()
            } else {
                format!("{folder}/init.lua")
            };
            case.path == format!("{folder}.lua") || case.path == init
        })
    });
}

#[test]
fn names_of_the_standard_libraries_are_reserved() {
    const RESERVED: [&str; 13] = [
        "_G",
        "coroutine",
        "debug",
        "io",
        "list",
        "math",
        "os",
        "package",
        "set",
        "string",
        "table",
        "tuple",
        "utf8",
    ];
    for name in RESERVED {
        assert_eq!(
            Package::new(name, "0.1.0", &[], &[]).check_names(),
            Err(NameError::ReservedCrate { name: name.into() })
        );
    }
}

#[test]
fn accepts_names_close_to_a_standard_library_name() {
    for name in [
        "String", "strings", "string_", "json", "lunite", "_g", "bit32", "require",
    ] {
        assert_eq!(
            Package::new(name, "0.1.0", &[], &[]).check_names(),
            Ok(()),
            "{name}"
        );
    }
}
