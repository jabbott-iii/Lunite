//! The `metadata` target, which checks `ModuleGraph::from_metadata` of `lunite-package` on each
//! input, read as the output of `cargo metadata` under [`Limits::default`]. For each input, the
//! target:
//!
//! 1. makes its graph twice, and checks that both times give the same graph or the same error;
//! 2. for an input it refuses, checks that a JSON error's offset lies within the input, that a
//!    diagnostic has a code of the registry, and that only the files made to fail give an error;
//! 3. for a graph, looks up names from every crate, from its tests, and from outside every crate,
//!    and checks that each module found has the source of its crate's file, and that a module of
//!    another crate is one that crate exports.
//!
//! The crates' files are the same for every input: [`Disk`] makes them up from the name of the
//! crate's folder. The generator writes workspaces of up to five crates, most of which make a graph
//! and some of which break a rule. The corpus, in `fuzz/corpus/metadata/`, holds the output of
//! Cargo 1.100.1 for a workspace of three script crates, and workspaces with two versions of one
//! crate and with each kind of dependency. An input holds `LUNITE_VERSION` in place of the version
//! of `lunite-package`, which each release raises.
//!
//! Like the other targets, it fails an input through [`check`], so it holds no branch that only a
//! bug could take.

use std::io;
use std::num::NonZeroU32;
use std::path::Path;

use lunite_json::Json;
use lunite_package::{Files, Limits, MetadataError, ModuleGraph, ModuleRef, PackageId};
use lunite_testkit::Source;

use crate::syntax::check;

/// The text that stands for the version of `lunite-package` in an input.
const VERSION: &str = "LUNITE_VERSION";

/// The highest `M` code of a script crate in the registry of `docs/specs/diagnostics.md`.
const LAST_CODE: u16 = 18;

/// The files of every crate, with some that aren't modules.
const FILES: [&str; 9] = [
    "lib.rs",
    "main.lit",
    "my-module.lit",
    "split.lit",
    "rules.lit",
    "init.lit",
    "ai/planner.lit",
    "ai/init.lit",
    "a.lit",
];

/// The names of the modules in [`FILES`], after a crate's name, with some that no file holds.
const MODULES: [&str; 8] = [
    "",
    ".a",
    ".ai",
    ".ai.planner",
    ".rules",
    ".split",
    ".main",
    ".",
];

/// The folders whose crate has files that fail: one that can't be listed, and one with a file that
/// can't be read.
const FAILING: [&str; 2] = ["unlisted", "unread"];

/// The folder whose crate holds one module in two files.
const TWICE: &str = "twice";

/// The files of the crates, made up from the name of each crate's folder. A file's source is the
/// folder and its path.
struct Disk;

impl Files for Disk {
    fn list(&mut self, folder: &Path) -> io::Result<Vec<String>> {
        if folder.ends_with(FAILING[0]) {
            return Err(io::ErrorKind::PermissionDenied.into());
        }
        let twice = folder.ends_with(TWICE).then_some("a/init.lit");
        Ok(FILES.into_iter().chain(twice).map(str::to_owned).collect())
    }

    fn read(&mut self, folder: &Path, path: &str) -> io::Result<Vec<u8>> {
        if folder.ends_with(FAILING[1]) {
            return Err(io::ErrorKind::PermissionDenied.into());
        }
        Ok(format!("{} {path}", folder.display()).into_bytes())
    }
}

/// Reads `input` as the output of `cargo metadata` and checks its graph, as the module's docs
/// describe.
pub(crate) fn metadata(input: &[u8]) {
    let input = with_version(input);
    let made = make(&input);
    let (first, second) = (format!("{made:?}"), format!("{:?}", make(&input)));
    check(
        first == second,
        format_args!("one input gives {first} and then {second}"),
    );
    match made {
        Ok(graph) => valid(&graph),
        Err(error) => refused(&input, &error),
    }
}

/// Makes the graph of `input`, whose crates have the files of [`Disk`].
fn make(input: &[u8]) -> Result<ModuleGraph, MetadataError> {
    ModuleGraph::from_metadata(input, &mut Disk, &Limits::default())
}

/// Returns `input` with the version of `lunite-package` in each place that [`VERSION`] holds.
fn with_version(input: &[u8]) -> Vec<u8> {
    let mut parts = Vec::new();
    let mut rest = input;
    while let Some(at) = rest
        .windows(VERSION.len())
        .position(|window| window == VERSION.as_bytes())
    {
        parts.push(&rest[..at]);
        rest = &rest[at + VERSION.len()..];
    }
    parts.push(rest);
    parts.join(env!("CARGO_PKG_VERSION").as_bytes())
}

