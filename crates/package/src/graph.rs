//! The module graph: [`ModuleGraph`], which holds the script crates of a program and says which
//! module each name in `require` means, depending on the crate that calls it.
//!
//! A crate is one node. [`ModuleGraph::of`] finds it by the address of its [`Package`], and
//! [`ModuleGraph::from_metadata`] by the ID that Cargo gives it, because two crates can share a
//! name: two versions of one crate always do, and two unrelated crates can. Each node maps the
//! names its scripts can use to other nodes, so looking up a name never searches the graph. Both
//! ways to build a graph make their nodes through [`Node`]'s methods, which check the names, so a
//! crate means the same in a host and in the tools.

use std::borrow::Cow;
use std::collections::HashMap;
use std::collections::hash_map::Entry;
use std::fmt;
use std::hash::Hash;
use std::num::NonZeroU32;
use std::path::{Path, PathBuf};
use std::ptr;

use crate::error::{GraphError, RequireError, split};
use crate::limits::Limits;
use crate::names::{self, NameError, is_lua_name, is_module_name};
use crate::package::Package;
use crate::scripts;

/// The script crates of a program, with the crates and the modules each one can require.
///
/// A crate's scripts can require every module of their own crate, and the root module and the
/// exported modules of each crate it depends on, under the name it gives that crate. Every other
/// name is an error, even one that another crate of the graph could use. The host's own modules,
/// which `require` finds first, aren't part of the graph.
///
/// ```
/// use lunite_package::{Dependency, Module, ModuleGraph, Package};
///
/// static JSON: Package = Package::new(
///     "json",
///     "1.4.0",
///     &[
///         Module::exported("", b"return require('json.lexer')"),
///         Module::private("lexer", b"return {}"),
///     ],
///     &[],
/// );
/// static GAME: Package = Package::new(
///     "game",
///     "0.3.1",
///     &[Module::private("rules", b"return require('json')")],
///     &[Dependency::new("json", &JSON)],
/// );
///
/// # fn main() -> Result<(), Box<dyn std::error::Error>> {
/// let graph = ModuleGraph::of(&[&GAME])?;
/// let game = graph.package("game").ok_or("the graph was given the crate")?;
///
/// let json = graph.resolve(game, "json")?;
/// assert_eq!(json.source(), b"return require('json.lexer')");
/// // The crate that holds the module can require what `game` can't.
/// assert!(graph.resolve(json.package(), "json.lexer").is_ok());
///
/// let private = graph.resolve(game, "json.lexer").unwrap_err();
/// assert_eq!(private.to_string(), "module 'json.lexer' is private to crate 'json'");
///
/// let unknown = graph.resolve(game, "util").unwrap_err();
/// assert_eq!(unknown.to_string(), "module 'util' not found");
/// assert_eq!(
///     unknown.hint().as_deref(),
///     Some("add the script crate `util` to `[dependencies]` in the `Cargo.toml` of `game`")
/// );
/// # Ok(())
/// # }
/// ```
#[derive(Clone)]
pub struct ModuleGraph {
    /// The crates, each at the place its [`PackageId`] gives: those given to the graph first, then
    /// the rest in the order a breadth-first walk of the dependencies finds them.
    nodes: Vec<Node>,
    /// The crates given to the graph, by name, which code outside every crate can require.
    given: Namespaces,
}

/// A name that a graph holds. It borrows the names of a [`Package`] compiled into the program, and
/// owns those that come from the JSON of `cargo metadata` and from files.
pub(crate) type Name = Cow<'static, str>;

/// The crates that some code can require, under the names it uses.
pub(crate) type Namespaces = HashMap<Name, PackageId>;

/// One script crate of a graph.
#[derive(Clone)]
pub(crate) struct Node {
    /// The crate's own name.
    name: Name,
    /// Each crate its scripts can require, itself included.
    namespaces: Namespaces,
    /// Each crate that only the scripts in its `tests/` and `examples/` can require: its
    /// dev-dependencies that aren't also dependencies.
    dev_namespaces: Namespaces,
    /// Its modules, by their name inside the crate.
    modules: HashMap<Name, NodeModule>,
    /// Where its files are, unless it is compiled into the program.
    files: Option<Files>,
}

