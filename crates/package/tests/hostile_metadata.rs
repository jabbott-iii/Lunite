//! Hostile output of `cargo metadata`, and script crates that break a rule: each `M` diagnostic
//! with its code, message, hint, and place, each limit at its value and one past it, JSON that
//! Cargo never prints, and files that can't be read.

mod memory;

use std::fmt::Write as _;
use std::io;
use std::path::Path;

use lunite_package::{
    Files, GraphError, Limits, ManifestError, ManifestErrorKind, MetadataError, ModuleGraph,
};

use memory::Memory;

/// The version of `lunite-package`, which the crates depend on.
const VERSION: &str = env!("CARGO_PKG_VERSION");

/// A package to list in the JSON.
#[derive(Clone)]
struct Crate {
    /// The package's name, which is also its ID, and the name of its folder in the root folder.
    name: String,
    version: String,
    /// The JSON of the package's `targets`.
    targets: String,
    /// The JSON of the package's `metadata`.
    metadata: String,
    dependencies: Vec<Need>,
}

/// A dependency of a [`Crate`].
#[derive(Clone)]
struct Need {
    /// The name of the package depended on.
    package: String,
    /// The JSON of the key that `Cargo.toml` gives it, if that isn't the package's name.
    rename: String,
    /// The JSON of its kind, of the platforms it is limited to, and of whether it is optional.
    kind: &'static str,
    target: &'static str,
    optional: bool,
    /// The name that Rust code uses, or `None` for a dependency that Cargo chose no package for.
    resolved: Option<String>,
}

/// Makes a script crate named `name`, whose library has the same name, that depends on
/// `lunite-package`.
fn script(name: &str) -> Crate {
    Crate {
        name: name.to_owned(),
        version: "1.0.0".to_owned(),
        targets: format!(r#"[{{"kind": ["lib"], "name": "{name}"}}]"#),
        metadata: r#"{"lunite": {}}"#.to_owned(),
        dependencies: vec![need("lunite-package", "lunite_package")],
    }
}

/// Makes a plain dependency on `package`, which Rust code calls `name`.
fn need(package: &str, name: &str) -> Need {
    Need {
        package: package.to_owned(),
        rename: "null".to_owned(),
        kind: "null",
        target: "null",
        optional: false,
        resolved: Some(name.to_owned()),
    }
}

impl Need {
    /// Gives the dependency the key `key` in `Cargo.toml`.
    fn renamed(mut self, key: &str) -> Self {
        self.rename = format!("\"{key}\"");
        self
    }

    fn dev(mut self) -> Self {
        self.kind = r#""dev""#;
        self
    }
}

/// Writes the JSON of a workspace whose members are the first `members` of `crates`. It also lists
/// `lunite-package`, unless `crates` has a package of that name.
fn json(crates: &[Crate], members: usize) -> String {
    let mut crates = crates.to_vec();
    let lunite = "lunite-package";
    if crates.iter().all(|package| package.name != lunite) {
        crates.push(Crate {
            version: VERSION.to_owned(),
            metadata: "null".to_owned(),
            dependencies: Vec::new(),
            ..script(lunite)
        });
    }
    let (mut packages, mut nodes, mut ids) = (String::new(), String::new(), String::new());
    for (place, package) in crates.iter().enumerate() {
        let comma = if place == 0 { "" } else { ", " };
        let Crate {
            name,
            version,
            targets,
            metadata,
            dependencies,
        } = package;
        let (mut declared, mut resolved) = (Vec::new(), Vec::new());
        for need in dependencies {
            let Need {
                package,
                rename,
                kind,
                target,
                optional,
                ..
            } = need;
            declared.push(format!(
                r#"{{"name": "{package}", "rename": {rename}, "kind": {kind}, "target": {target},
                    "optional": {optional}}}"#
            ));
            resolved.extend(need.resolved.as_ref().map(|name| {
                format!(
                    r#"{{"name": "{name}", "pkg": "{package}",
                        "dep_kinds": [{{"kind": {kind}, "target": {target}}}]}}"#
                )
            }));
        }
        let (declared, resolved) = (declared.join(", "), resolved.join(", "));
        write!(
            packages,
            r#"{comma}{{"id": "{name}", "name": "{name}", "version": "{version}",
                "manifest_path": "/{name}/Cargo.toml", "targets": {targets},
                "metadata": {metadata}, "dependencies": [{declared}]}}"#
        )
        .expect("a string takes any text");
        write!(nodes, r#"{comma}{{"id": "{name}", "deps": [{resolved}]}}"#)
            .expect("a string takes any text");
        if place < members {
            write!(ids, r#"{comma}"{name}""#).expect("a string takes any text");
        }
    }
    format!(
        r#"{{"packages": [{packages}], "workspace_members": [{ids}],
            "resolve": {{"nodes": [{nodes}]}}}}"#
    )
}