/// Checks `error`, which `input` gave.
fn refused(input: &[u8], error: &MetadataError) {
    match error {
        MetadataError::Json(error) => check(
            error.offset() <= input.len(),
            format_args!("{error}, past the input of {} bytes", input.len()),
        ),
        MetadataError::Manifest(error) => {
            check(
                (1..=LAST_CODE).contains(&error.code()),
                format_args!("{error} has the code {}", error.code()),
            );
            // The hint must work for every name, as the message above does.
            let hint = error.hint().unwrap_or_default();
            check(
                !hint.contains("src/.lit"),
                format_args!("{error} has the hint {hint}"),
            );
        }
        MetadataError::Files { path, error } => check(
            FAILING
                .iter()
                .any(|folder| path.iter().any(|part| part == *folder)),
            format_args!("{} can't be read: {error}", path.display()),
        ),
        // What else is wrong, such as a key that Cargo always prints and the input lacks, has no
        // more to check than its message.
        other => check(!other.to_string().is_empty(), format_args!("{other:?}")),
    }
}

/// Checks what names mean to each crate of `graph`, to its tests, and to code outside every crate.
fn valid(graph: &ModuleGraph) {
    let crates: Vec<(PackageId, &str)> = (1..)
        .map_while(NonZeroU32::new)
        .map(PackageId::from)
        .map_while(|id| Some((id, graph.package_name(id)?)))
        .collect();
    for &(_, namespace) in &crates {
        for module in MODULES {
            let name = format!("{namespace}{module}");
            if let Ok(found) = graph.resolve_outside(&name) {
                is_open(graph, None, &found);
            }
            for &(from, _) in &crates {
                if let Ok(found) = graph.resolve(from, &name) {
                    is_open(graph, Some(from), &found);
                }
                if let Ok(found) = graph.resolve_in_tests(from, &name) {
                    is_open(graph, None, &found);
                }
            }
        }
    }
}

/// Checks that `found`, which the scripts of the crate `from` found, or other code when it is
/// `None`, holds the source of the module it names, and that a dependent of its crate can require
/// it unless it is the crate `from` itself.
fn is_open(graph: &ModuleGraph, from: Option<PackageId>, found: &ModuleRef<'_>) {
    let source = String::from_utf8_lossy(found.source());
    let path = source.rsplit(' ').next().unwrap_or_default();
    let held = lunite_package::module_name(path);
    check(
        held.as_deref() == Some(found.name()),
        format_args!("{found:?} holds {source}"),
    );
    // The scripts in a crate's tests see it as a dependent does.
    let own = graph.package_name(found.package()).unwrap_or_default();
    let dot = if found.name().is_empty() { "" } else { "." };
    let name = format!("{own}{dot}{}", found.name());
    let dependent = graph.resolve_in_tests(found.package(), &name);
    check(
        from == Some(found.package()) || dependent.as_ref() == Ok(found),
        format_args!("{found:?} was found from {from:?}, but its tests get {dependent:?}"),
    );
}

/// The library names of the crates of a generated workspace.
const LIBRARIES: [&str; 5] = ["game", "json", "text", "check", "util"];

/// Writes the output of `cargo metadata` for a workspace of one to five crates, which mostly makes
/// a graph. Each part that breaks a rule, or that leaves a crate out, comes about once in 40 times.
///
/// A choice of 0 always gives the plain part, so a case shrinks toward one crate without
/// dependencies.
pub(crate) fn generate(source: &mut Source) -> Vec<u8> {
    let count = 1 + source.below(LIBRARIES.len() as u64);
    let libraries: Vec<&str> = LIBRARIES
        .iter()
        .take(usize::try_from(count).unwrap_or(LIBRARIES.len()))
        .map(|library| {
            if rarely(source) {
                pick(source, &["string", "caf\u{e9}", "game"])
            } else {
                library
            }
        })
        .collect();
    let version = if rarely(source) { "99.0.0" } else { VERSION };
    let mut packages = vec![object([
        ("id", text("lunite")),
        ("name", text("lunite-package")),
        ("version", text(version)),
        ("manifest_path", text("/lunite/Cargo.toml")),
        ("metadata", Json::Null),
        ("targets", Json::Array(Vec::new())),
        ("dependencies", Json::Array(Vec::new())),
    ])];
    let mut nodes = vec![node("lunite", Vec::new())];
    let mut members = Vec::new();
    for (place, library) in libraries.iter().enumerate() {
        let id = format!("p{place}");
        let (declared, resolved) = dependencies(source, place, &libraries);
        packages.push(package(source, &id, library, declared));
        nodes.push(node(&id, resolved));
        if place == 0 || source.below(3) == 1 {
            members.push(text(&id));
        }
    }
    let json = object([
        ("packages", Json::Array(packages)),
        ("workspace_members", Json::Array(members)),
        ("resolve", object([("nodes", Json::Array(nodes))])),
    ]);
    lunite_json::write(&json).into_bytes()
}