/// Where the files of a crate are, which only a graph that `cargo metadata` gave knows.
#[derive(Clone)]
pub(crate) struct Files {
    /// The crate's folder, which holds its `Cargo.toml`.
    folder: PathBuf,
    /// The name of each module and the path of its file, relative to `src/`, sorted by name.
    pub(crate) modules: Vec<(String, String)>,
}

impl Files {
    pub(crate) fn new(folder: PathBuf, modules: Vec<(String, String)>) -> Self {
        Self { folder, modules }
    }
}

/// One module of a [`Node`].
#[derive(Clone)]
struct NodeModule {
    source: Cow<'static, [u8]>,
    exported: bool,
}

/// A script crate of a [`ModuleGraph`]. Two versions of one crate have an ID each.
///
/// An ID means something only in the graph that gave it. In another graph, it names whichever
/// crate has its place there, or none.
///
/// Each ID converts into a number and back, for a program that marks code with the crate it
/// belongs to, as the `lunite` crate marks each chunk it loads.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub struct PackageId(NonZeroU32);

impl PackageId {
    /// The ID of the first crate of every graph.
    pub(crate) const FIRST: Self = Self(NonZeroU32::MIN);

    /// The place of the crate in its graph's list, counted from 0.
    fn place(self) -> usize {
        // A `usize` holds every `u32` on the targets Lunite runs on.
        usize::try_from(self.0.get() - 1).unwrap_or(usize::MAX)
    }
}

impl From<PackageId> for NonZeroU32 {
    fn from(id: PackageId) -> Self {
        id.0
    }
}

impl From<NonZeroU32> for PackageId {
    /// Returns the ID that converts into `number`, which names a crate only in the graph whose ID
    /// the number came from.
    fn from(number: NonZeroU32) -> Self {
        Self(number)
    }
}

impl fmt::Debug for PackageId {
    /// Writes the crate's place in its graph, counted from 0.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_tuple("PackageId").field(&self.place()).finish()
    }
}

/// The module that a name in `require` means: the crate that holds it, its name there, and its
/// source. The crate and the name tell each module of a graph from every other.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct ModuleRef<'graph> {
    package: PackageId,
    name: &'graph str,
    source: &'graph [u8],
}

