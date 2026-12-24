//! Tests of the graph that `ModuleGraph::from_metadata` makes of the output of `cargo metadata`,
//! recorded from Cargo 1.100.1 in `metadata/workspace.json`, with its paths shortened and the
//! version of `lunite-package` left for each test to fill in. The workspace holds three script
//! crates:
//!
//! - `example-game`, whose library is `game`, which depends on `example-text` under the name
//!   `words`, and dev-depends on `example-check`;
//! - `example-text`, which exports the module `split`;
//! - `example-check`, which exports nothing but its root module.

mod memory;

use lunite_package::{
    Dependency, Limits, Module, ModuleGraph, ModuleRef, Package, PackageId, RequireError,
};

use memory::Memory;

/// The crates of the recorded workspace, as a host would hold them.
static GAME: Package = Package::new(
    "game",
    "0.3.1",
    &[
        Module::exported("", b"game"),
        Module::exported("ai", b"game ai"),
        Module::private("ai.planner", b"game ai.planner"),
        Module::exported("rules", b"game rules"),
    ],
    &[Dependency::new("words", &TEXT)],
);
static TEXT: Package = Package::new(
    "example_text",
    "1.4.0",
    &[
        Module::exported("", b"text"),
        Module::private("lexer", b"text lexer"),
        Module::exported("split", b"text split"),
    ],
    &[],
);
static CHECK: Package = Package::new(
    "example_check",
    "2.0.0",
    &[
        Module::exported("", b"check"),
        Module::private("report", b"check report"),
    ],
    &[],
);

/// The recorded output of `cargo metadata`, for this version of `lunite-package`.
fn recorded() -> String {
    include_str!("metadata/workspace.json").replace("LUNITE_VERSION", env!("CARGO_PKG_VERSION"))
}

/// The files of the recorded crates, listed in no order, with some that aren't modules.
fn files() -> Memory {
    let mut files = Memory::default();
    for (folder, path, source) in [
        ("/project/game", "scripts.rs", "not a module"),
        ("/project/game", "rules.lit", "game rules"),
        ("/project/game", "init.lit", "game"),
        ("/project/game", "ai/planner.lit", "game ai.planner"),
        ("/project/game", "main.lit", "the program"),
        ("/project/game", "lib.rs", "not a module"),
        ("/project/game", "ai/init.lit", "game ai"),
        ("/project/game", "ai/old-planner.lit", "not a module"),
        ("/project/text", "split/init.lit", "text split"),
        ("/project/text", "lexer.lit", "text lexer"),
        ("/project/text", "init.lit", "text"),
        ("/project/check", "init.lit", "check"),
        ("/project/check", "report.lit", "check report"),
    ] {
        files.add(folder, path, source.as_bytes());
    }
    files
}

/// The graph of the recorded workspace.
fn graph() -> ModuleGraph {
    ModuleGraph::from_metadata(recorded().as_bytes(), &mut files(), &Limits::default())
        .expect("the recorded crates make a graph")
}

/// The ID of the crate `name`, which was given to `graph`.
fn id(graph: &ModuleGraph, name: &str) -> PackageId {
    graph.package(name).expect("the graph was given the crate")
}

/// The crate and the source of a module that was found, or the error.
fn found(
    graph: &ModuleGraph,
    module: Result<ModuleRef<'_>, RequireError>,
) -> Result<(String, String, Vec<u8>), RequireError> {
    module.map(|module| {
        let package = graph.package_name(module.package());
        (
            package.expect("the graph holds the crate").to_owned(),
            module.name().to_owned(),
            module.source().to_vec(),
        )
    })
}

#[test]
fn recorded_workspace_gives_the_graph_of_its_packages() {
    let recorded = graph();
    let host = ModuleGraph::of(&[&CHECK, &GAME, &TEXT]).expect("the packages make a graph");
    let mut questions = Vec::new();
    for namespace in [
        "game",
        "words",
        "example_text",
        "example_check",
        "check",
        "json",
    ] {
        questions.push(namespace.to_owned());
        for module in [
            "",
            "ai",
            "ai.planner",
            "rules",
            "split",
            "lexer",
            "report",
            "main",
        ] {
            questions.push(format!("{namespace}.{module}"));
        }
    }
    for name in &questions {
        assert_eq!(
            found(&recorded, recorded.resolve_outside(name)),
            found(&host, host.resolve_outside(name)),
            "`{name}` from outside every crate"
        );
        for from in ["game", "example_text", "example_check"] {
            assert_eq!(
                found(&recorded, recorded.resolve(id(&recorded, from), name)),
                found(&host, host.resolve(id(&host, from), name)),
                "`{name}` from `{from}`"
            );
        }
    }
    assert_eq!(recorded.package("lunite_package"), None);
}