/// Makes the package `id`, whose library is `library`.
fn package(source: &mut Source, id: &str, library: &str, declared: Vec<Json>) -> Json {
    let folder = if rarely(source) {
        pick(source, &[TWICE, FAILING[0], FAILING[1]])
    } else {
        id
    };
    let mut exports = Vec::new();
    for module in ["a", "ai", "ai.planner"] {
        if source.below(2) == 1 {
            exports.push(text(module));
        }
    }
    if rarely(source) {
        exports.push(text(pick(source, &["gone", "game.ai", "no-module", ""])));
    }
    let exports = Json::Array(exports);
    let table = if rarely(source) {
        match source.below(3) {
            0 => object([("export", exports)]),
            1 => object([("exports", text("ai"))]),
            _ => Json::Bool(true),
        }
    } else {
        object([("exports", exports)])
    };
    // A crate without the table isn't a script crate.
    let metadata = if rarely(source) {
        Json::Null
    } else {
        object([("lunite", table)])
    };
    let kind = if rarely(source) { "bin" } else { "lib" };
    let target = object([
        ("kind", Json::Array(vec![text(kind)])),
        ("name", text(library)),
    ]);
    object([
        ("id", text(id)),
        ("name", text(id)),
        ("version", text("1.0.0")),
        ("manifest_path", text(&format!("/{folder}/Cargo.toml"))),
        ("metadata", metadata),
        ("targets", Json::Array(vec![target])),
        ("dependencies", Json::Array(declared)),
    ])
}

/// Chooses the dependencies of the crate at `place` among `libraries`, as its manifest declares
/// them and as Cargo resolves them.
fn dependencies(source: &mut Source, place: usize, libraries: &[&str]) -> (Vec<Json>, Vec<Json>) {
    let (mut declared, mut resolved) = (Vec::new(), Vec::new());
    if !rarely(source) {
        let name = "lunite-package";
        declared.push(object([("name", text(name))]));
        resolved.push(dependency(
            "lunite_package",
            "lunite",
            Json::Null,
            Json::Null,
        ));
    }
    for (to, library) in libraries.iter().enumerate() {
        // A crate seldom depends on itself, which only a dev-dependency may do.
        let wanted = if to == place {
            rarely(source)
        } else {
            source.below(3) == 1
        };
        if !wanted {
            continue;
        }
        let kind = [Json::Null, text("dev"), text("build")][index(source, 3)].clone();
        let target = if rarely(source) {
            text("cfg(unix)")
        } else {
            Json::Null
        };
        let optional = rarely(source);
        let name = match source.below(40) {
            0..20 => *library,
            39 => pick(source, &["string", "caf\u{e9}", "game"]),
            _ => ["my_game", "my_json", "my_text", "my_check", "my_util"][to],
        };
        let rename = if name == *library {
            Json::Null
        } else {
            text(&name.replace('_', "-"))
        };
        let id = format!("p{to}");
        declared.push(object([
            ("name", text(&id)),
            ("rename", rename),
            ("kind", kind.clone()),
            ("target", target.clone()),
            ("optional", Json::Bool(optional)),
        ]));
        resolved.push(dependency(name, &id, kind, target));
    }
    (declared, resolved)
}

/// Makes the node of the package `id` under `resolve`.
fn node(id: &str, resolved: Vec<Json>) -> Json {
    object([("id", text(id)), ("deps", Json::Array(resolved))])
}

/// Makes a dependency of a node.
fn dependency(name: &str, id: &str, kind: Json, target: Json) -> Json {
    let kind = object([("kind", kind), ("target", target)]);
    object([
        ("name", text(name)),
        ("pkg", text(id)),
        ("dep_kinds", Json::Array(vec![kind])),
    ])
}

