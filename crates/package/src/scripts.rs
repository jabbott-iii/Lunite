//! The text of a script crate's generated file, `src/scripts.rs`, which defines its
//! [`Package`](crate::Package): [`scripts_file`] gives that of a crate that Cargo doesn't list
//! yet, and [`ModuleGraph::scripts_file`](crate::ModuleGraph::scripts_file) that of any other. The
//! writer is in this crate because the text calls the constructors of [`crate::package`], so the
//! two change together.

use std::path::PathBuf;

use crate::error::GraphError;
use crate::graph::{Files, Node, PackageId};
use crate::limits::Limits;
use crate::names::module_name;

/// The words that Rust reserves, in every edition up to 2024, and that a crate can have as its
/// name. A path holds one of them only as a raw identifier, such as `r#type`. A crate can't be
/// named `crate`, `self`, `super`, or `Self`, which have no raw form.
const KEYWORDS: [&str; 48] = [
    "abstract", "as", "async", "await", "become", "box", "break", "const", "continue", "do", "dyn",
    "else", "enum", "extern", "false", "final", "fn", "for", "gen", "if", "impl", "in", "let",
    "loop", "macro", "match", "mod", "move", "mut", "override", "priv", "pub", "ref", "return",
    "static", "struct", "trait", "true", "try", "type", "typeof", "unsafe", "unsized", "use",
    "virtual", "where", "while", "yield",
];

/// Returns the text of `src/scripts.rs` for a new script crate, one that Cargo doesn't list yet.
/// Its library is named `name`, `paths` are its files under `src/`, relative to it, with `/`
/// between their parts, and it exports only its root module and depends on no script crate.
///
/// The text holds one line for each path that [`module_name`] says is a module, sorted by name, so
/// the same files give the same text whatever order they come in. Once Cargo lists the crate,
/// [`ModuleGraph::scripts_file`](crate::ModuleGraph::scripts_file) gives the text with its exports
/// and its dependencies.
///
/// ```
/// use lunite_package::scripts_file;
///
/// # fn main() -> Result<(), lunite_package::GraphError> {
/// let paths = ["rules.lit", "lib.rs", "init.lit", "main.lit"].map(String::from);
/// assert_eq!(
///     scripts_file("game", &paths)?,
///     r#"// Written by `lunite sync` from Cargo.toml and the files under src/. Don't edit it by hand.
///
/// use lunite_package::{Module, Package};
///
/// /// The Lunite modules of this crate.
/// #[rustfmt::skip]
/// pub static PACKAGE: Package = Package::new(
///     "game",
///     env!("CARGO_PKG_VERSION"),
///     &[
///         Module::exported("", include_bytes!("init.lit")),
///         Module::private("rules", include_bytes!("rules.lit")),
///     ],
///     &[],
/// );
/// "#
/// );
/// # Ok(())
/// # }
/// ```
///
/// # Errors
///
/// Returns the [`GraphError`] that [`ModuleGraph::of`](crate::ModuleGraph::of) gives for a crate
/// whose name no crate can have, that holds two modules of one name, or that passes a limit of
/// [`Limits::default`].
pub fn scripts_file(name: &str, paths: &[String]) -> Result<String, GraphError> {
    let limits = Limits::default();
    let mut node = Node::new(name.to_owned().into(), PackageId::FIRST)?;
    let files = Files::new(PathBuf::new(), modules(paths.iter().cloned()));
    node.reserve_modules(files.modules.len(), &limits)?;
    for (module, _) in &files.modules {
        let source = b"".as_slice().into();
        node.add_module(module.clone().into(), source, module.is_empty(), &limits)?;
    }
    Ok(write(&node, &files))
}

/// Returns the name and the path of each module in `paths`, files under a crate's `src/`, sorted,
/// so that the same files give the same list whatever order they come in.
pub(crate) fn modules(paths: impl IntoIterator<Item = String>) -> Vec<(String, String)> {
    let mut modules: Vec<(String, String)> = paths
        .into_iter()
        .filter_map(|path| Some((module_name(&path)?, path)))
        .collect();
    modules.sort_unstable();
    modules
}

/// Writes the file of the crate `node`, whose modules are in `files`.
///
/// Every name and path that a node holds is made of ASCII letters, digits, `_`, `.`, and `/`, so
/// each stands in a Rust string as it is. `rustfmt` skips the `static`, because how it breaks a
/// line depends on the line's length and on the project's settings, and a formatted file would
/// differ from this text.
pub(crate) fn write(node: &Node, files: &Files) -> String {
    let dependencies = node.dependencies();
    let mut names = vec!["Package"];
    if !files.modules.is_empty() {
        names.insert(0, "Module");
    }
    if !dependencies.is_empty() {
        names.insert(0, "Dependency");
    }
    let names = match names[..] {
        [name] => name.to_owned(),
        _ => format!("{{{}}}", names.join(", ")),
    };
    let modules = files.modules.iter().map(|(name, path)| {
        let constructor = if node.is_exported(name) {
            "exported"
        } else {
            "private"
        };
        format!("Module::{constructor}(\"{name}\", include_bytes!(\"{path}\"))")
    });
    let dependencies = dependencies.iter().map(|name| {
        let raw = if KEYWORDS.contains(name) { "r#" } else { "" };
        // The `::` keeps a crate named `Package` apart from the type above.
        format!("Dependency::new(\"{name}\", &::{raw}{name}::PACKAGE)")
    });
    format!(
        "\
// Written by `lunite sync` from Cargo.toml and the files under src/. Don't edit it by hand.

use lunite_package::{names};

/// The Lunite modules of this crate.
#[rustfmt::skip]
pub static PACKAGE: Package = Package::new(
    \"{}\",
    env!(\"CARGO_PKG_VERSION\"),
    {},
    {},
);
",
        node.name(),
        array(modules),
        array(dependencies),
    )
}

/// Writes a reference to an array that holds `items`, each on a line of its own.
fn array(items: impl Iterator<Item = String>) -> String {
    let lines: String = items.map(|item| format!("        {item},\n")).collect();
    if lines.is_empty() {
        "&[]".into()
    } else {
        format!("&[\n{lines}    ]")
    }
}
