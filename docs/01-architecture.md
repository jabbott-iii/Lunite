# 01 — Architecture

Lunite is a Cargo workspace of small crates in two stacks that share a parser. The runtime stack
turns source into bytecode, runs it, and compiles hot code to machine code. The analysis stack
turns source into a semantic model that the type checker, linter, and SAST tool read. Front ends,
the `lunite` command and the editor servers, sit on top. Lunite libraries are script crates, Rust
crates that also hold Lunite modules and that Cargo manages, and both stacks follow the same graph
of their modules (ADR-0081: Lunite packages are Rust crates). The crate map below names the task
that builds each crate of Lunite's own.

## Principles

- **Memory safety comes first.** No crate uses `unsafe` except `lunite-jit`, and there only in
  the two modules that ADR-0013 (only the JIT's memory and entry modules may use `unsafe`) names.
  A host links `lunite-jit` only by turning on the `lunite` crate's `jit` feature, which is
  off by default (ADR-0022: the JIT is an optional feature of `lunite`, off by default). The heap
  is safe Rust (ADR-0011: values live in arenas and are reached through checked handles).
- **The interpreter is the reference.** Every tier of the JIT must produce what the interpreter
  produces. When generated code meets a case it didn't plan for, it exits to the interpreter at the
  same instruction (ADR-0012).
- **Errors are values, never panics.** A Lua error travels through Rust as an `Err` and unwinds Lua
  frames one by one. A panic is always a bug, and no input may cause one.
- **Every limit is enforced inside the VM.** Memory, instruction, and depth limits hold inside
  library calls too, so a host never depends on a script's cooperation (ADR-0014).
- **One parser feeds everything.** The compiler and the tools read the same parse, so they agree
  on every program (ADR-0009).
- **No third-party code** (ADR-0002). Lunite writes what it needs, in a crate of its own, with
  tests. Only the website's benchmarks use some, to measure three other languages, and nothing that
  Lunite ships, tests, or checks builds it (ADR-0113).

## Crate map

Each crate lives in `crates/<name>/`, except the fuzzer in `fuzz/` and the build tasks in `xtask/`.
Commits use the name without the `lunite-` prefix as their scope, as `.claude/rules/commits.md`
describes; the `lunite` crate's scope is `lunite`.

| Crate | Job | Depends on | crates.io | Spec | Lands in |
| :- | :- | :- | :- | :- | :- |
| `lunite-syntax` | Lexer, parser, syntax trees, spans, and the shared diagnostic type | — | Yes | [syntax](specs/syntax.md) | M1 |
| `lunite-bytecode` | Instruction set, function prototypes, chunk format, and verifier | — | Yes | [bytecode](specs/bytecode.md) | M2.1 |
| `lunite-math` | Floating-point functions with the same bits on every target (ADR-0027) | — | Yes | [math](specs/math.md) | M2.6 |
| `lunite-compiler` | Compact tree to bytecode: scopes, registers, strict checks | syntax, bytecode, math | Yes | [compiler](specs/compiler.md) | M2.5 |
| `lunite-vm` | Heap and loop collector, values, tables, interpreter, metamethods, coroutines, loading source text, limits, debug hooks | bytecode, compiler, syntax, math | Yes | [vm](specs/vm.md) | M2.2 |
| `lunite-jit` | x86-64 and AArch64 encoders, executable memory, baseline and optimizing tiers | vm, bytecode, math | Yes | [jit](specs/jit.md) | M17 |
| `lunite-stdlib` | The standard libraries, Lua 5.5's with positions from 0 | vm, math | Yes | [stdlib](specs/stdlib.md) | M2.17 |
| `lunite` | The embedding API that hosts depend on | vm, stdlib, package; jit with its `jit` feature | Yes | [lunite](specs/lunite.md) | M2.18 |
| `lunite-analysis` | Semantic model: scopes, symbols, control flow, data flow, modules | syntax | Yes | [analysis](specs/analysis.md) | M12.1 |
| `lunite-types` | Gradual type checker | analysis, syntax | Yes | [types](specs/types.md) | M12.4 |
| `lunite-lint` | Lint rules | analysis, types | Yes | [lint](specs/lint.md) | M13.1 |
| `lunite-fmt` | Formatter | syntax | Yes | [fmt](specs/fmt.md) | M13.4 |
| `lunite-sast` | Taint analysis and security rules, with SARIF output | analysis, types, json | Yes | [sast](specs/sast.md) | M14.1 |
| `lunite-json` | JSON values, parser, writer, and protocol message framing | — | Yes | [json](specs/json.md) | M12.9 |
| `lunite-toml` | TOML values, parser, writer, and a document that keeps comments for editing, for `Lunite.toml` and `Cargo.toml` (ADR-0038, ADR-0082) | — | Yes | [toml](specs/toml.md) | M4.1 |
| `lunite-package` | The type that a script crate exposes, module names, and the module graph (ADR-0081, ADR-0082) | json | Yes | [package](specs/package.md) | M4.2 |
| `lunite-lsp` | Language server | json, analysis, types, lint, fmt, sast | Yes | [lsp](specs/lsp.md) | M15 |
| `lunite-dap` | Debug adapter | json, lunite | Yes | [dap](specs/dap.md) | M16 |
| `lunite-cli` | The `lunite` command, including asking Cargo for a project's crates | all of the above | Yes | [cli](specs/cli.md) | M1.10 |
| `lunite-testkit` | Seeded random generator, property tests, source generators, what a conformance script must print | — | No: a dependency of tests and test tools only | [04-quality](04-quality.md#the-projects-own-test-tools) | M0.2 |
| `lunite-fuzz` | The fuzzer and its targets, in `fuzz/` | testkit, the crates it targets | No | [04-quality](04-quality.md#the-projects-own-test-tools) | M0.4 |
| `lunite-webtest` | The WebAssembly test module the browser harness runs, in `xtask/webtest/` | lunite, package, testkit, fixture | No | [04-quality](04-quality.md#the-projects-own-test-tools) | M3.25 |
| `lunite-fixture` | The script crate that the browser harness runs, in `xtask/webtest/fixture/` | package | No | [04-quality](04-quality.md#lunite-webtest) | M4.7 |
| `xtask` | `cargo xtask apps`, `coverage`, `fuzz`, `record`, `site`, `test`, and `bench` | — | No | [04-quality](04-quality.md#the-projects-own-test-tools) | M0.3 |

Four specs cover contracts that span crates: [`language.md`](specs/language.md) (Lunite's
language), [`memory.md`](specs/memory.md) (reference counting and the heap),
[`sandbox.md`](specs/sandbox.md) (libraries and limits), and
[`diagnostics.md`](specs/diagnostics.md) (codes, output formats, and configuration).

## Layers

A crate may depend only on crates in lower layers, or on lower crates in its own stack:

| Layer | Runtime stack | Analysis stack |
| :- | :- | :- |
| 3. Front ends | `lunite-cli`, `lunite-dap` | `lunite-cli`, `lunite-lsp` |
| 2. Services | `lunite` (embedding API) | `lunite-lint`, `lunite-sast`, `lunite-fmt` |
| 1. Engines | `lunite-compiler`, `lunite-vm`, `lunite-stdlib`, `lunite-jit` | `lunite-analysis`, `lunite-types` |
| 0. Foundations | `lunite-syntax`, `lunite-toml`, `lunite-package`, `lunite-bytecode`, `lunite-json` | `lunite-syntax`, `lunite-toml`, `lunite-package`, `lunite-json` |

- The runtime stack never depends on the analysis stack, so a host that embeds Lunite doesn't
  build the type checker. The compiler reads type annotations from the syntax tree and stores them
  as hints in the bytecode; the JIT reads the hints, never the type checker (ADR-0006).
- `lunite-vm` doesn't depend on `lunite-jit`. The VM defines a trait for a compiled tier, and
  the `lunite` crate plugs the JIT into it when its `jit` feature is on, so the VM, and a host
  that leaves the feature off, build and run without machine code.
- `lunite-vm` and `lunite-stdlib` don't depend on `lunite-package`. The standard library's
  `require` asks a resolver trait it defines, and the `lunite` crate implements it with the
  module graph ([`specs/package.md`](specs/package.md#how-a-state-uses-the-graph)).
- Nothing depends on a front end.

The diagram shows what depends on what. A part that is built is drawn solid, and a part still
planned is drawn dashed; a part is redrawn solid in the change that builds it.

```mermaid
flowchart TB
  classDef planned stroke-dasharray: 5 5

  cli["lunite-cli<br/>(M1.10)"]
  lsp["lunite-lsp<br/>(M15)"]:::planned
  dap["lunite-dap<br/>(M16)"]:::planned
  api["lunite<br/>(M2.18)"]
  lint["lunite-lint<br/>(M13.1)"]:::planned
  sast["lunite-sast<br/>(M14.1)"]:::planned
  fmt["lunite-fmt<br/>(M13.4)"]:::planned
  types["lunite-types<br/>(M12.4)"]:::planned
  analysis["lunite-analysis<br/>(M12.1)"]:::planned
  jit["lunite-jit<br/>(M17)"]:::planned
  stdlib["lunite-stdlib<br/>(M2.17)"]
  vm["lunite-vm<br/>(M2.2)"]
  compiler["lunite-compiler<br/>(M2.5)"]
  bytecode["lunite-bytecode<br/>(M2.1)"]
  syntax["lunite-syntax<br/>(M1)"]
  json["lunite-json<br/>(M12.9)"]
  toml["lunite-toml<br/>(M4.1)"]
  pkg["lunite-package<br/>(M4.2)"]
  math["lunite-math<br/>(M2.6)"]

  cli --> api
  cli -.-> lsp
  cli -.-> dap
  cli -.-> lint
  cli -.-> sast
  cli -.-> fmt
  cli -.-> types
  lsp -.-> types
  lsp -.-> lint
  lsp -.-> sast
  lsp -.-> fmt
  lsp -.-> json
  dap -.-> api
  dap -.-> json
  api -. jit feature .-> jit
  api --> stdlib
  api --> vm
  jit -.-> vm
  stdlib --> vm
  vm --> compiler
  vm --> syntax
  vm --> bytecode
  compiler --> syntax
  compiler --> bytecode
  compiler --> math
  vm --> math
  stdlib --> math
  jit -.-> math
  lint -.-> types
  sast -.-> types
  sast -.-> json
  types -.-> analysis
  analysis -.-> syntax
  fmt -.-> syntax
  pkg --> json
  api --> pkg
  analysis -.-> pkg
  analysis -.-> toml
  cli --> pkg
  cli --> toml
  cli --> json
```

## Source layout

```text
Cargo.toml            the workspace: members, [workspace.package], [workspace.lints]
Cargo.lock
rust-toolchain.toml   Rust 1.100.1 with Clippy, rustfmt, and llvm-tools
clippy.toml
.cargo/config.toml    the `cargo xtask` alias
Makefile              `make release`, which tags a release and pushes the tag
crates/<name>/        one folder per crate in the crate map
  examples/web/       in lunite's folder, the website's web apps and the program that runs them
fuzz/                 lunite-fuzz, with corpus/ and regressions/
xtask/                coverage, conformance recording, test runners, benchmarks, and web pages
  webtest/            lunite-webtest, the page the browser harness opens, and its use of the website
    fixture/          lunite-fixture, the script crate that lunite-webtest runs
tests/conformance/    Lunite scripts for behavior kept from Lua 5.5
  reference/          their Lua 5.5 twins, each with the .out file PUC-Rio Lua 5.5.1 printed
tests/extensions/     scripts for Lunite's own behavior, with .out files written from the specs
benches/lua/          Lunite benchmark scripts, with their Lua 5.5 twins in reference/
benches/monty/        15 of the same programs in Python, which Monty runs
benches/rhai/         the same 15 in Rhai
benches/hosts/        Rust programs that embed Lunite, Monty, Rhai, and mlua, each in a package
                      outside the workspace; three need third-party crates (ADR-0113)
benches/compare.py    measures them all, and writes the numbers that the website's graphs show
experiments/          the reference and the programs for the test of the dense syntax (M6.1–M6.3)
  dense/              the translator that runs them, a package outside the workspace
  tasks/              the test on AI models: its tasks, its checks, and every answer
docs/                 these documents
  assets/             the logo and the README's banner, as SVG
site/                 the website: static files that load nothing from another site
skills/lunite/        the skill that teaches coding agents to write Lunite (ADR-0105)
.claude-plugin/       marketplace.json, from which Claude Code installs that skill
```

## Running a script

1. The host creates a state with `lunite::Lua::new`, choosing its libraries, limits, and, with
   the `jit` feature, its JIT mode ([`specs/lunite.md`](specs/lunite.md)).
2. `Lua::load` passes the source to `lunite-vm`'s load of text, as the base library's `load` does
   (ADR-0054: the VM compiles `load`'s text), which has `lunite-syntax`'s parser build the
   compact tree. A syntax error returns a message in PUC-Rio's format, such as
   `input:3: unexpected symbol near 'end'`.
3. `lunite-compiler` resolves names under the scoping rules of
   [`specs/language.md`](specs/language.md#scoping-adr-0025), allocates registers, and emits a
   function prototype in `lunite-bytecode`'s format. From M8.3 on, it also applies the strict checks
   that every chunk gets (ADR-0086).
4. `lunite-vm` runs the prototype in its interpreter. Each value is reference counted
   ([`specs/memory.md`](specs/memory.md)); when a count reaches zero, the value is freed, and a
   `__gc` finalizer, if it has one, runs at the next safe point. Values that only reference
   loops keep alive are freed by the loop collector, which runs at a safe point when the bytes
   allocated pass the host's threshold, or when the script or host asks (ADR-0018: a
   deterministic loop collector on top of reference counting).
5. The interpreter counts calls and loop iterations. With the `jit` feature on, when a function
   gets hot, the JIT compiles it, and later calls run the machine code. A failed guard exits to the
   interpreter at the same instruction ([`specs/jit.md`](specs/jit.md)).
6. A Lua error returns `Err` through each frame until a `pcall` catches it or it reaches the host.
   A limit error passes through `pcall` to the host ([`specs/sandbox.md`](specs/sandbox.md)).
7. Dropping the state runs the pending finalizers, then frees every value left.

## Using script crates

A Rust host and `lunite run` reach the same modules by two paths (ADR-0081: Lunite packages are Rust
crates, managed by Cargo and published on crates.io). M4.4 built the host's path, and M4.5 and
M4.6 that of `lunite run`.

In a host:

1. The host's author adds a script crate with `cargo add`, and Cargo resolves, fetches, and locks
   it.
2. Cargo compiles the crate's Rust library into the host. The library's `PACKAGE` holds the crate's
   modules and names the script crates it depends on.
3. The host builds a `ModuleGraph` from each `PACKAGE` it uses, and installs it in a state with
   `Lua::add_packages`.

With `lunite run`:

1. `lunite-cli` runs `cargo metadata`, which resolves and fetches the same way and prints each
   crate's folder and dependencies as JSON. It compiles nothing and runs none of the crates' code.
2. `lunite-package` reads the JSON with `lunite-json` and builds the same graph, reading each module
   from its crate's folder ([`specs/package.md`](specs/package.md#how-lunite-finds-the-crates)).
3. `lunite run` updates the crate's `src/scripts.rs`, the generated file that holds its `PACKAGE`,
   creates a state, installs the graph, and runs the crate's `src/main.lit`. `lunite test` does the
   same for each of the crate's tests, with `Lua::add_packages_for_tests`, so that a test sees the
   crate as a dependent does, with its dev-dependencies.

Either way, each `require` resolves in the namespaces of the crate that holds the calling function,
and each module loads once per state.

## Checking a script

1. `lunite check`, `lint`, or `sast`, or the language server, reads `[lints]` and `[tools]` from
   the nearest `Lunite.toml` (ADR-0038), and the files `[tools]` names. In a script crate, it asks
   Cargo for the crate's dependencies, from outside the project's folder (ADR-0082).
2. `lunite-syntax` builds a lossless tree for each file, with errors marked in place, so a file
   that doesn't parse still gets checked.
3. `lunite-analysis` resolves names, builds each function's control flow graph, and links the
   files through `require` calls with literal names, following the module graph in a script crate.
4. `lunite-types` infers and checks types; `lunite-lint` and `lunite-sast` run their rules
   on the typed model.
5. Every tool reports the same diagnostic type, which the command line prints as text, JSON, or
   SARIF, and the language server sends to the editor
   ([`specs/diagnostics.md`](specs/diagnostics.md)).

## Threads

No crate starts a thread or an async runtime. A Lua state is used from one thread at a time, and its
coroutines run on the thread that resumes them, in the same loop of the interpreter, with no native
stack of their own. A native function that calls a script's function, as `table.sort` calls its
comparator, does nest in Rust, up to 200 levels deep. So that thread needs a stack of 1 MB in a
release build and 4 MB in a debug build (ADR-0110: 200 nested calls in 1 MB of stack), and
[`03-platforms.md`](03-platforms.md#the-same-results-on-every-target) lists the threads that have
less. A host that needs scripts in parallel creates one state per thread; states share nothing. A
state can't move between threads either: `Lua` and its handles aren't `Send` (ADR-0058: a state
stays on one thread), so a host's Rust functions and sinks need not be `Send`. The debug server in a
host (M16.4) waits for messages inside the VM's debug hook instead of on a thread of its own.

## Configuration

| What | Where | Who sets it |
| :- | :- | :- |
| Libraries, limits, and JIT mode for a state | `lunite::Options` | The host |
| Chunk name, and text or binary mode, for one chunk | `Chunk::name` and `Chunk::mode` on the `lunite::Chunk` that `Lua::load` gives | The host |
| A script crate's name, version, dependencies, and exports | `Cargo.toml`, with the exports in `[package.metadata.lunite]` (ADR-0081) | The crate's author |
| The exact version of every dependency | `Cargo.lock` (ADR-0081) | Cargo |
| Rule severities, and tool settings: paths, format style, taint sources and sinks | `[lints]` and `[tools]` in `Lunite.toml` (ADR-0038) | The project |
| Registries, vendored crates, and where fetched crates are kept | Cargo's own settings, such as `.cargo/config.toml` and `CARGO_HOME` | The project and the user |
| One run of a tool | Command-line flags, which override `Lunite.toml` | The user |

Library crates read no environment variables and no files of their own accord. Only `lunite-cli`
reads them, as [`specs/cli.md`](specs/cli.md) lists, and only it starts another program: `cargo`,
to list a project's crates.
