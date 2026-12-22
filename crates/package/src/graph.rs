//! The module graph: [`ModuleGraph`], which holds the script crates of a program and says which
//! module each name in `require` means, depending on the crate that calls it.
//!
//! A crate is one node, found by the address of its [`Package`], because two crates can share a
//! name: two versions of one crate always do, and two unrelated crates can. Each node maps the
//! names its scripts can use to other nodes, so looking up a name never searches the graph.

use std::collections::HashMap;
use std::collections::hash_map::Entry;
use std::fmt;
use std::num::NonZeroU32;
use std::ptr;

use crate::error::{GraphError, RequireError, split};
use crate::limits::Limits;
use crate::names::{NameError, is_lua_name, is_module_name};
use crate::package::{Module, Package};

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
    given: HashMap<&'static str, PackageId>,
}

/// One script crate of a graph.
#[derive(Clone)]
struct Node {
    /// The crate's own name.
    name: &'static str,
    /// Each crate its scripts can require, itself included, under the name they use.
    namespaces: HashMap<&'static str, PackageId>,
    /// Its modules, by their name inside the crate.
    modules: HashMap<&'static str, &'static Module>,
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
        let mut found = Found::default();
        let mut given = HashMap::new();
        for &package in packages {
            let id = found.id(package, limits)?;
            if given
                .insert(package.name(), id)
                .is_some_and(|other| other != id)
            {
                return Err(GraphError::DuplicatePackage {
                    name: package.name().into(),
                });
            }
        }
        // Each node can find more packages. They wait in a list, not on the call stack, and each
        // is found once, so a long chain can't overflow the stack and a loop ends.
        let mut nodes = Vec::new();
        while let Some(&(package, id)) = found.packages.get(nodes.len()) {
            nodes.push(Node::new(package, id, &mut found, limits)?);
        }
        Ok(Self { nodes, given })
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
        self.nodes.get(id.place()).map(|node| node.name)
    }

    /// Checks that `module`, the whole name of a module that a host adds for `require`, hides no
    /// crate: `require` finds the host's modules first, so a host's `json` or `json.extra` would
    /// come before the modules of a crate, or of a dependency, named `json`.
    ///
    /// # Errors
    ///
    /// Returns [`NameError::HostCrate`] when a crate of the graph has the first part of `module` as
    /// its own name, or [`NameError::HostDependency`] when a crate gives that name to a dependency,
    /// for the first such crate the graph found.
    pub fn check_host_module(&self, module: &str) -> Result<(), NameError> {
        let (name, _) = split(module);
        self.nodes
            .iter()
            .find(|node| node.namespaces.contains_key(name))
            .map_or(Ok(()), |node| {
                Err(if node.name == name {
                    NameError::HostCrate {
                        name: name.into(),
                        module: module.into(),
                    }
                } else {
                    NameError::HostDependency {
                        name: name.into(),
                        dependent: node.name.into(),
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
        match self.nodes.get(from.place()) {
            Some(node) => self.find(name, &node.namespaces, Some(from)),
            None => Err(RequireError::UnknownCrate {
                name: name.into(),
                from: None,
            }),
        }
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
        self.find(name, &self.given, None)
    }

    /// Looks up `name` for the scripts of the crate `from`, or for code outside every crate when
    /// it is `None`, which see the crates in `namespaces`.
    fn find(
        &self,
        name: &str,
        namespaces: &HashMap<&'static str, PackageId>,
        from: Option<PackageId>,
    ) -> Result<ModuleRef<'_>, RequireError> {
        let (namespace, module) = split(name);
        let Some(&package) = namespaces.get(namespace) else {
            return Err(RequireError::UnknownCrate {
                name: name.into(),
                from: from.map(|from| self.node(from).name.into()),
            });
        };
        let node = self.node(package);
        // An empty name is the root module's only when no dot comes before it.
        let found = match module {
            None => node.modules.get(""),
            Some("") => None,
            Some(module) => node.modules.get(module),
        };
        match found {
            None => Err(RequireError::UnknownModule {
                name: name.into(),
                package: node.name.into(),
            }),
            // The root module is never private, whatever a package written by hand says.
            Some(found) if module.is_none() || found.is_exported() || from == Some(package) => {
                Ok(ModuleRef {
                    package,
                    name: found.name(),
                    source: found.source(),
                })
            }
            Some(_) => Err(RequireError::Private {
                name: name.into(),
                package: node.name.into(),
            }),
        }
    }

    /// Returns the node of a crate of this graph.
    fn node(&self, id: PackageId) -> &Node {
        // Every ID that the graph holds is the place of a node, since `of_with` makes a node for
        // each package it finds; `resolve` checks the ones that callers give.
        &self.nodes[id.place()]
    }
}

impl fmt::Debug for ModuleGraph {
    /// Writes the names of the graph's crates, in the order the graph found them.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let names: Vec<&str> = self.nodes.iter().map(|node| node.name).collect();
        f.debug_struct("ModuleGraph")
            .field("packages", &names)
            .finish()
    }
}

impl Node {
    /// Checks the names of `package`, whose ID is `id`, and makes its node, adding its dependencies
    /// to `found`.
    fn new(
        package: &'static Package,
        id: PackageId,
        found: &mut Found,
        limits: &Limits,
    ) -> Result<Self, GraphError> {
        let name = package.name();
        if !is_lua_name(name) {
            return Err(GraphError::InvalidCrateName { name: name.into() });
        }
        package.check_names()?;
        let mut namespaces = HashMap::from([(name, id)]);
        for dependency in package.dependencies() {
            if !is_lua_name(dependency.name()) {
                return Err(GraphError::InvalidDependencyName {
                    name: dependency.name().into(),
                    dependent: name.into(),
                });
            }
            let id = found.id(dependency.package(), limits)?;
            if namespaces.insert(dependency.name(), id).is_some() {
                return Err(GraphError::DuplicateNamespace {
                    name: dependency.name().into(),
                    package: name.into(),
                });
            }
        }
        Ok(Self {
            name,
            namespaces,
            modules: modules(package, limits)?,
        })
    }
}

/// Checks the names of the modules of `package`, and returns the modules by name.
fn modules(
    package: &'static Package,
    limits: &Limits,
) -> Result<HashMap<&'static str, &'static Module>, GraphError> {
    let count = package.modules().len();
    if count > limits.modules {
        return Err(GraphError::TooManyModules {
            package: package.name().into(),
            count,
            limit: limits.modules,
        });
    }
    let mut modules = HashMap::with_capacity(count);
    for module in package.modules() {
        let name = module.name();
        if name.len() > limits.name_len {
            return Err(GraphError::ModuleNameTooLong {
                package: package.name().into(),
                len: name.len(),
                limit: limits.name_len,
            });
        }
        if !is_module_name(name) {
            return Err(GraphError::InvalidModuleName {
                name: name.into(),
                package: package.name().into(),
            });
        }
        if modules.insert(name, module).is_some() {
            return Err(GraphError::DuplicateModule {
                name: name.into(),
                package: package.name().into(),
            });
        }
    }
    Ok(modules)
}

/// The packages found so far, each with the ID of its place in the list.
#[derive(Default)]
struct Found {
    packages: Vec<(&'static Package, PackageId)>,
    ids: HashMap<*const Package, PackageId>,
}

impl Found {
    /// Returns the ID of `package`, which joins the list the first time it is found.
    fn id(&mut self, package: &'static Package, limits: &Limits) -> Result<PackageId, GraphError> {
        match self.ids.entry(ptr::from_ref(package)) {
            Entry::Occupied(entry) => Ok(*entry.get()),
            Entry::Vacant(entry) => {
                let place = self.packages.len();
                let id = u32::try_from(place)
                    .ok()
                    .filter(|_| place < limits.packages)
                    .and_then(|place| NonZeroU32::MIN.checked_add(place))
                    .map(PackageId)
                    .ok_or(GraphError::TooManyPackages {
                        limit: limits.packages,
                    })?;
                self.packages.push((package, id));
                Ok(*entry.insert(id))
            }
        }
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
    /// [`Module`] does.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ModuleRef")
            .field("package", &self.package)
            .field("name", &self.name)
            .field("len", &self.source.len())
            .finish()
    }
}
