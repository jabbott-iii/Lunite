# Subsystem: `lunite-package`

`lunite-package` turns Rust crates that hold Lunite modules into the module graph that `require`
follows. Such a crate is called a script crate: `Cargo.toml` is its manifest, Cargo resolves,
fetches, locks, and publishes it, and crates.io is its registry (ADR-0081: Lunite packages are
Rust crates, managed by Cargo and published on crates.io). A Rust host compiles script crates into
its binary, and `lunite run` reads their modules from the folders Cargo gives. The crate holds the
`Package` type that a script crate exposes, the rules for module names, and the graph, for the
embedding API and the analysis tools alike. It does no input or output of its own: `lunite-cli` runs
Cargo and reads the files. M4 builds it: M4.2 built the `Package` type and the rules for names as
this spec describes, M4.3 built the graph of the crates in a host, M4.4 built the states whose
`require` follows it, M4.5 built the graph from `cargo metadata`, and M4.6 built the generated
file and the commands of `lunite` that run Cargo and read the files.

ADR-0081 keeps the rules for modules of ADR-0038 (packages and modules, as Cargo has). ADR-0082
settles the generated file, the tool settings, the commands, and how `lunite` runs Cargo.

## Why script crates

Lua finds a module by trying the patterns in `package.path`, such as `./?.lua`, so any file can
`require` any other file it can reach, every module name shares one global namespace, and nothing
records which version of a library a program was tested with. That works for one program in one
folder, but not for a program built from libraries that other people write and change.

Cargo already solves this problem for Rust. Every Lunite host is a Rust program, so its author
already has Cargo, a `Cargo.toml`, and a lock file. Making a Lunite library a crate gives it all of
that, and a public registry, with nothing for Lunite to write, secure, or run:

| Need | What serves it |
| :- | :- |
| The manifest, with a name, a version, and dependencies | `Cargo.toml` |
| The lock file, with a checksum for each crate from a registry | `Cargo.lock` |
| A registry | crates.io, or another registry Cargo is set up to use |
| Dependencies from a folder or from Git | Cargo's `path` and `git` keys |
| Adding, removing, updating, listing, and vendoring dependencies | `cargo add`, `remove`, `update`, `tree`, and `vendor` |
| Publishing | `cargo publish` |
| Packages developed together | A Cargo workspace |
| Which modules other crates may use | `exports` in `[package.metadata.lunite]`, which Cargo ignores and Lunite reads |
| Which module a `require` loads | `lunite-package`'s module graph |

The cost is that `lunite run` needs Cargo installed to run a script crate, that every script crate
carries a `Cargo.toml` and a small Rust library, and that its name must be free on crates.io before
it can be published there. Scripts outside any crate need none of this, and still run as they do
today.

## Script crates and modules

A script crate is a Cargo package with a library and a `[package.metadata.lunite]` table in its
`Cargo.toml`. Its layout:

```text
game/
  Cargo.toml          the manifest
  Cargo.lock          the lock file, at the root of a package or a workspace
  Lunite.toml         settings for the tools, if the project has any
  src/
    lib.rs            the Rust library, which exposes PACKAGE
    scripts.rs        the list of modules, written by lunite sync
    init.lit          the root module: require("game")
    rules.lit         module game.rules
    ai/
      init.lit        module game.ai
      planner.lit     module game.ai.planner
    main.lit          the program that lunite run runs, never a module
  tests/              scripts that use the crate as a dependent would
  examples/           the same, for examples
```

- Cargo refuses a package with no Rust target, so `src/lib.rs` is required even in a crate whose
  author writes no Rust. `lunite new` writes it.
