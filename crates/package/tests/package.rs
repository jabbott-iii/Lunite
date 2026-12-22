//! Tests of the package a script crate exposes: a `static` can hold one that names another crate's
//! `static`, it gives back what it was made from, and its debug text stays short. Each module here
//! stands for a script crate, with the same `static` its generated file will hold.

use lunite_package::{Dependency, Module, NameError, Package};

mod util {
    use lunite_package::{Module, Package};

    pub(crate) static PACKAGE: Package = Package::new(
        "util",
        "0.2.0",
        &[Module::exported("", b"return { version = 2 }")],
        &[],
    );
}

mod json {
    use lunite_package::{Dependency, Module, Package};

    pub(crate) static PACKAGE: Package = Package::new(
        "json",
        "1.4.1",
        &[
            Module::exported("", b"return require('json.lexer')"),
            Module::private("lexer", b"return {}\n"),
            Module::exported("stream", b"\x1bnot text\xff"),
        ],
        &[Dependency::new("util", &super::util::PACKAGE)],
    );
}

mod game {
    use lunite_package::{Dependency, Module, Package};

    pub(crate) static PACKAGE: Package = Package::new(
        "game",
        env!("CARGO_PKG_VERSION"),
        &[Module::private("rules", include_bytes!("package.rs"))],
        &[
            // This crate calls the `json` crate by a name of its own.
            Dependency::new("data", &super::json::PACKAGE),
            Dependency::new("util", &super::util::PACKAGE),
        ],
    );
}

/// The name, visibility, and source of each module of `package`.
fn modules(package: &Package) -> Vec<(&str, bool, &[u8])> {
    package
        .modules()
        .iter()
        .map(|module| (module.name(), module.is_exported(), module.source()))
        .collect()
}

#[test]
fn static_package_gives_its_name_version_and_modules() {
    assert_eq!(
        (json::PACKAGE.name(), json::PACKAGE.version()),
        ("json", "1.4.1")
    );
    assert_eq!(
        modules(&json::PACKAGE),
        [
            ("", true, &b"return require('json.lexer')"[..]),
            ("lexer", false, b"return {}\n"),
            ("stream", true, b"\x1bnot text\xff"),
        ]
    );
}

#[test]
fn static_package_reaches_the_modules_of_the_crates_it_depends_on() {
    let dependencies: Vec<(&str, &str, &str)> = game::PACKAGE
        .dependencies()
        .iter()
        .map(|dependency| {
            let package = dependency.package();
            (dependency.name(), package.name(), package.version())
        })
        .collect();
    assert_eq!(
        dependencies,
        [("data", "json", "1.4.1"), ("util", "util", "0.2.0")]
    );

    let data = game::PACKAGE.dependencies()[0].package();
    assert_eq!(modules(data), modules(&json::PACKAGE));
    let util = data.dependencies()[0].package();
    assert_eq!(modules(util), [("", true, &b"return { version = 2 }"[..])]);
}

#[test]
fn crates_that_share_a_dependency_reach_the_same_static() {
    let through_json = game::PACKAGE.dependencies()[0].package().dependencies()[0].package();
    let direct = game::PACKAGE.dependencies()[1].package();
    assert!(std::ptr::eq(through_json, direct));
    assert!(std::ptr::eq(direct, &util::PACKAGE));
}

#[test]
fn module_holds_the_bytes_of_an_included_file() {
    let [rules] = game::PACKAGE.modules() else {
        panic!("the crate has one module");
    };
    assert_eq!(rules.source(), include_str!("package.rs").as_bytes());
}

#[test]
fn modules_are_equal_when_name_source_and_visibility_are() {
    let module = Module::exported("ai", b"return 1");
    assert_eq!(module, Module::exported("ai", b"return 1"));
    assert_ne!(module, Module::private("ai", b"return 1"));
    assert_ne!(module, Module::exported("ui", b"return 1"));
    assert_ne!(module, Module::exported("ai", b"return 2"));
}

#[test]
fn dependency_made_at_run_time_keeps_its_name_and_its_package() {
    let dependency = Dependency::new("data", &json::PACKAGE);
    assert_eq!(dependency.name(), "data");
    assert!(std::ptr::eq(dependency.package(), &json::PACKAGE));
    assert_eq!(
        format!("{dependency:?}"),
        "Dependency { name: \"data\", package: json 1.4.1 }"
    );
}

#[test]
fn package_without_modules_or_dependencies_is_empty() {
    static EMPTY: Package = Package::new("empty", "0.1.0", &[], &[]);
    assert_eq!(modules(&EMPTY), []);
    assert!(EMPTY.dependencies().is_empty());
    assert_eq!(EMPTY.check_names(), Ok(()));
}

#[test]
fn debug_text_leaves_out_sources_and_the_dependencies_of_dependencies() {
    assert_eq!(
        format!("{:?}", json::PACKAGE),
        "Package { name: \"json\", version: \"1.4.1\", modules: [\
         Module { name: \"\", exported: true, len: 28 }, \
         Module { name: \"lexer\", exported: false, len: 10 }, \
         Module { name: \"stream\", exported: true, len: 10 }], \
         dependencies: [Dependency { name: \"util\", package: util 0.2.0 }] }"
    );
}

#[test]
fn names_of_a_crate_and_its_dependencies_are_accepted() {
    assert_eq!(game::PACKAGE.check_names(), Ok(()));
}

#[test]
fn refuses_a_crate_named_after_a_standard_library() {
    static STRING: Package = Package::new("string", "0.1.0", &[], &[]);
    let error = STRING.check_names().unwrap_err();
    assert_eq!(
        error,
        NameError::ReservedCrate {
            name: "string".into()
        }
    );
    assert_eq!(
        error.to_string(),
        "the crate `string` has the name of a standard library"
    );
    assert_eq!(
        error.hint(),
        "rename the crate's library, with `name` under `[lib]` in its `Cargo.toml`"
    );
}

#[test]
fn refuses_a_dependency_named_after_a_standard_library() {
    static GAME: Package = Package::new(
        "game",
        "0.1.0",
        &[],
        &[
            Dependency::new("json", &json::PACKAGE),
            Dependency::new("string", &util::PACKAGE),
            Dependency::new("table", &util::PACKAGE),
        ],
    );
    let error = GAME.check_names().unwrap_err();
    assert_eq!(
        error,
        NameError::ReservedDependency {
            name: "string".into(),
            dependent: "game".into()
        }
    );
    assert_eq!(
        error.to_string(),
        "the dependency `string` of the crate `game` has the name of a standard library"
    );
    assert_eq!(
        error.hint(),
        "rename the dependency in `Cargo.toml`: change its key under `[dependencies]`, and give \
         the package's own name with `package`"
    );
}

#[test]
fn accepts_a_dependency_renamed_from_a_standard_library_name() {
    static STRING: Package = Package::new("string", "0.1.0", &[], &[]);
    static GAME: Package = Package::new("game", "0.1.0", &[], &[Dependency::new("text", &STRING)]);
    assert_eq!(GAME.check_names(), Ok(()));
}

#[test]
fn reports_the_crates_own_name_before_a_dependency() {
    static OS: Package = Package::new(
        "os",
        "0.1.0",
        &[],
        &[Dependency::new("string", &util::PACKAGE)],
    );
    assert_eq!(
        OS.check_names(),
        Err(NameError::ReservedCrate { name: "os".into() })
    );
}

#[test]
fn package_can_be_shared_between_threads() {
    fn shared<T: Send + Sync>(_: &T) {}
    shared(&game::PACKAGE);
}
