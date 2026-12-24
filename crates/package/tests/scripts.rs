//! Tests of the text of `src/scripts.rs`, the file that exposes a script crate's modules to hosts:
//! the exact text for a crate with and without modules, exports, and dependencies, and the crates
//! that have none. `crates/cli/tests/crates.rs` compiles such files.

mod memory;

use std::path::Path;

use lunite_package::{
    GraphError, Limits, Module, ModuleGraph, NameError, Package, PackageId, scripts_file,
};

use memory::Memory;

/// The recorded workspace of `tests/metadata.rs`, with only the files that this file's tests need.
fn graph() -> ModuleGraph {
    let json = include_str!("metadata/workspace.json");
    let json = json.replace("LUNITE_VERSION", env!("CARGO_PKG_VERSION"));
    let mut files = Memory::default();
    for (folder, path) in [
        ("/project/game", "rules.lit"),
        ("/project/game", "init.lit"),
        ("/project/game", "ai/planner.lit"),
        ("/project/game", "main.lit"),
        ("/project/game", "lib.rs"),
        ("/project/game", "ai/init.lit"),
        ("/project/text", "split/init.lit"),
        ("/project/check", "lib.rs"),
    ] {
        files.add(folder, path, b"");
    }
    ModuleGraph::from_metadata(json.as_bytes(), &mut files, &Limits::default())
        .expect("the recorded crates make a graph")
}

/// The ID of the crate in `folder`, which `graph` holds.
fn id(graph: &ModuleGraph, folder: &str) -> PackageId {
    let found = graph.package_in(Path::new(folder));
    found.expect("the graph holds the crate")
}

/// The names of files, as `scripts_file` takes them.
fn paths(paths: &[&str]) -> Vec<String> {
    paths.iter().map(|path| (*path).to_owned()).collect()
}

#[test]
fn a_crate_lists_its_modules_its_exports_and_its_dependencies() {
    let graph = graph();
    let text = graph.scripts_file(id(&graph, "/project/game"));
    // It lists no dev-dependency: `example-check` is one.
    assert_eq!(
        text.as_deref(),
        Some(
            r#"// Written by `lunite sync` from Cargo.toml and the files under src/. Don't edit it by hand.

use lunite_package::{Dependency, Module, Package};

/// The Lunite modules of this crate.
#[rustfmt::skip]
pub static PACKAGE: Package = Package::new(
    "game",
    env!("CARGO_PKG_VERSION"),
    &[
        Module::exported("", include_bytes!("init.lit")),
        Module::exported("ai", include_bytes!("ai/init.lit")),
        Module::private("ai.planner", include_bytes!("ai/planner.lit")),
        Module::exported("rules", include_bytes!("rules.lit")),
    ],
    &[
        Dependency::new("words", &::words::PACKAGE),
    ],
);
"#
        )
    );
}

#[test]
fn a_crate_without_a_module_imports_no_type_it_does_not_use() {
    let graph = graph();
    let text = graph.scripts_file(id(&graph, "/project/check"));
    assert_eq!(
        text.as_deref(),
        Some(
            r#"// Written by `lunite sync` from Cargo.toml and the files under src/. Don't edit it by hand.

use lunite_package::Package;

/// The Lunite modules of this crate.
#[rustfmt::skip]
pub static PACKAGE: Package = Package::new(
    "example_check",
    env!("CARGO_PKG_VERSION"),
    &[],
    &[],
);
"#
        )
    );
    assert_eq!(text, scripts_file("example_check", &[]).ok());
}

#[test]
fn a_dependency_named_after_a_rust_keyword_is_a_raw_identifier() {
    let json = include_str!("metadata/workspace.json")
        .replace("LUNITE_VERSION", env!("CARGO_PKG_VERSION"))
        .replace("\"words\"", "\"match\"");
    let mut files = Memory::default();
    for folder in ["/project/game", "/project/check"] {
        for path in ["init.lit", "ai/init.lit", "rules.lit"] {
            files.add(folder, path, b"");
        }
    }
    files.add("/project/text", "split.lit", b"");
    let graph = ModuleGraph::from_metadata(json.as_bytes(), &mut files, &Limits::default())
        .expect("the crates make a graph");
    let text = graph.scripts_file(id(&graph, "/project/game"));
    let text = text.expect("the graph knows the crate's files");
    let line = "        Dependency::new(\"match\", &::r#match::PACKAGE),\n";
    assert!(text.contains(line), "{text}");
}

#[test]
fn a_new_crate_lists_the_files_that_hold_modules() {
    let listed = paths(&["main.lit", "b/init.lit", "lib.rs", "my-module.lit", "a.lit"]);
    let text = scripts_file("game", &listed).expect("the names are right");
    let lines: Vec<&str> = text.lines().filter(|line| line.contains("::")).collect();
    assert_eq!(
        lines,
        [
            "use lunite_package::{Module, Package};",
            "#[rustfmt::skip]",
            "pub static PACKAGE: Package = Package::new(",
            "        Module::private(\"a\", include_bytes!(\"a.lit\")),",
            "        Module::private(\"b\", include_bytes!(\"b/init.lit\")),",
        ]
    );
}

#[test]
fn a_new_crate_breaks_the_rules_that_a_graph_checks() {
    assert_eq!(
        scripts_file("string", &[]),
        Err(GraphError::Name(NameError::ReservedCrate {
            name: "string".into()
        }))
    );
    assert_eq!(
        scripts_file("my-game", &[]),
        Err(GraphError::InvalidCrateName {
            name: "my-game".into()
        })
    );
    assert_eq!(
        scripts_file("game", &paths(&["a.lit", "a/init.lit"])),
        Err(GraphError::DuplicateModule {
            name: "a".into(),
            package: "game".into()
        })
    );
    let many: Vec<String> = (0..10_001).map(|at| format!("m{at}.lit")).collect();
    assert_eq!(
        scripts_file("game", &many),
        Err(GraphError::TooManyModules {
            package: "game".into(),
            count: 10_001,
            limit: 10_000
        })
    );
    assert!(scripts_file("game", &many[1..]).is_ok());
}

#[test]
fn only_a_graph_of_files_knows_the_folder_and_the_scripts_file_of_a_crate() {
    static PACKAGE: Package = Package::new("game", "0.1.0", &[Module::exported("", b"")], &[]);
    let host = ModuleGraph::of(&[&PACKAGE]).expect("the package makes a graph");
    let game = host.package("game").expect("the graph was given the crate");
    assert_eq!(host.scripts_file(game), None);
    assert_eq!(host.package_in(Path::new("/project/game")), None);

    let tools = graph();
    let game = tools.package("game").expect("the workspace has the crate");
    assert_eq!(tools.package_in(Path::new("/project/game")), Some(game));
    assert_eq!(tools.package_in(Path::new("/project")), None);
    assert_eq!(tools.package_in(Path::new("/project/game/src")), None);
    // An ID of a larger graph names no crate of a smaller one.
    let empty = ModuleGraph::of(&[]).expect("an empty graph");
    assert_eq!(empty.scripts_file(game), None);
}