impl ModuleGraph {
    /// Makes the graph of `packages` and of every script crate they depend on, under the default
    /// [`Limits`]. A host gives it the `PACKAGE` of each script crate it uses.
    ///
    /// Each `Package` is a crate of its own, told from others by its address, so it is a `static`,
    /// never a `const`. Giving one twice is the same as giving it once.
    ///
    /// # Errors
    ///
    /// Returns a [`GraphError`] when a crate, a dependency, or a module has a name it can't have,
    /// when one name means two things, or when the crates pass a limit.
    pub fn of(packages: &[&'static Package]) -> Result<Self, GraphError> {
        Self::of_with(packages, &Limits::default())
    }

    /// Makes the graph that [`ModuleGraph::of`] makes, under `limits`.
    ///
    /// # Errors
    ///
    /// Returns the errors of [`ModuleGraph::of`].
    pub fn of_with(packages: &[&'static Package], limits: &Limits) -> Result<Self, GraphError> {
        let mut found = Found::new(limits);
        let mut given = Namespaces::new();
        for &package in packages {
            let id = found.id(ptr::from_ref(package), package)?;
            give(&mut given, package.name().into(), id)?;
        }
        let mut nodes = Vec::new();
        while let Some((package, id)) = found.next(nodes.len()) {
            nodes.push(Node::of(package, id, &mut found, limits)?);
        }
        Ok(Self::new(nodes, given))
    }

    /// Makes the graph of `nodes`, each at the place its ID gives, where `given` holds the crates
    /// that code outside every crate can require. Every ID that a node or `given` holds must be the
    /// ID of a node.
    pub(crate) fn new(nodes: Vec<Node>, given: Namespaces) -> Self {
        Self { nodes, given }
    }

    /// Returns the crate named `name` among those given to the graph, or `None` when there is none.
    /// It doesn't look among their dependencies, where two versions can share a name.
    #[must_use]
    pub fn package(&self, name: &str) -> Option<PackageId> {
        self.given.get(name).copied()
    }

    /// Returns the own name of the crate `id`, or `None` when the graph has no such crate.
    #[must_use]
    pub fn package_name(&self, id: PackageId) -> Option<&str> {
        self.nodes.get(id.place()).map(|node| node.name.as_ref())
    }

    /// Returns the crate whose `Cargo.toml` is in `folder`, or `None` when the graph has no such
    /// crate. `folder` must be written as `cargo metadata` writes it, as an absolute path without
    /// `.` or `..`. Only a graph that [`ModuleGraph::from_metadata`] makes knows the folders of its
    /// crates.
    #[must_use]
    pub fn package_in(&self, folder: &Path) -> Option<PackageId> {
        let is_there = |files: &Files| files.folder == folder;
        self.nodes
            .iter()
            .find(|node| node.files.as_ref().is_some_and(is_there))
            // Each crate finds itself under its own name.
            .and_then(|node| node.namespaces.get(&node.name).copied())
    }

    /// Returns the text of `src/scripts.rs`, the file that gives the crate `id` its
    /// [`Package`] in a host. `lunite sync` writes it.
    ///
    /// The text names each module's file, says which modules are exported, and names each script
    /// crate that this one depends on, but not its dev-dependencies. Both lists are sorted by name,
    /// so the same crate gives the same text, byte for byte, on every platform.
    ///
    /// It returns `None` when the graph has no such crate, or was made by [`ModuleGraph::of`],
    /// which knows no files. [`scripts_file`](crate::scripts_file) gives the text for a crate that
    /// Cargo doesn't list yet, and shows its form.
    #[must_use]
    pub fn scripts_file(&self, id: PackageId) -> Option<String> {
        let node = self.nodes.get(id.place())?;
        node.files.as_ref().map(|files| scripts::write(node, files))
    }

    /// Checks that `module`, the whole name of a module that a host adds for `require`, hides no
    /// crate: `require` finds the host's modules first, so a host's `json` or `json.extra` would
    /// come before the modules of a crate, or of a dependency, named `json`.
    ///
    /// # Errors
    ///
    /// Returns [`NameError::HostCrate`] when a crate of the graph has the first part of `module` as
    /// its own name, or [`NameError::HostDependency`] when a crate gives that name to a dependency
    /// or a dev-dependency, for the first such crate the graph found.
    pub fn check_host_module(&self, module: &str) -> Result<(), NameError> {
        let (name, _) = split(module);
        self.nodes
            .iter()
            .find(|node| {
                node.namespaces.contains_key(name) || node.dev_namespaces.contains_key(name)
            })
            .map_or(Ok(()), |node| {
                Err(if node.name == name {
                    NameError::HostCrate {
                        name: name.into(),
                        module: module.into(),
                    }
                } else {
                    NameError::HostDependency {
                        name: name.into(),
                        dependent: node.name.clone().into_owned(),
                        module: module.into(),
                    }
                })
            })
    }

    /// Returns the module that `name` means to the scripts of the crate `from`: one of its own, or
    /// the root module or an exported one of a crate it depends on.
    ///
    /// # Errors
    ///
    /// Returns [`RequireError::UnknownCrate`] when the first part of `name` is neither the crate's
    /// own name nor a dependency's, [`RequireError::UnknownModule`] when that crate has no such
    /// module, and [`RequireError::Private`] when the module is another crate's and private.
    pub fn resolve(&self, from: PackageId, name: &str) -> Result<ModuleRef<'_>, RequireError> {
        let Some(node) = self.nodes.get(from.place()) else {
            return Err(unknown_crate(name, None));
        };
        let package = node
            .namespaces
            .get(split(name).0)
            .ok_or_else(|| unknown_crate(name, Some(node)))?;
        self.find(name, *package, Some(from))
    }

    /// Returns the module that `name` means to a script under the `tests/` or `examples/` folder of
    /// the crate `of`. Such a script sees the crate as a dependent does: its root module and its
    /// exported ones, with those of the crates it depends on and dev-depends on. Only a graph that
    /// [`ModuleGraph::from_metadata`] makes knows the dev-dependencies, because Cargo doesn't
    /// compile them into a host.
    ///
    /// # Errors
    ///
    /// Returns the errors of [`ModuleGraph::resolve`], with [`RequireError::UnknownDevCrate`] in
    /// place of [`RequireError::UnknownCrate`] when the graph holds the crate `of`, and with
    /// [`RequireError::Private`] for a private module of that crate too.
    pub fn resolve_in_tests(
        &self,
        of: PackageId,
        name: &str,
    ) -> Result<ModuleRef<'_>, RequireError> {
        let Some(node) = self.nodes.get(of.place()) else {
            return Err(unknown_crate(name, None));
        };
        let (namespace, _) = split(name);
        let package = node
            .namespaces
            .get(namespace)
            .or_else(|| node.dev_namespaces.get(namespace))
            .ok_or_else(|| RequireError::UnknownDevCrate {
                name: name.into(),
                from: node.name.clone().into_owned(),
            })?;
        self.find(name, *package, None)
    }

