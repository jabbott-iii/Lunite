//! What each name means to the scripts of a crate and of its dependency, as text. A test of
//! `tests/crates.rs` calls [`describe`] with the graph that the tools build, and compiles this file
//! into a host that calls it with the graph of the crate's `PACKAGE`.

use lunite_package::ModuleGraph;

/// Describes `graph`, which was given the crate `game`, whose dependency is named `match`.
pub(crate) fn describe(graph: &ModuleGraph) -> String {
    let game = graph.package("game").expect("the graph was given `game`");
    let text = graph
        .resolve(game, "match")
        .expect("`game` depends on the crate")
        .package();
    let mut description = String::new();
    for (from, package) in [
        ("outside", None),
        ("game", Some(game)),
        ("text", Some(text)),
    ] {
        for name in [
            "game",
            "game.ai",
            "game.ai.planner",
            "game.main",
            "match",
            "match.split",
            "match.lexer",
            "example_text",
            "example_text.lexer",
            "string",
        ] {
            let found = match package {
                None => graph.resolve_outside(name),
                Some(package) => graph.resolve(package, name),
            };
            let meaning = match found {
                Ok(module) => format!(
                    "{:?} of {:?}, which holds {:?}",
                    module.name(),
                    graph.package_name(module.package()),
                    String::from_utf8_lossy(module.source())
                ),
                Err(error) => format!("{error:?}"),
            };
            description.push_str(&format!("{name} from {from}: {meaning}\n"));
        }
    }
    description
}
