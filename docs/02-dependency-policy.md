# 02 — Dependency Policy

Lunite uses no third-party code (ADR-0002: Lunite uses only the Rust toolchain, its
platforms, Git, GitHub, and PUC-Rio Lua 5.5 as a test reference; ADR-0027 widened the platforms to
six). This document explains the rule
for contributors, lists the exceptions, and records each build-or-buy decision. The rule itself, with
every detail an agent or reviewer applies, is [`.claude/rules/dependencies.md`](../.claude/rules/dependencies.md).

## The rule

Every dependency is code that someone else can change. A host that embeds Lunite runs every line
of it next to scripts it didn't write, so Lunite writes what it needs instead of adding a
package. These count as dependencies: a crate from crates.io or a Git URL, every crate that crate
brings in, dev-dependencies, build tools, test, lint, and format tools, copied or vendored code, a
CI action, and any file or service fetched while building or running.

This rule covers Lunite's own code. The crates that a project's scripts depend on are that project's
choice, and Cargo, which is part of the platform, fetches them (ADR-0081: Lunite packages are Rust
crates, managed by Cargo and published on crates.io).

These don't count, because they are the platform Lunite is built on:

- Rust's toolchain from rustup at the version in `rust-toolchain.toml`: rustc, Cargo, the standard
  library, rustdoc, rustfmt, Clippy, and the `llvm-tools` component;
- PUC-Rio Lua 5.5 from lua.org, the reference interpreter for the part of the language Lunite
  keeps from Lua 5.5, which records the expected output of the conformance scripts' Lua 5.5 twins
  and is never built into or linked with Lunite;
- the six platforms of [`03-platforms.md`](03-platforms.md) and their own tools (ADR-0027: six
  platforms): Linux on x86-64 and AArch64, with the C library that Rust's standard library
  already links; Windows, with Microsoft's compiler tools and Windows SDK; macOS and iOS, with
  Apple's Xcode, its SDKs, and the iOS simulator; Android, with Google's Android SDK, NDK, and
  emulator; and the web, through the browsers that run WebAssembly;
- Git, GitHub, GitHub Actions, and the actions that the `actions` and `github` organizations
  publish, each pinned to a full commit hash.

Crates that `jabbott-iii` publishes on crates.io from repositories under `github.com/jabbott-iii`
count as first party, but the crates they bring in still count.

## When an exception is possible

A third-party dependency is allowed only when it can't be avoided, for one of these reasons:

- the platform requires it to build, run, or ship;
- a format, protocol, device, or service has no public specification, so only its owner's library
  can use it;
- a law, a contract, or a certification names it;
- writing it here would be a security hole, as with cryptography the standard library lacks.

Saving time, popularity, small size, or good maintenance isn't a reason on its own.

## The process for an exception

1. Write a decision record in [`decisions.md`](decisions.md) with status `Proposed`. It says what
   Lunite needs, why each way to avoid the dependency fails, which reason above applies, and the
   evidence. It names the package, its version, its owners on the registry, its license, and the
   number of crates it brings in.
2. The owner accepts or rejects the record.
3. In the change that adds the dependency, list it under "Approved exceptions" below, with its
   version and the record. Commit `Cargo.lock` in the same change, pin a Git dependency or a CI
   action to a full commit hash, and use the package behind one module of Lunite's own.

An approval covers one package, for one reason, within one major version. For a version below 1.0,
such as 0.4.2, that means within 0.4.

## Approved exceptions

One, for the website's benchmarks (ADR-0113: measure Lunite against Monty, Rhai, and mlua, in
packages outside the workspace). Lunite itself has none.

| Crate | Version | Used by | Why |
| :- | :- | :- | :- |
| `monty`, with `monty-types`, which holds its types | 1.7.0 | `benches/hosts/monty/` | Only Monty's own code can show what Monty costs |
| `rhai` | 1.28.1 | `benches/hosts/rhai/` | The same, for Rhai |
| `mlua` | 0.12.3 | `benches/hosts/mlua/` | The same, for mlua |

Each of the three packages keeps its `Cargo.lock` in Git, which pins the crates that it brings in.
`benches/compare.py` builds them, and so does a run of
[the test on AI models](../experiments/tasks/README.md). Nothing else may use them.