    /// Returns the module that `name` means to code outside every crate, such as a chunk that the
    /// host loads: the root module or an exported one of a crate given to the graph, by the
    /// crate's own name. The crates those depend on can't be reached this way, because two versions
    /// of one crate could share the name.
    ///
    /// # Errors
    ///
    /// Returns the errors of [`ModuleGraph::resolve`], with no crate in
    /// [`RequireError::UnknownCrate`].
    pub fn resolve_outside(&self, name: &str) -> Result<ModuleRef<'_>, RequireError> {
        let package = self
            .given
            .get(split(name).0)
            .ok_or_else(|| unknown_crate(name, None))?;
        self.find(name, *package, None)
    }

    /// Looks up `name`, whose first part means the crate `package` to the code that asks: the
    /// scripts of the crate `from`, or code outside every crate when it is `None`.
    fn find(
        &self,
        name: &str,
        package: PackageId,
        from: Option<PackageId>,
    ) -> Result<ModuleRef<'_>, RequireError> {
        // Every ID that the graph holds is the place of a node, since each way to build a graph
        // makes a node for each crate it finds. The methods check the IDs that callers give.
        let node = &self.nodes[package.place()];
        let (_, module) = split(name);
        // An empty name is the root module's only when no dot comes before it.
        let found = match module {
            None => node.modules.get_key_value(""),
            Some("") => None,
            Some(module) => node.modules.get_key_value(module),
        };
        match found {
            None => Err(RequireError::UnknownModule {
                name: name.into(),
                package: node.name.clone().into_owned(),
            }),
            // The root module is never private, whatever a package written by hand says.
            Some((own, found)) if module.is_none() || found.exported || from == Some(package) => {
                Ok(ModuleRef {
                    package,
                    name: own,
                    source: &found.source,
                })
            }
            Some(_) => Err(RequireError::Private {
                name: name.into(),
                package: node.name.clone().into_owned(),
            }),
        }
    }
}

/// The error of a name whose first part names no crate that the scripts of the crate of `from`, or
/// code outside every crate when it is `None`, can see.
fn unknown_crate(name: &str, from: Option<&Node>) -> RequireError {
    RequireError::UnknownCrate {
        name: name.into(),
        from: from.map(|node| node.name.clone().into_owned()),
    }
}

/// Adds the crate `id`, whose own name is `name`, to the crates given to a graph.
pub(crate) fn give(given: &mut Namespaces, name: Name, id: PackageId) -> Result<(), GraphError> {
    match given.entry(name) {
        Entry::Occupied(entry) if *entry.get() != id => Err(GraphError::DuplicatePackage {
            name: entry.key().clone().into_owned(),
        }),
        entry => {
            entry.or_insert(id);
            Ok(())
        }
    }
}

impl fmt::Debug for ModuleGraph {
    /// Writes the names of the graph's crates, in the order the graph found them.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let names: Vec<&str> = self.nodes.iter().map(|node| node.name.as_ref()).collect();
        f.debug_struct("ModuleGraph")
            .field("packages", &names)
            .finish()
    }
}