/// The files of `crates`, each with a root module.
fn files(crates: &[Crate]) -> Memory {
    let mut files = Memory::default();
    for package in crates {
        files.add(&format!("/{}", package.name), "init.lit", b"");
    }
    files
}

/// Makes the graph of a workspace whose first crate is its one member.
fn graph(crates: &[Crate]) -> Result<ModuleGraph, MetadataError> {
    let json = json(crates, 1);
    ModuleGraph::from_metadata(json.as_bytes(), &mut files(crates), &Limits::default())
}

/// The diagnostic that `result` must be.
fn diagnostic(result: Result<ModuleGraph, MetadataError>) -> ManifestError {
    match result {
        Err(MetadataError::Manifest(error)) => *error,
        other => panic!("not a diagnostic: {other:?}"),
    }
}

/// Checks the code, the message, the hint, and the key of `error`, which must be about the
/// `Cargo.toml` of the crate `package`.
#[track_caller]
fn check(
    error: &ManifestError,
    package: &str,
    code: u16,
    message: &str,
    hint: Option<&str>,
    key: &[&str],
) {
    assert_eq!(error.to_string(), message);
    assert_eq!(error.code(), code, "{message}");
    assert_eq!(error.hint().as_deref(), hint, "{message}");
    assert_eq!(error.key(), key, "{message}");
    let manifest = format!("/{package}/Cargo.toml");
    assert_eq!(error.manifest(), Path::new(&manifest), "{message}");
}