- A module is one file, whose name ends in `.lit` (ADR-0092: Lunite's files end in `.lit`). The
  module name `a.b` names `src/a/b.lit`, or `src/a/b/init.lit` when that file doesn't exist. A crate
  that holds both is rejected when it's loaded, so a name never means two files. An `init.lit`
  always holds its folder's module, so `src/a/init.lit` is `a` and never `a.init`, which names
  `src/a/init/init.lit`.
- Each part of a module name is a Lua name: a letter or `_`, then letters, digits, or `_`, all
  ASCII. File names that aren't, such as `my-module.lit`, aren't modules. A reserved word, such as
  `end`, is a part like any other, because `require` takes the name in a string.
- `src/init.lit` is the root module, which `require("game")` returns. A crate without one has no
  root module, and only its exported modules can be required.
- `src/main.lit` is the crate's program. `lunite run` with no script runs it. No module can require
  it, and `PACKAGE` doesn't hold it: like a Rust binary crate, it is a program to run, not a library
  to use. Only the file directly in `src/` is the program: `src/ai/main.lit` is the module
  `ai.main`.
- Every module of a crate can require every other module of the same crate. Another crate can
  require the root module and the modules in `exports`, and no other: a module is private to its
  crate unless `Cargo.toml` exports it, as a Rust module is private unless it is `pub`. Exporting
  `ai` exports `game.ai` alone, not `game.ai.planner`.
- Scripts under `tests/` and `examples/` see the crate the way a dependent does, through its root
  module and its exports, plus the crate's dependencies and dev-dependencies. That checks the
  crate's public interface, as Cargo's integration tests do. Cargo itself ignores the `.lit` files
  there. Since M5.9, `lunite test` runs each `.lit` file directly in `tests/` as a test
  ([`cli.md`](cli.md#lunite-test-adr-0085)) with that view, and a subfolder of `tests/` holds the
  helpers they share. `lunite run` runs an example as a loose script, which can't require the crate.
  M6.11, which settles where `run` starts Cargo, can change that.
- A script in none of the folders above, and a script outside every script crate, is a loose
  script, which finds modules through `package.path`.

## The manifest: `Cargo.toml`

```toml
[package]
name = "example-game"
version = "0.3.1"
edition = "2024"
description = "The rules and AI of a tile-based strategy game"
license = "MIT"

# The name that scripts and Rust code use, when it isn't the package's name.
[lib]
name = "game"

# Makes this package a script crate.
[package.metadata.lunite]
exports = ["ai", "rules"]   # modules other crates may require, besides the root module

[dependencies]
lunite-package = "0.2"
json = { package = "example-json", version = "1.4" }
util = { package = "example-util", version = "0.2", path = "../util" }

[dev-dependencies]
check = { package = "example-check", version = "2.0" }
```

- `[package.metadata.lunite]` is the only part Lunite defines, and `exports`, an array of module
  names, is its only key. A crate without the table isn't a script crate, and `require` can't reach
  it. A key the table doesn't define is an error, with a hint naming `exports`. So is a name in
  `exports` that no module of the crate has. The root module can be listed, though it is always
  exported, and a name can come twice.
- The library's name is the crate's own name in `require`. Cargo makes it from the package's name,
  with `_` for each `-`, unless `[lib]` gives another.
- A crate knows a dependency by its library's name, as its Rust code does. With Cargo's `package`
  key, which names the real package, the dependency's own key is the name instead, so a crate can
  use a short name such as `json` whatever the package is called on crates.io.
- The names of the standard libraries are reserved, because `require("string")` returns the `string`
  library. They are the 13 names that `package.loaded` holds in a state with every library: `_G`,
  which is the base library's, `coroutine`, `debug`, `io`, `list`, `math`, `os`, `package`, `set`,
  `string`, `table`, `tuple`, and `utf8`. A script crate, or a dependency on one, with such a name
  is refused, with a hint to rename it. A crate changes its library's name under `[lib]`, and a
  dependent changes the dependency's key.
- A dependency that isn't a script crate, such as a Rust library the crate's own Rust code uses, is
  no namespace.
- The rest of `Cargo.toml` is Cargo's, and Cargo reports its errors.

ADR-0082 adds two rules:

- Each script crate depends on `lunite-package`, and the version of it that Cargo resolves is the
  version of Lunite the crate needs. `lunite` refuses a crate whose version isn't compatible with
  its own, under Cargo's rule for compatible versions: 1.2.0 and 1.9.3 are compatible, and 0.4.1 and
  0.5.0 aren't. A tag for a pre-release, as in 1.0.0-beta.1, changes nothing.
- A dependency on another script crate can't be optional or limited to some platforms, because the
  generated file lists every one. Such a dependency is an error at its key. A dev-dependency can be
  limited, because the generated file lists none, and `require` never finds a build-dependency.

An error in `[package.metadata.lunite]` or in a script crate's layout is a diagnostic with an `M`
code ([`diagnostics.md`](diagnostics.md#codes)). The values come from the JSON of `cargo metadata`,
which carries no positions, so `lunite` finds the span by reading `Cargo.toml` with `lunite-toml`.
Cargo accepts some syntax that TOML 1.0.0 doesn't, such as an inline table on several lines. In a
file `lunite-toml` can't read, the diagnostic names the key and points to the start of the file.

From M9.1 on, the table will also hold the permissions that the crate needs, such as reading files
(ADR-0101: only the permissions a crate declares and its host approves). M9.1 settles the key and
its values with the owner. Until then, a script crate reaches whatever its state does.

## Names in `require`

Inside a script crate, the first part of a name in `require` is a namespace: a top-level name that
the requiring crate can see. A crate's namespaces are its own name, the names of the script crates
it depends on (and, for `tests/` and `examples/`, of those it dev-depends on), and the modules its
host added (ADR-0036: modules a host adds for `require`). The rest of the name picks a module inside
that namespace.

```lua
local game = require("game")          -- this crate's root module
local planner = require("game.ai.planner")  -- one of its private modules
local json = require("json")          -- a dependency's root module
local stream = require("json.stream") -- a module that `json` exports
local host = require("host")          -- a module the host added
```

- Each crate has namespaces of its own. Two crates can depend on incompatible versions of
  `example-json`, and each one's `require("json")` returns the version it asked for, because Cargo
  links both versions into one program.
- A name means one crate to each crate that uses it. A crate that gives one name to two
  dependencies, or a dependency its own name, is refused. A new version of a crate that builds on
  the old one renames that dependency.
- The host's modules come first, as ADR-0036 says. A crate named after one of them, or with a
  dependency named after one, is refused when the host installs the crates, so a host module never
  hides a crate without anyone noticing. A host module's name counts by its first part: the host's
  `json.fast` would hide a module of the crate `json` too. A host can also add a module after the
  crates, and one that would hide a crate is refused then.
- A name whose first part isn't a namespace raises `module 'x' not found`, with a hint that says
  which `Cargo.toml` would need to list it (ADR-0029: runtime errors with a hint). A private module
  raises `module 'json.lexer' is private to crate 'json'`, with the crate's own name even when the
  dependent renamed it. A module that a known crate lacks raises `module 'json.sream' not found`,
  with a hint that says so.
- Each module loads once per state for each version of its crate, in a cache of its own. Scripts
  can't read or replace that cache, even when `package` is granted, so one crate can't swap
  another's modules. `package.loaded` holds only the libraries and what `package`'s own searchers
  load.
- Code outside every crate, such as a chunk the host loads directly, finds the host's modules,
  then the root and exported modules of each installed crate by the crate's name, then, when
  `package` is granted, `package`'s modules. The installed crates are those the host gives the
  graph, not the ones they depend on, because two versions of one crate could share a name there.
  Two different crates of one name given to one graph are refused.
- An installed crate owns every name that starts with its own. When the crate `json` has no
  exported `json.sream`, the search ends there, even for code outside every crate in a state with
  `package`, so a file named `json/sream.lit` can't stand in for a crate's module.
- Code in a crate never reaches `package`'s modules, nor a library through `require`: a library such
  as `string` is a global, and `require("string")` isn't found. What a crate can require then
  doesn't depend on which libraries its host grants or which files lie beside the program.

## The crate's Rust side

A host reaches a crate only through its Rust library, so the library holds the modules, in a file
that `lunite sync` writes from `Cargo.toml` and the files under `src/` (ADR-0082). Built in M4.6 as
described here, in `crates/package/src/scripts.rs`:

```rust
// Written by `lunite sync` from Cargo.toml and the files under src/. Don't edit it by hand.

use lunite_package::{Dependency, Module, Package};

/// The Lunite modules of this crate.
#[rustfmt::skip]
pub static PACKAGE: Package = Package::new(
    "game",
    env!("CARGO_PKG_VERSION"),
    &[
        Module::exported("", include_bytes!("init.lit")),
        Module::exported("ai", include_bytes!("ai/init.lit")),
        Module::private("ai.planner", include_bytes!("ai/planner.lit")),
        Module::exported("rules", include_bytes!("rules.lit")),
    ],
    &[
        Dependency::new("json", &::json::PACKAGE),
        Dependency::new("util", &::util::PACKAGE),
    ],
);
```

The crate's `src/lib.rs` exposes it, and can hold any other Rust code:

```rust
//! The rules and AI of a tile-based strategy game.

mod scripts;

pub use scripts::PACKAGE;
```

- The modules are sorted by name, and so are the dependencies, so the same crate gives the same
  file, byte for byte, on every platform.
- `rustfmt` skips the `static`. It breaks a line by its length and by the project's settings, so a
  crate whose author runs `cargo fmt` would otherwise have a stale file.
- A dependency's path starts with `::`, which means a crate, so that a crate named `Package` isn't
  taken for the type. One named after a Rust keyword is written as Rust needs it, such as
  `::r#match::PACKAGE`. The file imports only the types it uses, so it compiles without a warning.
- The dependencies are the script crates under `[dependencies]`. Dev-dependencies aren't listed.
- `lunite run` updates the file before it runs a crate, and `lunite test` before it runs the crate's
  tests. With `--locked`, a stale file is an error instead, and `lunite check` reports one as an `M`
  diagnostic, so CI catches it.
- `include_bytes!` names each file, so a module that was deleted without `lunite sync` fails to
  compile, and `cargo publish` refuses the crate, because it compiles it first.
- A script crate can also hold Rust functions for its modules, described with `lunite`'s `Api`
  (ADR-0035: the host's API, described once) and installed by the host. They work only in a host.
  Under `lunite run`, the `require` of a module that only a host adds raises
  `module 'x' not found`.

## How `lunite` finds the crates

`lunite` runs `cargo metadata --format-version 1`, which resolves the dependencies, fetches the
crates it lacks, updates `Cargo.lock` if a choice changed, and prints JSON. For each crate, the
JSON gives its folder, its `[package.metadata]` table, and the name it gives each dependency.
`lunite-package` builds the graph from it, as "[The API](#the-api)" describes, and `lunite` reads
each module from its crate's folder. M4.6 built what this section says of `lunite`, in
`crates/cli/src/project/`, and [`cli.md`](cli.md#script-crates-new-init-sync-and-run-adr-0082) says
what each command does with the graph.

- **No crate's Rust code runs.** `cargo metadata` compiles nothing and runs no build script, and
  `lunite` compiles no Rust (ADR-0081).
- **Flags.** `--locked` and `--offline` go to Cargo as they are: `--locked` fails instead of
  changing `Cargo.lock`, and `--offline` starts no network operation. `lunite` doesn't pass
  `--all-features`, which would list optional dependencies that no feature turns on, because Cargo
  would then fetch crates that the user didn't ask for.
- **Errors.** When Cargo fails, `lunite` prints Cargo's own message and exits with 1. When there is
  no `cargo` on the `PATH`, the message says that a script crate needs Cargo and links to rustup.

ADR-0082 adds the rules that keep a hostile project from running a program or reaching other files:

- **Where Cargo starts.** Cargo reads `.cargo/config.toml` from the folder it starts in and the
  folders above it, and that file can name a program for Cargo to run as `rustc`. rustup reads
  `rust-toolchain.toml` the same way, and that file can name a folder with a `cargo` of its own. The
  commands that only read a project, `check`, `lint`, and `sast`, and the language server, start
  Cargo in its home folder with `--manifest-path`, so neither file of the project applies. M4.6
  built this with the rest, and M12.10 adds the first command that uses it. `run`, `sync`, and since
  M5.9 `test` start Cargo in the crate's folder, because their user already trusts the project
  enough to run it, and its Cargo settings, such as a vendored source, should apply. M6.11, after
  which `run` gives a script no files and no shell by default (ADR-0099), asks the owner whether
  `run` still starts Cargo in the crate's folder.
- **Modules stay in the crate's folder.** `lunite` reads only regular files under a crate's `src/`.
  A file or a folder that a symbolic link takes outside the crate is refused, with an error that
  names it, because a Git dependency can hold such a link. A link that stays in the crate is
  followed. `lunite` looks only in folders whose names can be part of a module's name, and leaves a
  file that isn't a module alone, wherever it leads.
- **Refusals.** A module that is a folder, a pipe, or a device is refused without being opened, and
  a file or a crate that passes a limit of `lunite`'s own, the last three of the [limits](#limits),
  is refused too. Each is a file that couldn't be read, with status 2.

## How a state uses the graph

A host builds a `ModuleGraph` and installs it in a state
([`lunite.md`](lunite.md#the-api)). `lunite run` does the same with the graph it built from
`cargo metadata`:

```rust
use lunite::{Lua, ModuleGraph, Options};

let mut lua = Lua::new(Options::default())?;
lua.add_packages(ModuleGraph::of(&[&game::PACKAGE])?)?;
lua.load("print(require('game').title)").exec()?;
```

- The modules are in the host's binary, so the same crates run on every platform, iOS and the web
  included, with no file system and no loader. M4.7 checks it in a browser.
- Each chunk records the crate it belongs to when it is loaded, and `require` resolves names in
  the namespaces of the crate that holds the calling function. The graph sets the crate, and the
  bytecode never stores it, so a precompiled chunk can't claim another crate's namespace.
- `lunite-stdlib`'s `require` asks a resolver trait that the standard library defines, and the
  `lunite` crate implements that trait with the module graph, so the VM and the standard library
  build without `lunite-package`.

Built in M4.4 as described here. The code settled what the design left open:

- **One graph.** A state takes one graph, which holds every crate its host uses. A second
  `Lua::add_packages` fails with `Error::PackagesInstalled`, because each graph numbers its crates
  alone, and two graphs could hold two crates of one name.
- **The calling function.** It is the closest Lua function on the stack, so a native function
  between the two acts for the code that called it: `pcall(require, "json")`, a coroutine whose body
  is `require`, and a Rust function that calls `require` each look in the caller's crate. A
  coroutine that holds no Lua function acts for the code that resumed it. When a crate's function
  calls a function it was given and that is `require`, the call is that crate's
  ([`sandbox.md`](sandbox.md#modules) says what follows from it).
- **Code made at run time.** What a crate's code gives `load` belongs to that crate, precompiled
  chunks included, wherever it runs later. A module the host adds with `Lua::add_source_module`
  belongs to no crate, whoever requires it.
- **The host's chunks.** `Chunk::package(id)` makes a chunk belong to a crate, with an ID from
  `ModuleGraph::package`. `lunite run` loads a crate's `src/main.lit` this way (M4.6). A chunk
  given an ID that the state's graph lacks fails with `Error::UnknownPackage` when it loads.
- **A crate's tests.** Since M5.9, `Lua::add_packages_for_tests(graph, id)` installs the graph for
  a state that runs a test of one crate, as `lunite test` does. The code outside every crate then
  resolves names with `ModuleGraph::resolve_in_tests`: the crate's root and exported modules, and
  those of its dependencies and dev-dependencies, under the names that its `Cargo.toml` gives them.
  The crate's private modules are refused. When the graph has no crate of the name, `require` goes
  on to `package`'s modules, as for any code outside a crate, so a test loads its helpers through
  `package.path`, and a helper sees the crates as the test does.
- **How a module runs.** Its chunk's name is its whole name, starting with its crate's own, so an
  error shows `json.stream:3:` whatever name the dependent uses. It gets that name and `:crate:` as
  `...`. `require` returns its first result, or `true` when that is `nil`, and `:crate:` the first
  time. `false` counts as a loaded module, as it does for a host's module.
- **Failures.** A syntax error raises `error loading module 'json.stream' from crate 'json':`, a
  line feed, a tab, and its message. A module that fails isn't kept, so the next `require` runs it
  again. Modules that require each other with no end raise `C stack overflow`, as the host's do.
- **Limits.** A module's source is read as a host's source module is: at most the state's source
  length, a work unit for each byte, and room made under the memory limit first. `require` counts a
  work unit for each byte of the name before it asks the graph. A precompiled module loads only in a
  state whose host grants precompiled chunks.
- **Hints.** When a module isn't found, the hint names the host's closest module if one is close,
  and otherwise it is the graph's.
- **What crates share.** Every crate uses the state's one table of globals, so a crate can change a
  global that the host or another crate set, for all of them, as any script can. None can change the
  standard library, `require` included, since M6.9 (ADR-0098: a read-only standard library;
  [`stdlib.md`](stdlib.md#a-library-that-no-script-changes-adr-0098)). A script with the `debug`
  library can change the cache, as it can break every other boundary
  ([`sandbox.md`](sandbox.md#libraries)).

The analysis tools build the same graph from `cargo metadata`, so the type checker, the linter, and
the language server resolve each `require` to the module the VM would load
([`analysis.md`](analysis.md#modules)).

## The API

Built in M4.2 as described here, in `crates/package/src/`:

```rust
/// The modules of one script crate, as its generated file gives them.
pub struct Package { /* name, version, modules, dependencies */ }
pub struct Module { /* name, source, whether it is exported */ }
pub struct Dependency { /* the name the crate uses, and the package */ }

impl Package {
    pub const fn new(
        name: &'static str,
        version: &'static str,
        modules: &'static [Module],
        dependencies: &'static [Dependency],
    ) -> Package;
    pub fn check_names(&self) -> Result<(), NameError>;   // refuses the reserved names
}
impl Module {
    pub const fn exported(name: &'static str, source: &'static [u8]) -> Module;
    pub const fn private(name: &'static str, source: &'static [u8]) -> Module;
}
impl Dependency {
    pub const fn new(name: &'static str, package: &'static Package) -> Dependency;
}

/// The name of the module that the file at `path`, relative to `src/`, holds, if it is one.
pub fn module_name(path: &str) -> Option<String>;

#[non_exhaustive]
pub enum NameError {
    ReservedCrate { name: String },
    ReservedDependency { name: String, dependent: String },
    HostCrate { name: String, module: String },   // M4.4: a host's module has the name
    HostDependency { name: String, dependent: String, module: String },
}
impl NameError {
    pub fn hint(&self) -> &'static str;   // how to rename the crate or the dependency
}
```

- Each part of the three types has a `const` method of its name that returns it, such as
  `Package::modules`, and `Module::is_exported` says whether other crates can require a module.
- `Package::new` checks nothing, so that a `static` can call it, and `Package::check_names` checks
  only for reserved names. A package written by hand can therefore break the other rules, and the
  graph refuses it, as below.
- `module_name` takes `/` between the parts of a path on every platform, so the same files give the
  same names everywhere. It gives an empty name for the root module.
- `Debug` writes a module's length in place of its source, and only the name and version of the
  package of each dependency. Crates can share a dependency, so writing every package whole could
  take time exponential in the depth of the graph.

The graph, built in M4.3 as described here:

```rust
/// Script crates, with each one's namespaces and modules.
pub struct ModuleGraph { /* ... */ }

impl ModuleGraph {
    /// The graph of the crates compiled into a host, under the default limits or others.
    pub fn of(packages: &[&'static Package]) -> Result<ModuleGraph, GraphError>;
    pub fn of_with(packages: &[&'static Package], limits: &Limits)
        -> Result<ModuleGraph, GraphError>;

    /// One of the crates given to the graph, by its own name.
    pub fn package(&self, name: &str) -> Option<PackageId>;

    /// The name of any crate of the graph, or nothing for an ID the graph lacks (M4.4).
    pub fn package_name(&self, package: PackageId) -> Option<&str>;

    /// Refuses a host's module that would hide a crate or a dependency of the graph (M4.4).
    pub fn check_host_module(&self, module: &str) -> Result<(), NameError>;

    /// What a name means to the scripts of a crate, and to code outside every crate.
    pub fn resolve(&self, from: PackageId, name: &str) -> Result<ModuleRef<'_>, RequireError>;
    pub fn resolve_outside(&self, name: &str) -> Result<ModuleRef<'_>, RequireError>;
}

pub struct PackageId(/* a place in one graph, which converts to and from a NonZeroU32 */);
pub struct ModuleRef<'graph> { /* package, name, source */ }   // each with a method of its name

#[non_exhaustive]
pub enum RequireError {   // Display writes the message, and hint() gives an Option<String>
    UnknownCrate { name: String, from: Option<String> },
    UnknownDevCrate { name: String, from: String },   // M4.5: the hint names dev-dependencies
    UnknownModule { name: String, package: String },
    Private { name: String, package: String },
}
```

- A crate is told from others by the address of its `Package`, because two crates can share a name
  and even a version. `PACKAGE` is therefore a `static`, never a `const`, which Rust may copy.
- `GraphError` has a variant for each thing the graph refuses: a reserved name (`Name`, with
  `NameError`'s message and hint); a crate's, a dependency's, or a module's name that breaks the
  rules; two modules, two dependencies, or two given crates of one name; and each limit.
- The root module is never private, whatever a package written by hand says.
- `json.` isn't `json`: nothing follows its dot, so it names no module.
- A name that no crate or module can have, such as `my-module` or `string`, gets no hint, because
  no change to a `Cargo.toml` would make it work.
- The walk of the dependencies keeps a list instead of calling itself, and visits each package once.
  A long chain can't overflow the stack, packages that depend on each other in a loop make a graph,
  and a crate that many others share is read once.
- The host's own modules aren't in the graph. The state looks for them first, and gives the graph
  each one's name to check (M4.4).

The graph from `cargo metadata`, built in M4.5 as described here:

```rust
/// What the graph asks about the files of a crate. The command-line tool implements it with the
/// file system (M4.6), and tests with crates held in memory.
pub trait Files {
    /// Every path under the crate's `src/`, relative to it, with `/` between its parts.
    fn list(&mut self, folder: &Path) -> io::Result<Vec<String>>;
    fn read(&mut self, folder: &Path, path: &str) -> io::Result<Vec<u8>>;
}

impl ModuleGraph {
    /// The graph of the script crates that `cargo metadata` lists.
    pub fn from_metadata(
        json: &[u8],
        files: &mut impl Files,
        limits: &Limits,
    ) -> Result<ModuleGraph, MetadataError>;

    /// What a name means to the scripts in a crate's `tests/` and `examples/`.
    pub fn resolve_in_tests(&self, of: PackageId, name: &str)
        -> Result<ModuleRef<'_>, RequireError>;
}

#[non_exhaustive]
pub enum MetadataError {
    Json(lunite_json::Error),                              // not JSON, or past a limit
    Format { key: &'static str, expected: &'static str },  // not what Cargo prints
    Manifest(Box<ManifestError>),                          // a crate breaks a rule
    Files { path: PathBuf, error: io::Error },             // from `Files`
}

/// A rule that a crate breaks. `Display` writes the message.
pub struct ManifestError { /* ... */ }
impl ManifestError {
    pub fn code(&self) -> u16;              // 1 for `M0001`
    pub fn hint(&self) -> Option<String>;
    pub fn manifest(&self) -> &Path;        // the crate's Cargo.toml
    pub fn key(&self) -> &[String];         // such as ["dependencies", "json"]
    pub fn kind(&self) -> &ManifestErrorKind;
}
```

- **Which crates.** The graph is given the members of the workspace that are script crates, and it
  finds the script crates that they depend on, directly or through other script crates, and those
  that they dev-depend on. A host that depends on script crates isn't one itself, so a workspace
  that holds only a host gives an empty graph. Cargo lists the dev-dependencies of the workspace's
  members only, so no other crate has any here.
- **One set of rules.** Both ways to build a graph make each crate through the same code, which
  checks its names and its modules, so an error is the same in a host and in the tools. The nodes
  borrow what a `Package` holds and own what comes from JSON and files.
- **Dev-dependencies.** `resolve` never finds a crate that is only a dev-dependency.
  `resolve_in_tests` finds it, and sees the crate itself as a dependent does. In a graph of
  `Package` values it finds no dev-dependency, because Cargo compiles none into a host. A crate can
  be a dependency and a dev-dependency under one name, and a crate can dev-depend on itself, as
  Cargo allows.
- **The first error.** The graph stops at the first error, and any crate that breaks a rule stops
  it, as a broken member of a workspace stops Cargo. It checks a crate's version of `lunite-package`
  before anything else, because a later version of Lunite can define keys that this one doesn't. It
  reads the crate's modules in order of name, so the same crates give the same error whatever order
  their files are listed in.
- **Optional dependencies.** Cargo leaves out an optional dependency that no feature turns on, so
  nothing says whether it is a script crate, and the graph can't refuse it. It refuses one that
  Cargo lists, which includes one that is a dev-dependency too.
- **The place of an error.** `ManifestError::key` gives the path of keys from the root of
  `Cargo.toml`, with a dependency under the key that the file gives it, whatever table holds it:
  `["target", "cfg(windows)", "dependencies", "json"]`. The file can lack the last key, when a
  dependency is missing or its table comes from the workspace's `Cargo.toml`, and the error is then
  about the closest key the file has. The path is empty for an error about the crate's files.
- **What the graph refuses besides.** A script crate without a Rust library, which no crate could
  depend on, and JSON without a key that Cargo prints, by the key's name.

The generated file and the search for a crate, built in M4.6 as described here:

```rust
/// The text of `src/scripts.rs` for a new crate, which Cargo doesn't list yet: it exports only its
/// root module and depends on no script crate. `lunite new` and `init` write it.
pub fn scripts_file(name: &str, paths: &[String]) -> Result<String, GraphError>;

impl ModuleGraph {
    /// The text of `src/scripts.rs` for a crate of a graph that came from `cargo metadata`.
    pub fn scripts_file(&self, id: PackageId) -> Option<String>;

    /// The crate whose `Cargo.toml` is in `folder`, which Cargo wrote as an absolute path.
    pub fn package_in(&self, folder: &Path) -> Option<PackageId>;
}
```

- The writer is in `lunite-package` and not in `lunite-cli`, because the text calls this crate's
  constructors, and a change to one of them must change both.
- A graph of `Package` values knows no files and no folders, so both methods give nothing there.

## Limits

The crates a project depends on come from other people, so every count has a limit with a named
default, and each limit has a test one past its value. M4.3 set the limits on crates, modules, and
names, as the fields `packages`, `modules`, and `name_len` of `Limits`, which `Limits::default()`
gives these values, and M4.5 those on the JSON, as the field `json`. M4.6 set those that
`lunite-cli` checks as it reads a crate's files, which the table's last three rows give. crates.io
has a limit of its own: 10 MB for a crate's file.

| Limit | Default |
| :- | :- |
| Size of the JSON of `cargo metadata` | 64 MB, the default of [`lunite-json`](json.md#parser-and-writer) |
| Depth of the JSON's arrays and objects | 128 levels, the most `lunite-json` reads |
| Script crates in one graph | 10,000 |
| Modules of one crate | 10,000 |
| Length of a module name, without its crate's name | 256 bytes |
| Bytes of one module | The state's limit on a source's length, 16 MB by default |
| Modules and folders that `lunite` finds under one crate's `src/` | 50,000 |
| Length of a path under `src/` | 1,024 bytes, which ends the walk of folders that a symbolic link repeats |
| Bytes of one file that `lunite` reads from a crate | 16 MB |

## Invariants

1. A `[package.metadata.lunite]` table that holds a key this spec doesn't define, gives a value of
   the wrong type, or exports a module that doesn't exist is rejected with an `M` diagnostic.
2. A module can require only its own crate's modules, the root and exported modules of the script
   crates its `Cargo.toml` lists, and the host's modules.
3. A crate gives the same graph from its `PACKAGE` in a host as from `cargo metadata` in the tools.
4. The same `Cargo.toml` and the same files give the same `src/scripts.rs`, byte for byte, on every
   platform.
5. `lunite` runs no Rust code of a crate, and the commands that only read a project start no program
   that the project names.
6. `lunite` reads no module from outside its crate's folder.
7. With `--locked`, no command changes `Cargo.lock` or `src/scripts.rs`; with `--offline`, no
   command starts a network operation.
8. No JSON and no set of packages makes the graph panic, and it is built in time proportional to
   the number of modules and dependencies, and to the length of the JSON.

## Tests

- Invariant 1: hostile-input tests in `crates/package/tests/hostile_metadata.rs` give tables with
  unknown keys, `export` for `exports`, values of the wrong type, and exports that name no module,
  and expect each exact diagnostic: its code, message, hint, `Cargo.toml`, and key. They do the same
  for each other rule, and give each limit at its value and one past it, JSON that Cargo never
  prints, and files that can't be read (M4.5).
- Invariant 2: `crates/package/tests/graph.rs` checks what each kind of name means to a crate and to
  code outside every crate, with each message and hint, and a property test in
  `crates/package/tests/generated_graphs.rs` compares what each name means in generated graphs with
  a search of the packages themselves (M4.3). `crates/lunite/tests/packages.rs` requires each kind
  of name from a crate and from outside every crate, in a state with `Libraries::SAFE` and in one
  with `package`, and checks each result, message, and hint: private modules, crates that
  `Cargo.toml` doesn't list, the host's modules, and two versions of one crate side by side. It also
  checks that each module loads once, whatever a script writes in `package.loaded`, which crate the
  code of `load`, a coroutine, a precompiled chunk, and a Rust function acts for, the limits, and
  each error of `Lua::add_packages` (M4.4). For a state that runs a crate's tests, it checks each
  kind of name with its message and hint, a helper, and each error (M5.9).
  `crates/lunite/tests/hostile_sandbox.rs` runs a hostile crate ([`sandbox.md`](sandbox.md#tests),
  invariant 10).
- Invariant 3: `crates/package/tests/metadata.rs` builds the graph of a workspace of three script
  crates from the recorded output of Cargo 1.100.1 and from their `Package` values, and compares
  what each name means in both. A property test in `crates/package/tests/generated_graphs.rs` does
  the same for generated packages, and compares the errors of those that break a rule (M4.5). A
  test in `crates/cli/tests/crates.rs` builds the graph of two crates both ways: a host that
  Cargo compiles with them describes the graph of their generated files, and the test compares the
  text with that of the graph from their files (M4.6).
- Invariant 4: a property test in `crates/package/tests/generated_graphs.rs` writes the file for
  generated crates whose files are listed in different orders, and compares each with a list of its
  own. `crates/package/tests/scripts.rs` checks the exact text for each kind of crate, and
  `crates/cli/tests/crates.rs` has Cargo compile the files of new crates, of crates that depend on
  others, and of a workspace's members (M4.6).
- Invariant 5: `crates/cli/tests/hostile_crate.rs` runs `run`, `sync`, and since M5.9 `test`, alone
  and with `--locked`, and `run --sandbox` on a crate and a dependency whose build scripts would
  each write a file. It checks that neither file appears, and that `cargo build` then makes both
  appear. A unit test in `crates/cli/src/project/cargo.rs` gives a project a `.cargo/config.toml`
  and a `rust-toolchain.toml` that each name a program that writes a file. It checks that asking
  Cargo as the commands that only read a project will ask runs neither, and that starting Cargo in
  the project runs both (M4.6). From M12.10 on, end-to-end tests run each of those commands on such
  a project.
- Invariant 6: `crates/cli/tests/hostile_crate.rs` gives a crate, and a crate it depends on, a
  symbolic link to a file and to a folder outside it, a `src/`, a `src/main.lit`, and a
  `src/scripts.rs` that are links, a folder that a link repeats without end, and a pipe. On Windows,
  where a user may lack the right to make a symbolic link, the links to folders are junctions, and
  the tests of links to files don't run. The file also checks that `lunite init` reads no folder and
  writes no file through such a link (M4.6).
- Invariant 7: `crates/cli/tests/crates.rs` runs `run` and `sync` with `--locked` when
  `src/scripts.rs` and when `Cargo.lock` are out of date, and compares each file before and after.
  `crates/cli/tests/test_command.rs` runs `test` with `--locked` when `src/scripts.rs` is missing
  (M5.9). With `--offline`, the tests use crates in local folders and a missing one (M4.6).
- Invariant 8: a property test in `crates/package/tests/generated_graphs.rs` builds graphs from
  generated packages, some of which break a rule, and `crates/package/tests/hostile_graph.rs` checks
  each limit at its value and one past it, a chain of 100,000 crates, and 64 layers of crates that
  each share the layer below (M4.3). For the JSON, `hostile_metadata.rs` gives a chain of 10,000
  crates, and the `metadata` fuzz target reads mutated workspaces, as
  [`04-quality.md`](../04-quality.md#lunite-fuzz) describes (M4.5).
- Names: `crates/package/tests/names.rs` checks the name of a file for each rule, and generated
  paths against the names their parts make, and that each name leads back to its file.
  `crates/package/tests/package.rs` checks that a `static` package reaches the modules of the ones
  it depends on, and each reserved name's error and hint (M4.2).

- Platforms: `crates/lunite/tests/packages.rs` runs on every target but the web, where Rust's test
  harness can't run. There, `lunite-webtest` runs a script crate that Cargo compiled into it, in a
  state with no file access and no loader, as
  [`04-quality.md`](../04-quality.md#lunite-webtest) describes (M4.7).
- Vendored crates: a test in `crates/cli/tests/crates.rs` has `cargo vendor` copy a crate, and the
  one it depends on, from a Git repository into a project. With the repository gone and an empty
  `CARGO_HOME`, `lunite run --offline` fails, then runs the project once it has the settings that
  `cargo vendor` printed, and `cargo build --offline` compiles it (M4.7).

Tests reach no network: their crates are folders, which depend on each other by path, or come from a
Git repository that the test makes in a folder.
