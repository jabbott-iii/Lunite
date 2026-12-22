//! Tests of the module graph: what each name in `require` means to a crate and to code outside
//! every crate, which names are refused and with what message and hint, and which packages make no
//! graph. The `static`s here stand for script crates.

use std::num::NonZeroU32;

use lunite_package::{
    Dependency, GraphError, Module, ModuleGraph, ModuleRef, NameError, Package, PackageId,
    RequireError,
};

/// A crate with a root module, a private module, and exported ones, one of them in a folder.
static JSON: Package = Package::new(
    "json",
    "1.4.0",
    &[
        Module::exported("", b"json 1.4.0"),
        Module::private("lexer", b"json 1.4.0 lexer"),
        Module::exported("stream", b"json 1.4.0 stream"),
        Module::private("stream.buffer", b"json 1.4.0 stream.buffer"),
    ],
    &[],
);

/// An incompatible version of [`JSON`], which exports what the other keeps private.
static JSON_2: Package = Package::new(
    "json",
    "2.0.0",
    &[
        Module::exported("", b"json 2.0.0"),
        Module::exported("lexer", b"json 2.0.0 lexer"),
    ],
    &[],
);

/// A crate without a root module, which depends on the newer version.
static UTIL: Package = Package::new(
    "util",
    "0.2.0",
    &[Module::exported("text", b"util text")],
    &[Dependency::new("json", &JSON_2)],
);

static GAME: Package = Package::new(
    "game",
    "0.3.1",
    &[
        Module::exported("", b"game"),
        Module::private("ai.planner", b"game ai.planner"),
        Module::exported("rules", b"game rules"),
    ],
    &[
        Dependency::new("json", &JSON),
        Dependency::new("util", &UTIL),
    ],
);