impl Node {
    /// Checks the names of `package`, whose ID is `id`, and makes its node, adding its dependencies
    /// to `found`.
    fn of(
        package: &'static Package,
        id: PackageId,
        found: &mut Found<*const Package, &'static Package>,
        limits: &Limits,
    ) -> Result<Self, GraphError> {
        let mut node = Self::new(package.name().into(), id)?;
        for dependency in package.dependencies() {
            let to = dependency.package();
            let id = found.id(ptr::from_ref(to), to)?;
            node.add_dependency(dependency.name().into(), id)?;
        }
        node.reserve_modules(package.modules().len(), limits)?;
        for module in package.modules() {
            let source = module.source().into();
            node.add_module(module.name().into(), source, module.is_exported(), limits)?;
        }
        Ok(node)
    }

    /// Makes the node of the crate named `name`, whose ID is `id`, with no modules or dependencies
    /// yet. It checks the name.
    pub(crate) fn new(name: Name, id: PackageId) -> Result<Self, GraphError> {
        if !is_lua_name(&name) {
            return Err(GraphError::InvalidCrateName {
                name: name.into_owned(),
            });
        }
        names::check_crate(&name)?;
        Ok(Self {
            namespaces: HashMap::from([(name.clone(), id)]),
            dev_namespaces: HashMap::new(),
            modules: HashMap::new(),
            files: None,
            name,
        })
    }

    /// Adds a dependency on the crate `id`, which the crate calls `name`. It checks the name.
    pub(crate) fn add_dependency(&mut self, name: Name, id: PackageId) -> Result<(), GraphError> {
        self.check_dependency(&name)?;
        match self.namespaces.entry(name) {
            Entry::Occupied(entry) => Err(GraphError::DuplicateNamespace {
                name: entry.key().clone().into_owned(),
                package: self.name.clone().into_owned(),
            }),
            Entry::Vacant(entry) => {
                entry.insert(id);
                Ok(())
            }
        }
    }

    /// Adds a dev-dependency on the crate `id`, which the crate calls `name`, once every dependency
    /// is added. It checks the name. A crate can be both a dependency and a dev-dependency, and a
    /// crate can dev-depend on itself, as Cargo allows, so a name may come twice for one crate.
    pub(crate) fn add_dev_dependency(
        &mut self,
        name: Name,
        id: PackageId,
    ) -> Result<(), GraphError> {
        self.check_dependency(&name)?;
        let known = self.namespaces.get(&name);
        match known.or_else(|| self.dev_namespaces.get(&name)) {
            Some(&other) if other != id => Err(GraphError::DuplicateNamespace {
                name: name.into_owned(),
                package: self.name.clone().into_owned(),
            }),
            Some(_) => Ok(()),
            None => {
                self.dev_namespaces.insert(name, id);
                Ok(())
            }
        }
    }

    /// Checks the name that the crate gives a dependency.
    fn check_dependency(&self, name: &str) -> Result<(), GraphError> {
        if !is_lua_name(name) {
            return Err(GraphError::InvalidDependencyName {
                name: name.into(),
                dependent: self.name.clone().into_owned(),
            });
        }
        Ok(names::check_dependency(&self.name, name)?)
    }

    /// Checks the number of the crate's modules, and makes room for them.
    pub(crate) fn reserve_modules(
        &mut self,
        count: usize,
        limits: &Limits,
    ) -> Result<(), GraphError> {
        if count > limits.modules {
            return Err(GraphError::TooManyModules {
                package: self.name.clone().into_owned(),
                count,
                limit: limits.modules,
            });
        }
        self.modules.reserve(count);
        Ok(())
    }