## Check

This command must list only Lunite's own crates. The packages above aren't in the workspace, so it
doesn't list them:

```bash
cargo tree --workspace --edges normal,build,dev --target all --prefix none
```

## Build-or-buy register

Each row is something Lunite needs, and how it gets it without a third-party package.

| Need | Decision | Where |
| :- | :- | :- |
| Expected output of Lua scripts | Record it with PUC-Rio Lua 5.5.1, installed by the contributor | `cargo xtask record` (M0.5) |
| Code coverage | rustc's `-C instrument-coverage`, with `llvm-profdata` and `llvm-cov` from `llvm-tools` | `cargo xtask coverage` (M0.3) |
| Fuzzing | A fuzzer of Lunite's own, generating and mutating inputs from a fixed seed | `lunite-fuzz` (M0.4) |
| Property tests and seeded random numbers in tests | A generator and test runner of Lunite's own | `lunite-testkit` (M0.2) |
| Benchmarks | Timing with `std::time::Instant`, and `perf`, the profiler that is part of Linux's source, for the shares of the time | `cargo xtask bench` (M6.8) |
| Lint and format checks for Rust | Clippy and rustfmt from the toolchain | Check commands in `.claude/rules/rust.md` |
| Lint and format checks for Lua | Lunite's own linter and formatter | `lunite-lint` and `lunite-fmt` (M13) |
| Catching breaking API changes | Comparing each release's public items by hand | Release checklist (M10.3) |
| Publishing the crates on crates.io | `cargo publish --workspace` in a workflow of Lunite's own, with `actions/checkout` and the runner's `curl` and `python3`, in place of a publishing action | `.github/workflows/release.yml` (ADR-0052) |
| Publishing the website | GitHub Pages, with GitHub's own `actions/upload-pages-artifact` and `actions/deploy-pages`, which are part of the platform | `.github/workflows/pages.yml` |
| Mutation testing | None yet; the backlog holds a tool of Lunite's own | — |
| Seed for string hashing | Randomness from the standard library's `RandomState` | `lunite-vm` (M2.3) |
| String hashing | SipHash-1-3 of Lunite's own, checked against the standard library's SipHash-2-4 and CPython's SipHash-1-3 (ADR-0043) | `lunite-vm` (M2.3) |
| `math.random` | xoshiro256**, the generator PUC-Rio Lua 5.5 uses, so seeded sequences match | `lunite-stdlib` (M3.12) |
| Number printing and `string.format` | Float formatting of Lunite's own, matching PUC-Rio's output, from the exact digits Rust's standard formatting writes | `lunite-vm` and `lunite-stdlib` (M3.8) |
| x86-64 and AArch64 machine code | Encoders of Lunite's own | `lunite-jit` (M17.1, M18.1) |
| Executable memory | Each operating system's own calls, declared against the libraries the standard library links | `lunite-jit` (M17.2, M18.2, ADR-0013) |
| Math functions with the same bits on every target | A math library of Lunite's own | `lunite-math` (M2.6, ADR-0027) |
| Tests on Android, iOS, and the web | The platforms' own `adb`, `xcrun simctl`, and browsers, driven by `xtask`, with a browser harness of Lunite's own | `cargo xtask test` (M3.25, ADR-0027) |
| JSON, JSON-RPC, and SARIF | A JSON crate of Lunite's own | `lunite-json` (M12.9) |
| Command-line arguments | A parser of Lunite's own, on `std::env::args_os` | `lunite-cli` (M1.10) |
| Packages of Lunite code: manifests, versions, resolution, lock files, fetching, checksums, and a registry | Cargo and crates.io, which are part of the platform | Script crates (M4, ADR-0081) |
| Finding the crates a project uses | The JSON of `cargo metadata`, read by Lunite's own JSON crate | `lunite-package` (M4.5, ADR-0081) |
| Tool settings | A TOML file, read by a TOML crate of Lunite's own | `Lunite.toml`; `lunite-toml` (M4.1, ADR-0038) |
| Editor integration | Lunite's own LSP and DAP servers; no editor extension yet | `lunite-lsp` and `lunite-dap` (ADR-0015) |
| Lua's official test suite | Not used: it isn't part of the platform as defined above | Backlog |