/// Makes the graph of `packages`, which must be valid.
fn graph(packages: &[&'static Package]) -> ModuleGraph {
    ModuleGraph::of(packages).expect("the packages make a graph")
}

/// The graph of [`GAME`], with its ID.
fn game() -> (ModuleGraph, PackageId) {
    let graph = graph(&[&GAME]);
    let id = graph
        .package("game")
        .expect("the graph was given the crate");
    (graph, id)
}

/// The error of `packages`, which must make no graph.
fn refused(packages: &[&'static Package]) -> GraphError {
    ModuleGraph::of(packages).expect_err("the packages make no graph")
}

/// Checks that a lookup failed with `error`, `message`, and `hint`.
#[track_caller]
fn fails(
    found: Result<ModuleRef<'_>, RequireError>,
    error: &RequireError,
    message: &str,
    hint: Option<&str>,
) {
    let found = found.expect_err("the name means no module");
    assert_eq!(&found, error);
    assert_eq!(found.to_string(), message);
    assert_eq!(found.hint().as_deref(), hint);
}

fn unknown_crate(name: &str, from: Option<&str>) -> RequireError {
    RequireError::UnknownCrate {
        name: name.into(),
        from: from.map(str::to_owned),
    }
}

fn unknown_module(name: &str, package: &str) -> RequireError {
    RequireError::UnknownModule {
        name: name.into(),
        package: package.into(),
    }
}

fn private(name: &str, package: &str) -> RequireError {
    RequireError::Private {
        name: name.into(),
        package: package.into(),
    }
}

#[test]
fn crate_requires_all_of_its_own_modules() {
    let (graph, game) = game();
    for (name, inside, source) in [
        ("game", "", &b"game"[..]),
        ("game.ai.planner", "ai.planner", b"game ai.planner"),
        ("game.rules", "rules", b"game rules"),
    ] {
        let module = graph.resolve(game, name).expect("the module is there");
        assert_eq!(
            (module.package(), module.name(), module.source()),
            (game, inside, source)
        );
    }
}

#[test]
fn crate_requires_the_root_and_exported_modules_of_a_dependency() {
    let (graph, game) = game();
    let json = graph.resolve(game, "json").expect("the root is there");
    let stream = graph
        .resolve(game, "json.stream")
        .expect("the module is exported");
    assert_eq!((json.name(), json.source()), ("", &b"json 1.4.0"[..]));
    assert_eq!(
        (stream.name(), stream.source()),
        ("stream", &b"json 1.4.0 stream"[..])
    );
    assert_eq!(json.package(), stream.package());
    assert_ne!(json.package(), game);
}

#[test]
fn private_module_of_a_dependency_is_refused() {
    let (graph, game) = game();
    fails(
        graph.resolve(game, "json.lexer"),
        &private("json.lexer", "json"),
        "module 'json.lexer' is private to crate 'json'",
        None,
    );
}

#[test]
fn exporting_a_module_exports_none_of_the_modules_in_its_folder() {
    let (graph, game) = game();
    fails(
        graph.resolve(game, "json.stream.buffer"),
        &private("json.stream.buffer", "json"),
        "module 'json.stream.buffer' is private to crate 'json'",
        None,
    );
}

#[test]
fn name_that_is_no_namespace_gives_a_hint_with_the_manifest_to_change() {
    let (graph, game) = game();
    fails(
        graph.resolve(game, "http.client"),
        &unknown_crate("http.client", Some("game")),
        "module 'http.client' not found",
        Some("add the script crate `http` to `[dependencies]` in the `Cargo.toml` of `game`"),
    );
}

#[test]
fn crate_reaches_no_dependency_of_a_dependency_and_no_dependent() {
    static OUTER: Package = Package::new("outer", "0.1.0", &[], &[Dependency::new("game", &GAME)]);
    let graph = graph(&[&OUTER]);
    let outer = graph.package("outer").expect("the crate was given");
    fails(
        graph.resolve(outer, "util.text"),
        &unknown_crate("util.text", Some("outer")),
        "module 'util.text' not found",
        Some("add the script crate `util` to `[dependencies]` in the `Cargo.toml` of `outer`"),
    );
    let game = graph
        .resolve(outer, "game")
        .expect("a dependency")
        .package();
    fails(
        graph.resolve(game, "outer"),
        &unknown_crate("outer", Some("game")),
        "module 'outer' not found",
        Some("add the script crate `outer` to `[dependencies]` in the `Cargo.toml` of `game`"),
    );
}

#[test]
fn module_a_crate_lacks_gives_a_hint_with_the_crate() {
    let (graph, game) = game();
    fails(
        graph.resolve(game, "json.sream"),
        &unknown_module("json.sream", "json"),
        "module 'json.sream' not found",
        Some("the crate `json` has no module `sream`"),
    );
    fails(
        graph.resolve(game, "game.ai"),
        &unknown_module("game.ai", "game"),
        "module 'game.ai' not found",
        Some("the crate `game` has no module `ai`"),
    );
}

#[test]
fn crate_without_a_root_module_gives_a_hint_with_the_file() {
    let (graph, game) = game();
    fails(
        graph.resolve(game, "util"),
        &unknown_module("util", "util"),
        "module 'util' not found",
        Some("the crate `util` has no root module, `src/init.lua`"),
    );
    assert!(graph.resolve(game, "util.text").is_ok());
}

#[test]
fn names_that_no_crate_or_module_can_have_give_no_hint() {
    let (graph, game) = game();
    for name in [
        "",
        ".",
        ".json",
        "my-crate",
        "my-crate.a",
        "caf\u{e9}",
        "string",
        "a\nb",
    ] {
        fails(
            graph.resolve(game, name),
            &unknown_crate(name, Some("game")),
            &format!("module '{name}' not found"),
            None,
        );
    }
    for name in [
        "json.",
        "json..",
        "json..stream",
        "json.stream.",
        "json.my-module",
    ] {
        fails(
            graph.resolve(game, name),
            &unknown_module(name, "json"),
            &format!("module '{name}' not found"),
            None,
        );
    }
}

#[test]
fn two_versions_of_a_crate_are_two_crates_and_each_dependent_gets_its_own() {
    let (graph, game) = game();
    let old = graph.resolve(game, "json").expect("the older version");
    let util = graph.resolve(game, "util.text").expect("a dependency");
    let new = graph
        .resolve(util.package(), "json")
        .expect("the newer version");

    assert_eq!(old.source(), b"json 1.4.0");
    assert_eq!(new.source(), b"json 2.0.0");
    assert_ne!(old.package(), new.package());
    assert_eq!(
        format!("{graph:?}"),
        "ModuleGraph { packages: [\"game\", \"json\", \"util\", \"json\"] }"
    );

    // What a version exports is its own choice.
    assert!(graph.resolve(util.package(), "json.lexer").is_ok());
    assert_eq!(
        graph.resolve(game, "json.lexer"),
        Err(private("json.lexer", "json"))
    );
}

#[test]
fn crates_that_share_a_dependency_share_its_modules() {
    static LEFT: Package = Package::new("left", "0.1.0", &[], &[Dependency::new("json", &JSON)]);
    static RIGHT: Package = Package::new("right", "0.1.0", &[], &[Dependency::new("data", &JSON)]);
    let graph = graph(&[&LEFT, &RIGHT]);
    let from = |name| graph.package(name).expect("the crate was given");
    assert_eq!(
        graph.resolve(from("left"), "json.stream"),
        graph.resolve(from("right"), "data.stream")
    );
}

#[test]
fn renamed_dependency_is_reached_by_its_new_name_alone() {
    static APP: Package = Package::new("app", "0.1.0", &[], &[Dependency::new("data", &JSON)]);
    let graph = graph(&[&APP]);
    let app = graph.package("app").expect("the crate was given");
    let root = graph.resolve(app, "data").expect("the renamed crate");
    assert_eq!(root.source(), b"json 1.4.0");
    fails(
        graph.resolve(app, "data.lexer"),
        &private("data.lexer", "json"),
        "module 'data.lexer' is private to crate 'json'",
        None,
    );
    assert_eq!(
        graph.resolve(app, "json"),
        Err(unknown_crate("json", Some("app")))
    );
    // Inside the crate, its own name is still the one its author gave it.
    assert!(graph.resolve(root.package(), "json.lexer").is_ok());
    assert_eq!(
        graph.resolve(root.package(), "data"),
        Err(unknown_crate("data", Some("json")))
    );
}

#[test]
fn root_module_marked_private_is_still_reached_by_dependents() {
    static INNER: Package = Package::new("inner", "0.1.0", &[Module::private("", b"root")], &[]);
    static APP: Package = Package::new("app", "0.1.0", &[], &[Dependency::new("inner", &INNER)]);
    let graph = graph(&[&APP]);
    let app = graph.package("app").expect("the crate was given");
    let root = graph
        .resolve(app, "inner")
        .expect("a root module is never private");
    assert_eq!(root.source(), b"root");
}

#[test]
fn code_outside_every_crate_requires_what_the_given_crates_export() {
    let graph = graph(&[&GAME, &UTIL]);
    let source = |name| graph.resolve_outside(name).map(|module| module.source());
    assert_eq!(source("game"), Ok(&b"game"[..]));
    assert_eq!(source("game.rules"), Ok(&b"game rules"[..]));
    assert_eq!(source("util.text"), Ok(&b"util text"[..]));
    fails(
        graph.resolve_outside("game.ai.planner"),
        &private("game.ai.planner", "game"),
        "module 'game.ai.planner' is private to crate 'game'",
        None,
    );
    fails(
        graph.resolve_outside("game.rulez"),
        &unknown_module("game.rulez", "game"),
        "module 'game.rulez' not found",
        Some("the crate `game` has no module `rulez`"),
    );
}

#[test]
fn code_outside_every_crate_reaches_no_dependency() {
    let (graph, _) = game();
    fails(
        graph.resolve_outside("json"),
        &unknown_crate("json", None),
        "module 'json' not found",
        Some("add the script crate `json` to the host's `Cargo.toml` and to its module graph"),
    );
    assert_eq!(graph.package("json"), None);
}

#[test]
fn package_given_twice_counts_once() {
    let graph = graph(&[&JSON, &JSON]);
    assert_eq!(format!("{graph:?}"), "ModuleGraph { packages: [\"json\"] }");
}

#[test]
fn package_given_and_depended_on_is_one_crate() {
    let graph = graph(&[&JSON, &GAME]);
    let game = graph.package("game").expect("the crate was given");
    let json = graph.package("json").expect("the crate was given");
    let root = graph.resolve(game, "json").expect("a dependency");
    assert_eq!(root.package(), json);
}

#[test]
fn graph_of_no_packages_holds_nothing() {
    let graph = graph(&[]);
    assert_eq!(format!("{graph:?}"), "ModuleGraph { packages: [] }");
    assert_eq!(graph.package(""), None);
    assert_eq!(
        graph.resolve_outside("game"),
        Err(unknown_crate("game", None))
    );
}

#[test]
fn id_that_a_smaller_graph_lacks_resolves_nothing() {
    let (larger, game) = game();
    let id = larger
        .resolve(game, "json")
        .expect("a dependency")
        .package();
    fails(
        graph(&[&JSON]).resolve(id, "json"),
        &unknown_crate("json", None),
        "module 'json' not found",
        Some("add the script crate `json` to the host's `Cargo.toml` and to its module graph"),
    );
}

#[test]
fn packages_that_depend_on_each_other_make_a_graph() {
    static PING: Package = Package::new(
        "ping",
        "0.1.0",
        &[Module::private("own", b"ping own")],
        &[Dependency::new("pong", &PONG), Dependency::new("me", &PING)],
    );
    static PONG: Package = Package::new(
        "pong",
        "0.1.0",
        &[Module::exported("", b"pong")],
        &[Dependency::new("ping", &PING)],
    );
    let graph = graph(&[&PING]);
    let ping = graph.package("ping").expect("the crate was given");
    let pong = graph.resolve(ping, "pong").expect("a dependency");
    assert_eq!(pong.source(), b"pong");
    assert_eq!(
        graph.resolve(pong.package(), "ping.own"),
        Err(private("ping.own", "ping"))
    );
    // A crate that reaches itself by another name still sees its own private modules.
    assert_eq!(
        graph.resolve(ping, "me.own"),
        graph.resolve(ping, "ping.own")
    );
}

#[test]
fn refuses_a_reserved_name_anywhere_in_the_graph() {
    static STRING: Package = Package::new("string", "0.1.0", &[], &[]);
    static MIDDLE: Package = Package::new("mid", "0.1.0", &[], &[Dependency::new("s", &STRING)]);
    static TOP: Package = Package::new("top", "0.1.0", &[], &[Dependency::new("mid", &MIDDLE)]);
    let error = refused(&[&TOP]);
    let reserved = NameError::ReservedCrate {
        name: "string".into(),
    };
    assert_eq!(error, GraphError::Name(reserved.clone()));
    assert_eq!(error.to_string(), reserved.to_string());
    assert_eq!(error.hint(), Some(reserved.hint()));

    static TABLE: Package = Package::new("app", "0.1.0", &[], &[Dependency::new("table", &JSON)]);
    assert_eq!(
        refused(&[&TABLE]),
        GraphError::Name(NameError::ReservedDependency {
            name: "table".into(),
            dependent: "app".into()
        })
    );
}

/// Checks that `package` alone is refused with `error` and `message`, and without a hint.
#[track_caller]
fn refuses(package: &'static Package, error: &GraphError, message: &str) {
    let found = refused(&[package]);
    assert_eq!(&found, error);
    assert_eq!(found.to_string(), message);
    assert_eq!(found.hint(), None);
}

#[test]
fn refuses_a_crate_whose_name_is_no_lua_name() {
    static DASH: Package = Package::new("my-crate", "0.1.0", &[], &[]);
    static DOT: Package = Package::new("a.b", "0.1.0", &[], &[]);
    static EMPTY: Package = Package::new("", "0.1.0", &[], &[]);
    for (package, name) in [(&DASH, "my-crate"), (&DOT, "a.b"), (&EMPTY, "")] {
        refuses(
            package,
            &GraphError::InvalidCrateName { name: name.into() },
            &format!("the crate name `{name}` isn't a Lua name"),
        );
    }
}

#[test]
fn refuses_a_dependency_whose_name_is_no_lua_name() {
    static APP: Package = Package::new("app", "0.1.0", &[], &[Dependency::new("my-json", &JSON)]);
    refuses(
        &APP,
        &GraphError::InvalidDependencyName {
            name: "my-json".into(),
            dependent: "app".into(),
        },
        "the dependency name `my-json` of the crate `app` isn't a Lua name",
    );
}

#[test]
fn refuses_a_module_whose_name_breaks_the_rules() {
    static DASH: Package = Package::new("app", "0.1.0", &[Module::exported("a.b-c", b"")], &[]);
    static DOTS: Package = Package::new("app", "0.1.0", &[Module::private("a..b", b"")], &[]);
    static END: Package = Package::new("app", "0.1.0", &[Module::private("a.", b"")], &[]);
    for (package, name) in [(&DASH, "a.b-c"), (&DOTS, "a..b"), (&END, "a.")] {
        refuses(
            package,
            &GraphError::InvalidModuleName {
                name: name.into(),
                package: "app".into(),
            },
            &format!(
                "the module name `{name}` of the crate `app` isn't made of Lua names joined by dots"
            ),
        );
    }
}

#[test]
fn refuses_two_modules_of_one_name() {
    static NAMED: Package = Package::new(
        "app",
        "0.1.0",
        &[
            Module::exported("a", b"a.lua"),
            Module::private("a", b"a/init.lua"),
        ],
        &[],
    );
    static ROOT: Package = Package::new(
        "app",
        "0.1.0",
        &[Module::exported("", b"1"), Module::exported("", b"2")],
        &[],
    );
    for (package, name, message) in [
        (&NAMED, "a", "the crate `app` holds two modules named `a`"),
        (&ROOT, "", "the crate `app` holds two root modules"),
    ] {
        refuses(
            package,
            &GraphError::DuplicateModule {
                name: name.into(),
                package: "app".into(),
            },
            message,
        );
    }
}

#[test]
fn refuses_a_crate_that_uses_one_name_for_two_crates() {
    static TWICE: Package = Package::new(
        "app",
        "0.1.0",
        &[],
        &[
            Dependency::new("json", &JSON),
            Dependency::new("json", &JSON_2),
        ],
    );
    refuses(
        &TWICE,
        &GraphError::DuplicateNamespace {
            name: "json".into(),
            package: "app".into(),
        },
        "the crate `app` uses the name `json` for two crates",
    );

    // A new version of a crate can build on the old one, but only under another name.
    static NEXT: Package = Package::new("json", "3.0.0", &[], &[Dependency::new("json", &JSON_2)]);
    refuses(
        &NEXT,
        &GraphError::DuplicateNamespace {
            name: "json".into(),
            package: "json".into(),
        },
        "the crate `json` uses the name `json` for two crates",
    );
    static RENAMED: Package =
        Package::new("json", "3.0.0", &[], &[Dependency::new("json_2", &JSON_2)]);
    assert!(ModuleGraph::of(&[&RENAMED]).is_ok());
}

#[test]
fn refuses_two_given_crates_of_one_name() {
    let error = refused(&[&JSON, &JSON_2]);
    assert_eq!(
        error,
        GraphError::DuplicatePackage {
            name: "json".into()
        }
    );
    assert_eq!(
        error.to_string(),
        "two different crates given to the graph are named `json`"
    );
    assert_eq!(error.hint(), None);
}

#[test]
fn package_name_is_the_crates_own() {
    let (graph, game) = game();
    assert_eq!(graph.package_name(game), Some("game"));
    // Whatever name a dependent gives the crate, and for both versions.
    for (dependency, name) in [("json", "json"), ("util.text", "util")] {
        let id = graph
            .resolve(game, dependency)
            .expect("a dependency")
            .package();
        assert_eq!(graph.package_name(id), Some(name));
    }
    assert_eq!(graph.package_name(NonZeroU32::MAX.into()), None);
    assert_eq!(
        ModuleGraph::of(&[]).map(|none| none.package_name(game).is_none()),
        Ok(true)
    );
}

#[test]
fn id_converts_into_a_number_and_back() {
    let (graph, game) = game();
    // The graph numbers its crates from 1: the crate it was given, then those it depends on.
    let json = graph.resolve(game, "json").expect("a dependency").package();
    let util = graph
        .resolve(game, "util.text")
        .expect("a dependency")
        .package();
    let numbers = [game, json, util].map(NonZeroU32::from);
    assert_eq!(numbers.map(NonZeroU32::get), [1, 2, 3]);
    assert_eq!(numbers.map(PackageId::from), [game, json, util]);
    assert_eq!(format!("{util:?}"), "PackageId(2)");
}

/// Checks that `graph` refuses the host's module `module` with `error`, `message`, and `hint`.
#[track_caller]
fn hides(graph: &ModuleGraph, module: &str, error: NameError, message: &str, hint: &str) {
    assert_eq!(graph.check_host_module(module), Err(error.clone()));
    assert_eq!(error.to_string(), message);
    assert_eq!(error.hint(), hint);
}

#[test]
fn hosts_module_with_a_crates_name_is_refused() {
    let (graph, _) = game();
    let hint = "rename the host's module, or the crate's library, with `name` under `[lib]` in \
                its `Cargo.toml`";
    for module in ["game", "game.engine", "game.rules", "game."] {
        hides(
            &graph,
            module,
            NameError::HostCrate {
                name: "game".into(),
                module: module.into(),
            },
            &format!("the crate `game` shares its name with the host's module `{module}`"),
            hint,
        );
    }
}

#[test]
fn hosts_module_with_a_dependencys_name_is_refused() {
    let hint = "rename the host's module, or the dependency in `Cargo.toml`: change its key under \
                `[dependencies]`, and give the package's own name with `package`";
    // A crate that isn't given to the graph is a dependency first.
    let (graph, _) = game();
    for module in ["json", "json.fast"] {
        hides(
            &graph,
            module,
            NameError::HostDependency {
                name: "json".into(),
                dependent: "game".into(),
                module: module.into(),
            },
            &format!(
                "the dependency `json` of the crate `game` shares its name with the host's \
                 module `{module}`"
            ),
            hint,
        );
    }
    // The new name of a dependency of a dependency, which is no crate's own.
    static RENAMES: Package =
        Package::new("renames", "1.0.0", &[], &[Dependency::new("codec", &JSON)]);
    static USER: Package = Package::new(
        "user",
        "1.0.0",
        &[],
        &[Dependency::new("renames", &RENAMES)],
    );
    let graph = ModuleGraph::of(&[&USER]).expect("a graph");
    hides(
        &graph,
        "codec",
        NameError::HostDependency {
            name: "codec".into(),
            dependent: "renames".into(),
            module: "codec".into(),
        },
        "the dependency `codec` of the crate `renames` shares its name with the host's module \
         `codec`",
        hint,
    );
}

#[test]
fn hosts_module_with_any_other_name_is_free() {
    let (graph, _) = game();
    for module in [
        "",
        ".",
        ".game",
        "games",
        "Game",
        "engine",
        "engine.json",
        "rules",
    ] {
        assert_eq!(graph.check_host_module(module), Ok(()), "{module}");
    }
    assert_eq!(
        ModuleGraph::of(&[]).map(|none| none.check_host_module("game")),
        Ok(Ok(()))
    );
}

#[test]
fn debug_text_of_a_module_gives_its_length() {
    let (graph, game) = game();
    let module = graph.resolve(game, "game.rules").expect("its own module");
    assert_eq!(
        format!("{module:?}"),
        "ModuleRef { package: PackageId(0), name: \"rules\", len: 10 }"
    );
}

#[test]
fn copy_of_a_graph_gives_the_same_modules() {
    let (graph, game) = game();
    let copy = graph.clone();
    assert_eq!(copy.resolve(game, "json"), graph.resolve(game, "json"));
}

#[test]
fn graph_can_be_shared_between_threads() {
    fn shared<T: Send + Sync>(_: &T) {}
    shared(&game().0);
}