    /// Adds the module `name`, which other crates can require when it is `exported`. It checks the
    /// name.
    pub(crate) fn add_module(
        &mut self,
        name: Name,
        source: Cow<'static, [u8]>,
        exported: bool,
        limits: &Limits,
    ) -> Result<(), GraphError> {
        if name.len() > limits.name_len {
            return Err(GraphError::ModuleNameTooLong {
                package: self.name.clone().into_owned(),
                len: name.len(),
                limit: limits.name_len,
            });
        }
        if !is_module_name(&name) {
            return Err(GraphError::InvalidModuleName {
                name: name.into_owned(),
                package: self.name.clone().into_owned(),
            });
        }
        match self.modules.entry(name) {
            Entry::Occupied(entry) => Err(GraphError::DuplicateModule {
                name: entry.key().clone().into_owned(),
                package: self.name.clone().into_owned(),
            }),
            Entry::Vacant(entry) => {
                entry.insert(NodeModule { source, exported });
                Ok(())
            }
        }
    }

    /// The crate's own name.
    pub(crate) fn name(&self) -> &str {
        &self.name
    }

    /// Whether the crate holds the module `name`.
    pub(crate) fn has_module(&self, name: &str) -> bool {
        self.modules.contains_key(name)
    }

    /// Whether other crates can require the module `name`.
    pub(crate) fn is_exported(&self, name: &str) -> bool {
        self.modules.get(name).is_some_and(|module| module.exported)
    }

    /// The names that the crate gives the script crates it depends on, sorted.
    pub(crate) fn dependencies(&self) -> Vec<&str> {
        let names = self.namespaces.keys().map(AsRef::as_ref);
        let mut names: Vec<&str> = names.filter(|name| *name != self.name).collect();
        names.sort_unstable();
        names
    }

    /// Says where the crate's files are.
    pub(crate) fn set_files(&mut self, files: Files) {
        self.files = Some(files);
    }
}

/// The crates found so far, each a `T` with the ID of its place in the list, and told from the
/// others by a key of type `K`.
///
/// A node can find more crates. They wait in the list, not on the call stack, and each is found
/// once, so a long chain can't overflow the stack and a loop ends.
pub(crate) struct Found<K, T> {
    crates: Vec<(T, PackageId)>,
    ids: HashMap<K, PackageId>,
    /// The most crates the list may hold.
    limit: usize,
}

impl<K: Eq + Hash, T: Copy> Found<K, T> {
    /// Makes an empty list, which `limits` bounds.
    pub(crate) fn new(limits: &Limits) -> Self {
        Self {
            crates: Vec::new(),
            ids: HashMap::new(),
            limit: limits.packages,
        }
    }

    /// Returns the ID of the crate whose key is `key`, which joins the list the first time it is
    /// found.
    pub(crate) fn id(&mut self, key: K, found: T) -> Result<PackageId, GraphError> {
        match self.ids.entry(key) {
            Entry::Occupied(entry) => Ok(*entry.get()),
            Entry::Vacant(entry) => {
                let place = self.crates.len();
                let id = u32::try_from(place)
                    .ok()
                    .filter(|_| place < self.limit)
                    .and_then(|place| NonZeroU32::MIN.checked_add(place))
                    .map(PackageId)
                    .ok_or(GraphError::TooManyPackages { limit: self.limit })?;
                self.crates.push((found, id));
                Ok(*entry.insert(id))
            }
        }
    }

    /// Returns the crate at `place` in the list, counted from 0, with its ID.
    pub(crate) fn next(&self, place: usize) -> Option<(T, PackageId)> {
        self.crates.get(place).copied()
    }
}

impl<'graph> ModuleRef<'graph> {
    /// The crate that holds the module, whose names its own calls of `require` use.
    #[must_use]
    pub const fn package(&self) -> PackageId {
        self.package
    }

    /// The module's name inside its crate, which is empty for the root module.
    #[must_use]
    pub const fn name(&self) -> &'graph str {
        self.name
    }

    /// The bytes of the module's file.
    #[must_use]
    pub const fn source(&self) -> &'graph [u8] {
        self.source
    }
}

impl fmt::Debug for ModuleRef<'_> {
    /// Writes the module's crate and name, and the length of its source in place of its bytes, as
    /// [`Module`](crate::Module) does.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ModuleRef")
            .field("package", &self.package)
            .field("name", &self.name)
            .field("len", &self.source.len())
            .finish()
    }
}
