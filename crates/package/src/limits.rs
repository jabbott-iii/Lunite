//! The limits that keep building a [`ModuleGraph`](crate::ModuleGraph) bounded: [`Limits`], which
//! a caller can set. They are a module of their own because every way to build a graph reads them.

/// The limits a caller sets on the script crates of one graph, which come from other people.
///
/// [`Limits::default`] gives 10,000 script crates, 10,000 modules in each, 256 bytes for a module's
/// name, and 64 MB for the output of `cargo metadata`. A graph past a limit is an error, found
/// before the graph takes more memory. The length of a module's source has no limit here: the state
/// that loads the module sets one, and [`Files`](crate::Files) can refuse a file.
///
/// ```
/// use lunite_package::{GraphError, Limits, Module, ModuleGraph, Package};
///
/// static PACKAGE: Package = Package::new(
///     "game",
///     "0.1.0",
///     &[Module::exported("", b""), Module::private("rules", b"")],
///     &[],
/// );
///
/// let mut limits = Limits::default();
/// limits.modules = 1;
/// let error = ModuleGraph::of_with(&[&PACKAGE], &limits).unwrap_err();
/// assert_eq!(
///     error,
///     GraphError::TooManyModules { package: "game".into(), count: 2, limit: 1 }
/// );
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub struct Limits {
    /// The most script crates in one graph, with each version of a crate counted as one.
    pub packages: usize,
    /// The most modules in one crate.
    pub modules: usize,
    /// The length of the longest module name, in bytes, without the crate's name before it.
    pub name_len: usize,
    /// The limits on the output of `cargo metadata`, which
    /// [`ModuleGraph::from_metadata`](crate::ModuleGraph::from_metadata) reads: its length and how
    /// deep it nests. Reading it can take up to 28 bytes of memory for each byte.
    pub json: lunite_json::Limits,
}

impl Default for Limits {
    /// Returns 10,000 script crates, 10,000 modules in each, names of 256 bytes, and JSON of 64 MB
    /// that nests 128 levels deep.
    fn default() -> Self {
        Self {
            packages: 10_000,
            modules: 10_000,
            name_len: 256,
            json: lunite_json::Limits::default(),
        }
    }
}