#[test]
fn a_crate_finds_a_dependency_under_the_name_it_gives_it() {
    let graph = graph();
    let game = id(&graph, "game");
    let split = graph
        .resolve(game, "words.split")
        .expect("an exported module");
    assert_eq!(split.package(), id(&graph, "example_text"));
    assert_eq!(split.name(), "split");
    assert_eq!(split.source(), b"text split");
    assert_eq!(
        graph.resolve(game, "example_text"),
        Err(RequireError::UnknownCrate {
            name: "example_text".into(),
            from: Some("game".into()),
        })
    );
}

#[test]
fn only_the_scripts_of_tests_and_examples_find_a_dev_dependency() {
    let graph = graph();
    let game = id(&graph, "game");
    let check = graph
        .resolve_in_tests(game, "example_check")
        .expect("a dev-dependency's root module");
    assert_eq!(check.source(), b"check");
    let error = graph
        .resolve(game, "example_check")
        .expect_err("a dev-dependency");
    assert_eq!(error.to_string(), "module 'example_check' not found");
    assert_eq!(
        error.hint().as_deref(),
        Some(
            "add the script crate `example_check` to `[dependencies]` in the `Cargo.toml` of `game`"
        )
    );
}

#[test]
fn scripts_of_tests_see_their_crate_as_a_dependent_does() {
    let graph = graph();
    let game = id(&graph, "game");
    for (name, source) in [
        ("game", &b"game"[..]),
        ("game.rules", b"game rules"),
        ("words", b"text"),
        ("words.split", b"text split"),
    ] {
        let module = graph.resolve_in_tests(game, name).expect(name);
        assert_eq!(module.source(), source, "{name}");
    }
    for (name, package) in [
        ("game.ai.planner", "game"),
        ("words.lexer", "example_text"),
        ("example_check.report", "example_check"),
    ] {
        assert_eq!(
            graph.resolve_in_tests(game, name),
            Err(RequireError::Private {
                name: name.into(),
                package: package.into(),
            })
        );
    }
    assert_eq!(
        graph.resolve_in_tests(game, "game.main"),
        Err(RequireError::UnknownModule {
            name: "game.main".into(),
            package: "game".into(),
        })
    );
}

#[test]
fn scripts_of_tests_get_a_hint_to_add_a_dev_dependency() {
    let graph = graph();
    let game = id(&graph, "game");
    let error = graph
        .resolve_in_tests(game, "json.stream")
        .expect_err("no crate has the name");
    assert_eq!(
        error,
        RequireError::UnknownDevCrate {
            name: "json.stream".into(),
            from: "game".into(),
        }
    );
    assert_eq!(error.to_string(), "module 'json.stream' not found");
    assert_eq!(
        error.hint().as_deref(),
        Some("add the script crate `json` to `[dev-dependencies]` in the `Cargo.toml` of `game`")
    );
    let error = graph
        .resolve_in_tests(game, "string")
        .expect_err("a library's name");
    assert_eq!(error.hint(), None);
}

#[test]
fn a_graph_without_the_crate_of_the_tests_finds_nothing_for_them() {
    let larger = graph();
    let other = ModuleGraph::of(&[]).expect("an empty graph");
    assert_eq!(
        other.resolve_in_tests(id(&larger, "game"), "game"),
        Err(RequireError::UnknownCrate {
            name: "game".into(),
            from: None,
        })
    );
}

#[test]
fn a_module_of_the_host_may_not_hide_a_dev_dependency() {
    let error = graph()
        .check_host_module("example_check.extra")
        .expect_err("the module hides a crate");
    // The graph finds `game`, the first member of the workspace, before the crate itself.
    assert_eq!(
        error.to_string(),
        "the dependency `example_check` of the crate `game` shares its name with the host's module \
         `example_check.extra`"
    );
}