#[test]
fn an_unknown_key_names_the_one_that_exists() {
    for key in ["export", "include", ""] {
        let mut game = script("game");
        game.metadata = format!(r#"{{"lunite": {{"exports": [], "{key}": ["ai"]}}}}"#);
        let error = diagnostic(graph(&[game]));
        check(
            &error,
            "game",
            1,
            &format!("unknown key `{key}` in `[package.metadata.lunite]`"),
            Some("the table's only key is `exports`"),
            &["package", "metadata", "lunite", key],
        );
        assert_eq!(
            error.kind(),
            &ManifestErrorKind::UnknownKey { key: key.into() }
        );
    }
}

#[test]
fn a_table_of_another_type_is_refused() {
    for table in ["true", "null", "3", r#""exports""#, r#"["exports"]"#] {
        let mut game = script("game");
        game.metadata = format!(r#"{{"lunite": {table}}}"#);
        check(
            &diagnostic(graph(&[game])),
            "game",
            2,
            "`[package.metadata.lunite]` isn't a table",
            None,
            &["package", "metadata", "lunite"],
        );
    }
}

#[test]
fn exports_that_are_not_an_array_of_strings_are_refused() {
    for exports in [r#""ai""#, "null", r#"{"ai": true}"#, r#"["init", 3]"#] {
        let mut game = script("game");
        game.metadata = format!(r#"{{"lunite": {{"exports": {exports}}}}}"#);
        check(
            &diagnostic(graph(&[game])),
            "game",
            2,
            "`exports` isn't an array of module names",
            None,
            &["package", "metadata", "lunite", "exports"],
        );
    }
}

#[test]
fn an_export_that_names_no_module_is_refused() {
    let names_a_file = "a module's name is made of Lua names joined by dots, such as `ai.planner` \
                        for `src/ai/planner.lit`";
    for (name, hint) in [
        (
            "ai.old",
            "add the file `src/ai/old.lit`, or take the name out of `exports`",
        ),
        (
            "main",
            "add the file `src/main/init.lit`, or take the name out of `exports`",
        ),
        (
            "ai.init",
            "add the file `src/ai/init/init.lit`, or take the name out of `exports`",
        ),
        ("game.ai", "leave out the crate's own name: `ai`"),
        ("ai/planner", names_a_file),
        ("game.my-module", names_a_file),
        ("ai.", names_a_file),
    ] {
        let mut game = script("game");
        game.metadata = format!(r#"{{"lunite": {{"exports": ["ai", "{name}"]}}}}"#);
        let crates = [game];
        let mut files = files(&crates);
        files.add("/game", "ai.lit", b"");
        files.add("/game", "main.lit", b"");
        let json = json(&crates, 1);
        let result = ModuleGraph::from_metadata(json.as_bytes(), &mut files, &Limits::default());
        check(
            &diagnostic(result),
            "game",
            3,
            &format!("`exports` names `{name}`, but the crate `game` has no such module"),
            Some(hint),
            &["package", "metadata", "lunite", "exports"],
        );
    }
}

#[test]
fn an_exported_root_module_must_exist_and_may_be_listed_twice() {
    let mut game = script("game");
    game.metadata = r#"{"lunite": {"exports": ["", ""]}}"#.to_owned();
    let crates = [game];
    assert!(graph(&crates).is_ok());

    let mut files = Memory::default();
    files.add("/game", "ai.lit", b"");
    let json = json(&crates, 1);
    let result = ModuleGraph::from_metadata(json.as_bytes(), &mut files, &Limits::default());
    check(
        &diagnostic(result),
        "game",
        3,
        "`exports` names ``, but the crate `game` has no such module",
        Some("add the file `src/init.lit`, or take the name out of `exports`"),
        &["package", "metadata", "lunite", "exports"],
    );
}

#[test]
fn a_script_crate_without_a_library_is_refused() {
    for targets in [
        "[]",
        r#"[{"kind": ["bin"], "name": "game"}]"#,
        r#"[{"kind": ["cdylib"], "name": "game"}]"#,
        r#"[{"kind": ["proc-macro"], "name": "game"}]"#,
    ] {
        let mut game = script("game");
        game.targets = targets.to_owned();
        check(
            &diagnostic(graph(&[game])),
            "game",
            4,
            "the script crate `game` has no Rust library",
            Some("add `src/lib.rs`, the Rust library that other crates depend on"),
            &["package", "name"],
        );
    }
}

#[test]
fn a_dependency_without_a_library_is_refused() {
    let mut game = script("game");
    game.dependencies.push(need("json", "json"));
    let mut json = script("json");
    json.targets = "[]".to_owned();
    let error = diagnostic(graph(&[game, json]));
    assert_eq!(error.code(), 4);
    assert_eq!(error.manifest(), Path::new("/json/Cargo.toml"));
}

#[test]
fn each_kind_of_library_that_rust_links_gives_the_crate_its_name() {
    for kinds in [r#"["lib"]"#, r#"["rlib"]"#, r#"["cdylib", "dylib"]"#] {
        let mut game = script("example-game");
        game.targets = format!(
            r#"[{{"kind": ["bin"], "name": "tool"}}, {{"kind": {kinds}, "name": "game"}}]"#
        );
        let graph = graph(&[game]).expect("the crate has a library");
        assert!(graph.package("game").is_some(), "{kinds}");
        assert!(graph.package("tool").is_none(), "{kinds}");
    }
}

#[test]
fn a_script_crate_must_depend_on_lunite_package() {
    let mut missing = script("game");
    missing.dependencies.clear();
    let mut dev_only = script("game");
    dev_only.dependencies = vec![need("lunite-package", "lunite_package").dev()];
    for game in [missing, dev_only] {
        check(
            &diagnostic(graph(&[game])),
            "game",
            5,
            "the script crate `game` doesn't depend on `lunite-package`",
            Some("add the dependency with `cargo add lunite-package`"),
            &["dependencies"],
        );
    }
}

#[test]
fn an_incompatible_version_of_lunite_is_refused_with_both_versions() {
    let mut game = script("game");
    game.dependencies = vec![need("lunite-package", "lunite").renamed("lunite")];
    // A key that this version doesn't know may be one that the other version does.
    game.metadata = r#"{"lunite": {"later": true}}"#.to_owned();
    let mut lunite = script("lunite-package");
    lunite.version = "9.4.1-beta.2".to_owned();
    lunite.metadata = "null".to_owned();
    check(
        &diagnostic(graph(&[game, lunite])),
        "game",
        6,
        &format!(
            "the script crate `game` needs Lunite 9.4.1-beta.2, which isn't compatible with this \
             version, {VERSION}"
        ),
        Some(&format!(
            "use a version of Lunite compatible with 9.4.1-beta.2, or a version of the crate that \
             depends on `lunite-package` {VERSION}"
        )),
        &["dependencies", "lunite"],
    );
}

#[test]
fn a_dependency_on_an_incompatible_script_crate_is_refused_at_its_own_manifest() {
    let mut game = script("game");
    game.dependencies.push(need("json", "json"));
    let mut json = script("json");
    json.dependencies = Vec::new();
    let error = diagnostic(graph(&[game, json]));
    assert_eq!(error.code(), 5);
    assert_eq!(error.manifest(), Path::new("/json/Cargo.toml"));
}

#[test]
fn an_optional_dependency_on_a_script_crate_is_refused() {
    let optional = |need: Need| Need {
        optional: true,
        ..need
    };
    // Cargo chooses a package for an optional dependency that a feature turns on, and for one that
    // is a dev-dependency too.
    let turned_on = vec![optional(need("example-json", "json"))];
    let renamed = vec![optional(
        need("example-json", "fast_json").renamed("fast-json"),
    )];
    let dev_too = vec![
        need("example-json", "json").dev(),
        Need {
            resolved: None,
            ..optional(need("example-json", "json"))
        },
    ];
    for (dependencies, name, key) in [
        (turned_on, "json", "example-json"),
        (renamed, "fast_json", "fast-json"),
        (dev_too, "json", "example-json"),
    ] {
        let mut game = script("game");
        game.dependencies.extend(dependencies);
        let mut json = script("example-json");
        json.targets = r#"[{"kind": ["lib"], "name": "json"}]"#.to_owned();
        check(
            &diagnostic(graph(&[game, json])),
            "game",
            7,
            &format!(
                "the dependency `{name}` of the crate `game` is a script crate, so it can't be \
                 optional"
            ),
            Some("remove `optional = true` from the dependency"),
            &["dependencies", key],
        );
    }
}

#[test]
fn an_optional_dependency_on_another_crate_is_no_error() {
    let mut game = script("game");
    game.dependencies.push(Need {
        optional: true,
        ..need("fast-hash", "fast_hash")
    });
    // Cargo chose no package for this one, so nothing says whether it is a script crate.
    game.dependencies.push(Need {
        optional: true,
        resolved: None,
        ..need("json", "json")
    });
    // Only a build script uses this one.
    game.dependencies.push(Need {
        optional: true,
        kind: r#""build""#,
        ..need("codegen", "codegen")
    });
    let mut hash = script("fast-hash");
    hash.metadata = r#"{"docs": {"lunite": 1}}"#.to_owned();
    let graph = graph(&[game, hash, script("codegen")]).expect("the crates break no rule");
    let game = graph.package("game").expect("the member is given");
    for name in ["fast_hash", "json", "codegen"] {
        assert!(graph.resolve(game, name).is_err(), "{name}");
        assert!(graph.resolve_in_tests(game, name).is_err(), "{name}");
    }
}

#[test]
fn a_dependency_limited_to_some_platforms_is_refused() {
    let windows = Need {
        target: r#""cfg(windows)""#,
        ..need("json", "json")
    };
    let mut game = script("game");
    game.dependencies.push(windows.clone());
    check(
        &diagnostic(graph(&[game, script("json")])),
        "game",
        8,
        "the dependency `json` of the crate `game` is a script crate, so it can't be limited to \
         `cfg(windows)`",
        Some("move the dependency to `[dependencies]`"),
        &["target", "cfg(windows)", "dependencies", "json"],
    );

    // Its generated file doesn't list the dev-dependencies, so they can be limited.
    let mut game = script("game");
    game.dependencies.push(windows.dev());
    let graph = graph(&[game, script("json")]).expect("a dev-dependency can be limited");
    let game = graph.package("game").expect("the member is given");
    assert!(graph.resolve_in_tests(game, "json").is_ok());
}

#[test]
fn a_dependency_for_every_platform_can_be_listed_for_one_too() {
    let mut game = script("game");
    game.dependencies.push(need("json", "json"));
    let json = json(&[game, script("json")], 1).replace(
        r#""pkg": "json",
                        "dep_kinds": ["#,
        r#""pkg": "json", "dep_kinds": [{"kind": null, "target": "cfg(unix)"}, "#,
    );
    assert!(json.contains("cfg(unix)"));
    let mut files = files(&[script("game"), script("json")]);
    let graph = ModuleGraph::from_metadata(json.as_bytes(), &mut files, &Limits::default());
    assert!(graph.is_ok(), "{graph:?}");
}

#[test]
fn a_crate_with_the_name_of_a_library_is_refused() {
    let mut renamed = script("example-string");
    renamed.targets = r#"[{"kind": ["lib"], "name": "string"}]"#.to_owned();
    for (package, folder, key) in [
        (script("string"), "string", ["package", "name"]),
        (renamed, "example-string", ["lib", "name"]),
    ] {
        check(
            &diagnostic(graph(&[package])),
            folder,
            9,
            "the crate `string` has the name of a standard library",
            Some("rename the crate's library, with `name` under `[lib]` in its `Cargo.toml`"),
            &key,
        );
    }
}

#[test]
fn a_dependency_with_a_refused_name_is_reported_at_its_key() {
    let reserved = "rename the dependency in `Cargo.toml`: change its key under `[dependencies]`, \
                    and give the package's own name with `package`";
    for (name, key, code, message, hint) in [
        (
            "string",
            "string",
            10,
            "the dependency `string` of the crate `game` has the name of a standard library",
            Some(reserved),
        ),
        (
            "caf\u{e9}",
            "caf\u{e9}",
            12,
            "the dependency name `caf\u{e9}` of the crate `game` isn't a Lua name",
            None,
        ),
        (
            "game",
            "game",
            13,
            "the crate `game` uses the name `game` for two crates",
            None,
        ),
    ] {
        for (dependency, table) in [
            (need("json", name).renamed(key), "dependencies"),
            (need("json", name).renamed(key).dev(), "dev-dependencies"),
        ] {
            let mut game = script("game");
            game.dependencies.push(dependency);
            let error = diagnostic(graph(&[game, script("json")]));
            check(&error, "game", code, message, hint, &[table, key]);
        }
    }
}

#[test]
fn a_crate_whose_name_is_no_lua_name_is_refused() {
    check(
        &diagnostic(graph(&[script("caf\u{e9}")])),
        "caf\u{e9}",
        11,
        "the crate name `caf\u{e9}` isn't a Lua name",
        None,
        &["package", "name"],
    );
}

#[test]
fn one_name_for_a_dependency_and_another_dev_dependency_is_refused() {
    let mut game = script("game");
    // The order in the JSON doesn't matter: a crate's dependencies come first.
    game.dependencies.extend([
        need("json-2", "json").renamed("json").dev(),
        need("json", "json"),
    ]);
    let error = diagnostic(graph(&[game, script("json"), script("json-2")]));
    assert_eq!(error.code(), 13);
    assert_eq!(error.key(), ["dev-dependencies", "json"]);
}

#[test]
fn two_dev_dependencies_of_one_name_are_refused() {
    let mut game = script("game");
    game.dependencies.extend([
        need("json", "json").dev(),
        need("json-2", "json").renamed("json").dev(),
    ]);
    let error = diagnostic(graph(&[game, script("json"), script("json-2")]));
    assert_eq!(error.code(), 13);
}

#[test]
fn a_crate_can_be_a_dependency_and_a_dev_dependency_and_dev_depend_on_itself() {
    let mut game = script("game");
    game.dependencies.extend([
        need("json", "json"),
        need("json", "json").dev(),
        need("game", "game").dev(),
        need("check", "check").dev(),
        need("check", "check").dev(),
    ]);
    let graph = graph(&[game, script("json"), script("check")]).expect("no name means two crates");
    let game = graph.package("game").expect("the member is given");
    assert!(graph.resolve(game, "json").is_ok());
    assert!(graph.resolve(game, "check").is_err());
    assert!(graph.resolve_in_tests(game, "check").is_ok());
    let own = graph
        .resolve_in_tests(game, "game")
        .expect("its root module");
    assert_eq!(own.package(), game);
}

#[test]
fn two_members_with_one_library_name_are_refused() {
    let mut fork = script("game-fork");
    fork.targets = r#"[{"kind": ["lib"], "name": "game"}]"#.to_owned();
    let crates = [script("game"), fork];
    let json = json(&crates, 2);
    let result =
        ModuleGraph::from_metadata(json.as_bytes(), &mut files(&crates), &Limits::default());
    check(
        &diagnostic(result),
        "game-fork",
        14,
        "two different crates given to the graph are named `game`",
        None,
        &["lib", "name"],
    );
}

#[test]
fn a_member_listed_twice_is_given_once() {
    let crates = [script("game")];
    let json = json(&crates, 1).replace(
        r#""workspace_members": ["game"]"#,
        r#""workspace_members": ["game", "game"]"#,
    );
    let graph =
        ModuleGraph::from_metadata(json.as_bytes(), &mut files(&crates), &Limits::default())
            .expect("the crate is one crate");
    assert_eq!(
        format!("{graph:?}"),
        r#"ModuleGraph { packages: ["game"] }"#
    );
}

#[test]
fn a_module_in_two_files_is_refused() {
    for (first, second, name) in [
        ("a.lit", "a/init.lit", "a"),
        ("ai/plan/init.lit", "ai/plan.lit", "ai.plan"),
    ] {
        let crates = [script("game")];
        let mut files = files(&crates);
        files.add("/game", first, b"");
        files.add("/game", second, b"");
        let json = json(&crates, 1);
        let result = ModuleGraph::from_metadata(json.as_bytes(), &mut files, &Limits::default());
        let path = name.replace('.', "/");
        check(
            &diagnostic(result),
            "game",
            15,
            &format!("the crate `game` holds two modules named `{name}`"),
            Some(&format!(
                "keep only one of `src/{path}.lit` and `src/{path}/init.lit`"
            )),
            &[],
        );
    }
}

#[test]
fn a_module_name_one_byte_past_the_limit_is_refused() {
    let crates = [script("game")];
    let json = json(&crates, 1);
    let make = |len: usize| {
        let mut files = files(&crates);
        files.add("/game", &format!("{}.lit", "a".repeat(len)), b"");
        ModuleGraph::from_metadata(json.as_bytes(), &mut files, &Limits::default())
    };
    assert!(make(256).is_ok());
    check(
        &diagnostic(make(257)),
        "game",
        16,
        "a module name of the crate `game` is 257 bytes, more than the limit of 256",
        None,
        &[],
    );
}

#[test]
fn a_crate_of_one_module_past_the_limit_is_refused() {
    let crates = [script("game")];
    let json = json(&crates, 1);
    // The root module is one of them, and the files that aren't modules don't count.
    let make = |modules: usize| {
        let mut files = files(&crates);
        files.add("/game", "main.lit", b"");
        files.add("/game", "lib.rs", b"");
        for n in 1..modules {
            files.add("/game", &format!("m{n}.lit"), b"");
        }
        ModuleGraph::from_metadata(json.as_bytes(), &mut files, &Limits::default())
    };
    assert!(make(10_000).is_ok());
    check(
        &diagnostic(make(10_001)),
        "game",
        17,
        "the crate `game` holds 10001 modules, more than the limit of 10000",
        None,
        &[],
    );
}

#[test]
fn a_graph_of_one_crate_past_the_limit_is_refused() {
    let message = "the graph holds more than the limit of 10000 script crates";
    // As dependencies of one crate, the first of `count`.
    let wide = |count: usize| {
        let mut top = script("top");
        let rest: Vec<Crate> = (1..count).map(|n| script(&format!("p{n}"))).collect();
        top.dependencies.extend(
            rest.iter()
                .map(|package| need(&package.name, &package.name)),
        );
        let mut crates = vec![top];
        crates.extend(rest);
        graph(&crates)
    };
    assert!(wide(10_000).is_ok());
    let key = ["dependencies", "p10000"];
    check(&diagnostic(wide(10_001)), "top", 18, message, None, &key);

    // As dev-dependencies and as members, under a lower limit.
    let mut limits = Limits::default();
    limits.packages = 1;
    let mut game = script("game");
    game.dependencies.push(need("check", "check").dev());
    let crates = [game, script("check")];
    for (members, folder, key) in [
        (1, "game", ["dev-dependencies", "check"]),
        (2, "check", ["package", "name"]),
    ] {
        let json = json(&crates, members);
        let result = ModuleGraph::from_metadata(json.as_bytes(), &mut files(&crates), &limits);
        let message = "the graph holds more than the limit of 1 script crates";
        check(&diagnostic(result), folder, 18, message, None, &key);
    }
}

#[test]
fn a_chain_of_10_000_crates_makes_a_graph() {
    let crates: Vec<Crate> = (0..10_000)
        .map(|n| {
            let mut link = script(&format!("p{n}"));
            if n + 1 < 10_000 {
                link.dependencies.push(need(&format!("p{}", n + 1), "next"));
            }
            link
        })
        .collect();
    let graph = graph(&crates).expect("the chain makes a graph");
    let mut last = graph.package("p0").expect("the member is given");
    for _ in 1..10_000 {
        last = graph
            .resolve(last, "next")
            .expect("the next crate")
            .package();
    }
    assert_eq!(graph.package_name(last), Some("p9999"));
}

#[test]
fn json_one_byte_past_the_length_limit_is_refused() {
    let limits = Limits::default();
    assert_eq!(limits.json.len, 64 * 1024 * 1024);
    let mut json = json(&[script("game")], 1).into_bytes();
    json.resize(limits.json.len, b' ');
    let make = |json: &[u8]| {
        ModuleGraph::from_metadata(json, &mut files(&[script("game")]), &Limits::default())
    };
    assert!(make(&json).is_ok());
    json.push(b' ');
    assert_eq!(
        make(&json).expect_err("one byte too long").to_string(),
        "can't read the output of `cargo metadata`: byte 67108864: the document is 67108865 bytes, \
         more than the limit of 67108864"
    );
}

#[test]
fn json_one_level_past_the_depth_limit_is_refused() {
    // The object of the whole output and the package's `metadata` are the levels above.
    let make = |depth: usize| {
        let mut game = script("game");
        let (open, close) = ("[".repeat(depth - 4), "]".repeat(depth - 4));
        game.metadata = format!(r#"{{"lunite": {{}}, "deep": {open}{close}}}"#);
        graph(&[game])
    };
    assert!(make(128).is_ok());
    let error = make(129).expect_err("one level too deep").to_string();
    assert!(
        error.starts_with("can't read the output of `cargo metadata`: byte ")
            && error.ends_with(": arrays and objects nest past the depth limit of 128"),
        "{error}"
    );
}

#[test]
fn text_that_is_not_json_is_refused() {
    let make = |json: &str| {
        ModuleGraph::from_metadata(json.as_bytes(), &mut files(&[]), &Limits::default())
            .expect_err("not JSON")
            .to_string()
    };
    assert_eq!(
        make(""),
        "can't read the output of `cargo metadata`: byte 0: expected a value, found the end of the \
         document"
    );
    assert_eq!(
        make("error: no manifest"),
        "can't read the output of `cargo metadata`: byte 0: expected a value, found `e`"
    );
}

#[test]
fn json_that_cargo_never_prints_is_refused_with_the_key_at_fault() {
    let mut game = script("game");
    game.dependencies.push(need("json", "json"));
    let crates = [game, script("json")];
    let valid = json(&crates, 1);
    let of_a_package = "the ID of a package in `packages`";
    for (from, to, key, expected) in [
        (r#""packages": ["#, r#""others": ["#, "packages", "an array"),
        (r#""resolve": {"#, r#""other": {"#, "nodes", "an array"),
        (r#"{"nodes": ["#, r#"{"others": ["#, "nodes", "an array"),
        (
            r#""workspace_members""#,
            r#""others""#,
            "workspace_members",
            "an array",
        ),
        (
            r#""workspace_members": ["game"]"#,
            r#""workspace_members": ["other"]"#,
            "workspace_members",
            of_a_package,
        ),
        (
            r#""workspace_members": ["game"]"#,
            r#""workspace_members": [1]"#,
            "workspace_members",
            of_a_package,
        ),
        (
            r#""id": "game", "name""#,
            r#""id": 1, "name""#,
            "id",
            "a string",
        ),
        (
            r#""id": "game", "deps""#,
            r#""id": null, "deps""#,
            "id",
            "a string",
        ),
        (
            r#""id": "game", "deps""#,
            r#""id": "other", "deps""#,
            "nodes",
            "an array with a node for each package",
        ),
        (
            r#""name": "game", "version""#,
            r#""version""#,
            "name",
            "a string",
        ),
        (
            r#""version": "1.0.0""#,
            r#""version": 1"#,
            "version",
            "a string",
        ),
        (
            r#""manifest_path": "/game/Cargo.toml""#,
            r#""manifest_path": []"#,
            "manifest_path",
            "a string",
        ),
        (r#""targets": ["#, r#""others": ["#, "targets", "an array"),
        (
            r#"["lib"], "name": "game""#,
            r#"["lib"], "name": 1"#,
            "name",
            "a string",
        ),
        (
            r#""dependencies": ["#,
            r#""others": ["#,
            "dependencies",
            "an array",
        ),
        (
            r#"{"name": "json", "rename""#,
            r#"{"rename""#,
            "name",
            "a string",
        ),
        (r#""deps": ["#, r#""others": ["#, "deps", "an array"),
        (r#"{"name": "json", "pkg""#, r#"{"pkg""#, "name", "a string"),
        (r#""pkg": "json""#, r#""pkg": "other""#, "pkg", of_a_package),
        (r#""pkg": "json""#, r#""pkg": null"#, "pkg", of_a_package),
        (r#""dep_kinds""#, r#""others""#, "dep_kinds", "an array"),
        (
            &format!(r#""version": "{VERSION}""#),
            r#""version": "one""#,
            "version",
            "a version",
        ),
    ] {
        assert!(valid.contains(from), "the JSON holds {from}");
        let json = valid.replacen(from, to, 1);
        let error =
            ModuleGraph::from_metadata(json.as_bytes(), &mut files(&crates), &Limits::default())
                .expect_err(from);
        assert_eq!(
            error.to_string(),
            format!("can't read the output of `cargo metadata`: `{key}` isn't {expected}"),
            "{from} as {to}"
        );
    }
}

#[test]
fn a_dependency_that_no_manifest_declares_is_reported_by_its_name() {
    let mut game = script("game");
    game.dependencies.push(need("json", "string"));
    let error = diagnostic(graph(&[game, script("json")]));
    assert_eq!(error.key(), ["dependencies", "string"]);
}

#[test]
fn a_manifest_without_a_folder_has_its_files_beside_the_program() {
    let json = json(&[script("game")], 1).replace("/game/Cargo.toml", "");
    let mut files = Memory::default();
    files.add("", "init.lit", b"root");
    let graph = ModuleGraph::from_metadata(json.as_bytes(), &mut files, &Limits::default())
        .expect("the files are found");
    let root = graph.resolve_outside("game").expect("the root module");
    assert_eq!(root.source(), b"root");
}

#[test]
fn a_workspace_without_script_crates_makes_an_empty_graph() {
    let mut host = script("host");
    host.metadata = "null".to_owned();
    host.dependencies = vec![need("game", "game")];
    let graph = graph(&[host, script("game")]).expect("a host breaks no rule");
    assert_eq!(format!("{graph:?}"), "ModuleGraph { packages: [] }");
}

/// Files that can be listed, but not read.
struct Refused;

impl Files for Refused {
    fn list(&mut self, _: &Path) -> io::Result<Vec<String>> {
        Ok(vec!["init.lit".to_owned(), "lib.rs".to_owned()])
    }

    fn read(&mut self, _: &Path, path: &str) -> io::Result<Vec<u8>> {
        Err(io::Error::other(format!("a link takes `{path}` elsewhere")))
    }
}

#[test]
fn files_that_cannot_be_listed_or_read_are_an_error_that_names_them() {
    let json = json(&[script("game")], 1);
    let src = Path::new("/game").join("src");

    let missing =
        ModuleGraph::from_metadata(json.as_bytes(), &mut Memory::default(), &Limits::default())
            .expect_err("the crate has no folder");
    assert_eq!(
        missing.to_string(),
        format!("can't read `{}`: entity not found", src.display())
    );
    assert!(matches!(&missing, MetadataError::Files { path, error }
        if *path == src && error.kind() == io::ErrorKind::NotFound));

    let refused = ModuleGraph::from_metadata(json.as_bytes(), &mut Refused, &Limits::default())
        .expect_err("the file is refused");
    assert_eq!(
        refused.to_string(),
        format!(
            "can't read `{}`: a link takes `init.lit` elsewhere",
            src.join("init.lit").display()
        )
    );
}

#[test]
fn a_diagnostic_gives_the_error_that_the_packages_of_a_host_give() {
    let error = graph(&[script("string")]).expect_err("a library's name");
    assert_eq!(
        error.to_string(),
        "the crate `string` has the name of a standard library"
    );
    let error = diagnostic(Err(error));
    let ManifestErrorKind::Graph(error) = error.kind() else {
        panic!("not an error of the graph: {error:?}");
    };
    assert_eq!(
        error.to_string(),
        "the crate `string` has the name of a standard library"
    );
    assert!(matches!(error, GraphError::Name(_)));
}