/// Makes an object.
fn object<const N: usize>(entries: [(&str, Json); N]) -> Json {
    Json::Object(entries.map(|(key, value)| (key.to_owned(), value)).into())
}

/// Makes a string.
fn text(text: &str) -> Json {
    Json::String(text.to_owned())
}

/// Chooses true about once in 40 times.
fn rarely(source: &mut Source) -> bool {
    source.below(40) == 39
}

/// Chooses one of `from`.
fn pick(source: &mut Source, from: &[&'static str]) -> &'static str {
    from[index(source, from.len())]
}

/// Chooses an index below `len`.
fn index(source: &mut Source, len: usize) -> usize {
    usize::try_from(source.below(len as u64)).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use lunite_package::{MetadataError, ModuleGraph};
    use lunite_testkit::Source;

    use super::{generate, make, metadata, with_version};

    /// The inputs of the target's corpus.
    const CORPUS: [&[u8]; 3] = [
        include_bytes!("../corpus/metadata/workspace.json"),
        include_bytes!("../corpus/metadata/versions.json"),
        include_bytes!("../corpus/metadata/kinds.json"),
    ];

    /// The graph of a corpus input.
    fn graph(input: &[u8]) -> ModuleGraph {
        make(&with_version(input)).expect("the input makes a graph")
    }

    #[test]
    fn passes_input_that_is_not_the_output_of_cargo() {
        for input in [&b""[..], b"{}", b"[1,]", br#"{"packages": []}"#, b"\xff"] {
            metadata(input);
        }
    }

    #[test]
    fn fills_in_the_version_at_each_place() {
        let version = env!("CARGO_PKG_VERSION");
        let filled = with_version(b"LUNITE_VERSION, LUNITE_VERSIONLUNITE_VERSION LUNITE_");
        let expected = format!("{version}, {version}{version} LUNITE_");
        assert_eq!(String::from_utf8_lossy(&filled), expected);
        assert_eq!(with_version(b"1.0"), b"1.0");
    }

    #[test]
    fn passes_every_generated_workspace_and_each_with_its_second_half_cut_off() {
        for seed in 0..500 {
            let input = generate(&mut Source::from_seed(seed));
            metadata(&input);
            metadata(&input[..input.len() / 2]);
        }
    }

    #[test]
    fn generates_graphs_and_a_diagnostic_of_each_kind_but_the_limits() {
        let (mut graphs, mut diagnostics, mut unreadable) = (0, 0, 0);
        let mut codes = BTreeSet::new();
        for seed in 0..5_000 {
            let input = with_version(&generate(&mut Source::from_seed(seed)));
            let made = make(&input);
            graphs += usize::from(made.is_ok());
            unreadable += usize::from(matches!(made, Err(MetadataError::Files { .. })));
            if let Err(MetadataError::Manifest(error)) = made {
                diagnostics += 1;
                codes.insert(error.code());
            }
        }
        // So none is an input that Cargo couldn't have printed.
        assert_eq!(graphs + diagnostics + unreadable, 5_000);
        assert!((2_000..4_000).contains(&graphs), "{graphs} graphs");
        assert!(unreadable > 20, "{unreadable} with files that fail");
        assert_eq!(codes, (1..=15).collect::<BTreeSet<u16>>());
    }

    #[test]
    fn passes_every_workspace_of_its_corpus_which_each_make_a_graph() {
        for input in CORPUS {
            metadata(input);
        }
        let names = CORPUS.map(|input| format!("{:?}", graph(input)));
        assert_eq!(
            names,
            [
                r#"ModuleGraph { packages: ["game", "example_text", "example_check"] }"#,
                r#"ModuleGraph { packages: ["game", "json", "util", "json"] }"#,
                r#"ModuleGraph { packages: ["game", "json", "check", "text"] }"#,
            ]
        );
    }

    #[test]
    fn corpus_holds_two_versions_of_one_crate_for_two_dependents() {
        let graph = graph(CORPUS[1]);
        let game = graph.package("game").expect("the member is given");
        let util = graph.resolve(game, "util").expect("a dependency").package();
        let old = graph.resolve(game, "json").expect("one version");
        let new = graph.resolve(util, "json").expect("the other version");
        assert_ne!(old, new);
    }
}
