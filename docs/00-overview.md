# 00 — Overview

## Purpose

Lunite is a virtual machine (VM) with a just-in-time (JIT) compiler for a scripting language made
for AI coding agents, written in Rust, for Rust programs that embed one: games, editors, servers,
and plugin systems. Agents write and read most of its code, so one question judges the language:
what does a finished, correct task cost an agent? That cost is counted in tokens, the pieces of text
that a language model reads and writes. An agent spends them to learn the language, to read and
write code, and to try again after a mistake (ADR-0093: a language for AI coding agents).

The language began as a branch of Lua 5.5 (ADR-0001) with Python's operators, collections, and rule
for which values are false (ADR-0023, ADR-0025). ADR-0094 replaces its syntax with a denser one,
made of constructs that models already write in other languages. ADR-0106 keeps that choice after a
test in which each of seven models did its tasks for less in Python. ADR-0095 teaches the language
to any model from the `lunite` binary, through a reference of at most 1,500 tokens. Indexes that
start at 0, ranges that stop before their end, optional types, and the strict checks that catch
wrong argument counts and undeclared variables (ADR-0086) stay.

Lunite also ships the tools that keep its code consistent, fast, and secure, in one command: a type
checker, a linter, a formatter, a static application security testing (SAST) tool, a language server
for editor auto complete, and a debugger. Lunite libraries are Rust crates, which Cargo manages and
crates.io publishes (ADR-0081).

One rule shapes the rest: **a script, however hostile, can't break memory safety or the host.**
Lunite uses no third-party code (ADR-0002), frees memory deterministically, by reference counting
and a loop collector that runs at points the program fixes (ADR-0018), keeps its heap in safe Rust (ADR-0011), and confines `unsafe` code
to the JIT's executable memory (ADR-0013). The VM is the sandbox: a script reaches only what its
host allows, within limits the VM enforces (ADR-0014).

## Goals

1. Lunite runs the language [`specs/language.md`](specs/language.md) defines. Where that
   language keeps Lua 5.5's behavior, a script prints what its Lua 5.5 twin prints on PUC-Rio
   Lua 5.5.1, apart from the intended differences the decision log records: ADR-0018 (memory is
   freed by reference counting and a loop collector), ADR-0010 (precompiled chunks use Lunite's
   own format), ADR-0019 (objects print as IDs, never addresses), and ADR-0086 (every script gets
   the strict checks). The conformance scripts in `tests/conformance/`, each paired with a reference
   twin, check this, interpreted and with the JIT forced on.
2. No script, precompiled chunk, or call from the host can read freed memory, panic, or crash the
   host process. Hostile-input tests and fuzz targets check every parser and loader of outside
   data, and no crate outside `lunite-jit` contains `unsafe`.
3. Memory is freed when its last reference goes, or, for reference loops, by the loop collector
   (ADR-0018). The same script with the same inputs and hash seed frees the same values in the
   same order on every run, interpreted or compiled, and a state never uses more memory than
   its host's limit.
4. A Rust program embeds Lunite by adding one crate, `lunite`, and `cargo tree` then lists
   only Lunite's own crates.
5. A host picks each state's libraries and limits, and a script can't exceed a memory, instruction,
   output, or call-depth limit (ADR-0014, ADR-0100). No script changes the standard library that
   other code uses (ADR-0098).
6. Scripts use the dense syntax of ADR-0094, with 0-based indexes, half-open ranges, locals by
   default, lists, tuples, and sets, and can use optional types. Every script gets the strict
   checks, for undeclared variables and wrong argument counts.
   [`specs/language.md`](specs/language.md) defines the language (ADR-0006, ADR-0023 through
   ADR-0026, ADR-0086, and ADR-0094).
7. One binary, `lunite`, runs scripts and checks them: `run`, `test`, `check` (types), `lint`,
   `fmt`, and `sast`, with stable diagnostic codes and SARIF output for code scanning. With no
   network, it teaches the language with `primer`, looks up one library function with `api`, and
   explains each code with `explain` (ADR-0085, ADR-0095). `run` gives a script no files and no
   shell unless a flag grants them (ADR-0099). It also starts a script crate with `new` and `init`,
   and leaves its dependencies to Cargo (ADR-0081). `mcp` gives an agent without a shell three
   tools: one runs a script, one checks it, and one looks up the language (ADR-0104).
8. Editors get type-aware auto complete, live diagnostics, and a debugger through `lunite lsp`
   and `lunite dap` (ADR-0015).
9. Lunite meets the performance budgets below once they are agreed.
10. Lunite runs on Linux, Windows, macOS, Android, iOS, and the web, with the JIT on every one
    that allows executable memory, and the same script with the same inputs and hash seed gives
    the same output and the same collection log on every target (ADR-0027). CI tests each target
    listed in [`03-platforms.md`](03-platforms.md).
11. Lunite libraries are script crates: Rust crates that also hold Lunite modules, managed by Cargo
    and published on crates.io (ADR-0081). `Cargo.toml` gives each one's name, version,
    dependencies, and exported modules, and `Cargo.lock` pins every version. A Rust host and
    `lunite run` can both use one, and a module can `require` only its own crate, the script crates
    its `Cargo.toml` lists, and its host's modules (ADR-0038: packages and modules).
12. A coding agent finishes a task in Lunite with fewer tokens than in Python, counting everything
    it reads to learn Lunite and every retry. The test of M6.3 checks this with several models, and
    M7.10 repeats it with the finished binary.

## Non-goals

- Likeness to Lua or Python, and a language that people find easy to learn (ADR-0093).
- A collector that runs on a timer or on a thread of its own, or a tracing collector that
  replaces reference counting (ADR-0018).
- Third-party code, including test, lint, and format tools (ADR-0002).
- Running Lua scripts unchanged, whether written for Lua 5.5, an earlier version, or LuaJIT, and a
  mode that does: Lunite's operators, indexes, and ranges differ from Lua's (ADR-0001,
  ADR-0023).
- Checking types at run time (ADR-0006).
- Printing memory addresses, from `tostring`, `%p`, or anything else (ADR-0019).
- Loading chunks compiled by PUC-Rio's `luac` (ADR-0010).
- A JIT on iOS or the web, where an app can't run machine code it writes (ADR-0027).
- The Lua C API, and C modules built for PUC-Rio Lua (ADR-0017).
- A package manager, a lock file, or a registry of Lunite's own (ADR-0081).
- Running a crate's Rust code from `lunite`, its build script included. Building a Rust host runs
  the build scripts of its crates, as Cargo always does (ADR-0081).
- Installing packages from LuaRocks, whose package files run code and whose packages are written
  for Lua (ADR-0038).

## Budgets

These targets are proposed and not yet agreed. The owner sets each one. M11.1 makes each agreed
budget for the interpreter a check that fails the build, and M15.6, M17.9, and M19.5 add those for
the language server, the baseline JIT, and the optimizing JIT.

The benchmark machine, on which the budgets are measured, is the development machine: a laptop with
an Intel Core i7-11800H (x86-64, 16 threads) and 15 GB of memory, running Linux. There,
[`cargo xtask bench`](04-quality.md#xtask) runs the 18 scripts in `benches/lua/` on Lunite, and each
one's Lua 5.5 twin in `benches/lua/reference/` on PUC-Rio Lua 5.5.1.

| Budget | Target (proposed) | Measured on 2027-01-01 |
| :- | :- | :- |
| Interpreter run time, geometric mean over `benches/lua/` | At most 1.25 times PUC-Rio Lua 5.5.1's time on the same machine | 2.7 times |
| Baseline JIT run time, geometric mean over `benches/lua/` | At most 0.75 times PUC-Rio Lua 5.5.1's time | Not built yet |
| Optimizing JIT run time, geometric mean over `benches/lua/` | At most 0.33 times PUC-Rio Lua 5.5.1's time | Not built yet |
| Peak memory over `benches/lua/` | At most 1.25 times PUC-Rio Lua 5.5.1's peak resident memory | 1.95 times, by geometric mean |
| Longest loop collection over `benches/lua/` | At most 2 ms | 13 ms in `sort`, 3 ms in `trees`, and less in the others |
| Creating a state with the full standard library | At most 100 µs | 82 µs, on 2027-01-02 |
| `lunite check` and `lunite lint` on 100,000 lines of Lua | At most 2 s, from a cold start | Not built yet |
| Language server completion on a 5,000-line file | At most 50 ms for 95% of requests | Not built yet |

The notes on M6.8 in the [roadmap](roadmap.md) give the numbers of each script, and those on M6.9
what a new state takes.

## Assumptions

Revisit these if any turns out to be wrong.

- PUC-Rio Lua 5.5.1 is the reference for what Lunite keeps from Lua 5.5, and Lua 5.5 bug-fix
  releases won't change output that conformance scripts depend on (ADR-0001).
- Coding agents, not people, write and read most Lunite code (ADR-0093).
- A model that has read a short reference can write the dense syntax, though it thinks longer than
  in Python, and the smallest models fail more often (M6.3's test of seven models).
- Hosts are Rust programs. A C or C++ host would need the C API that ADR-0017 rules out.
- Each Lua state runs on one thread at a time. A host that needs parallel scripts runs one state
  per thread.
- A host that can't accept a collection pause at an allocation-driven point turns those runs off
  and collects at points it chooses, such as between frames (ADR-0018).
- Hosts on all six platforms embed Lunite as a Rust crate built for their target, and iOS and
  web hosts accept the interpreter's speed (ADR-0027).
- GitHub's runners, the Android emulator, and the iOS simulator stay available to CI for every
  target in [`03-platforms.md`](03-platforms.md).
- Contributors who record conformance output install PUC-Rio Lua 5.5.1 themselves. CI compares
  against the recorded output and doesn't need it.
- Editors that users choose have built-in clients for the Language Server Protocol (LSP) and the
  Debug Adapter Protocol (DAP), or users accept configuring one.
- Users who run a script crate with `lunite run` have Cargo installed, and crates.io accepts crates
  made mostly of Lunite modules (ADR-0081).

## Scope estimate

Sizes are for one experienced engineer working full time: S is up to one week, M is one to four
weeks, L is one to three months, and XL is more than three months.

| Area | Size | Why |
| :- | :- | :- |
| Workspace, coverage, conformance runner, and CI (M0) | M | Coverage through `llvm-tools` and a fuzzer, both of Lunite's own |
| Lexer, parser, and syntax trees (M1) | L | A lossless tree, error recovery, and two outputs from one parser (ADR-0009), with Python's precedence and conditional expressions |
| Bytecode and compiler (M2) | L | Register allocation, upvalues, Lua 5.5's `global` rules, and constant folding |
| VM core: heap, values, tables, interpreter, metamethods, coroutines (M2) | XL | Lua 5.5's behavior where the language keeps it, Python's results for operators, lists, tuples, sets, and truth, reference counting, a deterministic loop collector, and PUC-Rio's error messages |
| Standard library (M3) | L | `string.format` and number printing that match PUC-Rio byte for byte, patterns, `string.pack`, every position moved to count from 0, Python's format mini-language, and the `list`, `tuple`, and `set` libraries |
| Embedding API and sandbox (M3) | M | Rust types that tie values to their state, plus limits counted inside library calls |
| Script crates and modules (M4) | M | A TOML parser that keeps comments for editing, a module graph built from Cargo's metadata or from a host's crates, a namespace for each crate in the VM and the tools, and a generated file of modules |
| Help for coding agents and newcomers in the binary (M5) | M | Hints for Python's syntax and names, a traceback in the VM, JSON errors, flags for the seed and limits, a page for each diagnostic code, a primer whose examples run as tests, and a test runner |
| The dense syntax and its reference (M7) | XL | A test with several models, a second parser, compiler changes, types with a fixed field layout, a denser library, every script and Rust test converted, a parser written in Lunite as a test, and a small server for agents without a shell |
| A faster interpreter and safe defaults (M6) | L | A profile and its fixes, benchmark scripts with Lua 5.5 twins, a read-only library, two new limits, every operation's work and memory counted, and flags that grant files |
| Type annotations and strict checks (M8) | M | Annotations that the compiler drops, two checks in every chunk, every wrong name in one run, and strings and lists that grow in place |
| Permissions for script crates (M9) | M | A key in `Cargo.toml`, a check in each function that reaches outside the state, and hostile tests of crates that borrow each other's functions |
| First release (M10) | M | Release documents, a security review and its fixes, API review by hand, and package checks |
| Interpreter budget checks (M11) | S | A check that fails the build when the interpreter exceeds an agreed budget |
| Type checker (M12) | XL | Gradual types, inference, narrowing, and types for the whole standard library |
| Linter and formatter (M13) | M | Shared analysis; a formatter that keeps comments and never changes meaning |
| SAST (M14) | L | Taint analysis across functions and files, and SARIF output |
| Language server (M15) | L | JSON, JSON-RPC, incremental analysis, and completion on code that doesn't parse yet |
| Debugger (M16) | M | VM hooks, the debug protocol, and debugging inside a running host |
| Baseline JIT for x86-64 (M17) | XL | An x86-64 encoder, executable memory, instructions rewritten in place, guards, and exits back to the interpreter |
| JIT on every platform that allows it (M18) | L | An AArch64 encoder and baseline tier, and executable memory, calling conventions, and unwind tables for Windows, macOS, and Android |
| Optimizing JIT (M19) | XL | SSA form, register allocation, inline caches, and removing redundant counts, for both backends |
| Math functions with the same bits everywhere (M2.6) | M | Sine, exponent, logarithm, and power within one unit in the last place, from IEEE 754's exact operations only |
| Six platforms in CI (M3.15, M3.25, and M3.26) | M | Test runners for the Android emulator, the iOS simulator, and a browser harness of Lunite's own, plus eleven CI jobs |

## Top risks and mitigations

| Risk | Mitigation |
| :- | :- |
| A loop collection pauses a script longer than its host accepts (ADR-0018) | Self-recursion and classes make no loops; strings and prototypes are never visited; the linter flags loop patterns (M13.2); hosts can turn off collections by allocation count and collect between frames; a proposed budget caps the pause at 2 ms, which one benchmark exceeded by far on 2027-01-01, with 13 ms; the backlog holds an incremental collector |
| Something makes collections happen at different points between runs, between targets, or between the interpreter and the JIT | Only Lua heap bytes count toward the threshold, by fixed charges that no target or allocator changes (ADR-0021); nothing orders by address or hash; the conformance runner compares each script's collection log with the one stored for it, and a fuzz target compares the interpreter's with the JIT's (M17.8) |
| A bug in generated code breaks memory safety | `unsafe` stays in two modules under seven invariants (ADR-0013); every conformance script also runs with the JIT forced on; a fuzz target compares the interpreter with the JIT (M17.8) |
| Lunite's output differs from PUC-Rio's in details, such as float printing, `string.format`, or error messages | Conformance scripts compare with PUC-Rio's exact output for their Lua 5.5 twins; Lunite ports PUC-Rio's behavior, never its code; differences are fixed or recorded in a decision |
| The interpreter is too slow for its users: on 2027-01-01, 15 small programs took about 2.4 times as long as on PUC-Rio Lua, and 1.3 times as long as in Python | A profile found the causes, and M6.7 fixed the largest, which made those programs about three times as fast; specialized instructions and the JIT can follow after the first release (M17) |
| Counting references makes the interpreter slower than PUC-Rio's | `cargo xtask bench` measures the cost: on 2027-01-01, 5% of the time on average and 12% at most, far below the third at which ADR-0018 reopens the decision; the optimizing JIT removes redundant counts (M19.2) |
| A platform behaves differently: math results, a NaN's sign, stack sizes, or executable memory | `lunite-math` gives the same bits everywhere; every NaN prints as `nan`; the parser's nesting tests run on a 256 KB stack, and nested calls on the 1 MB that hosts are told to give (ADR-0110); the JIT falls back to the interpreter when a system refuses executable memory (ADR-0028); CI runs every target from M3.26 on |
| The plan is large for its team | Milestones deliver usable parts in order: a parser, an interpreter, embedding, script crates, and the rest of the language, then a first release, then the tools, and the optional JIT last (ADR-0091: release once the language is complete) |
| Models spend more on a task in Lunite than in Python, because they think longer and make more mistakes in a language that they haven't seen. M6.3's test found this for each of its seven models, at a median of 1.77 times the price in the dense syntax | Every construct comes from a widely used language (ADR-0094); the reference stays within 4,200 bytes, about 1,500 tokens (ADR-0095); each mistake that the test recorded gets an error that says what to write instead (M7.7); M7.10 repeats the test before the first release, and a median above 1.77 reopens ADR-0106, in which the owner kept the dense syntax |
| A script does work, or uses memory or stack, in a way that no limit counts, and slows or ends its host | M6.4, M6.5, and M6.6 look for each such way and close it before the default of `lunite run` relies on the limits; the gaps that the system's allocator leaves stay open, so a host that runs hostile scripts also limits its process (ADR-0109); a security review comes before the first release (M10.2) |
| An agent runs code that nobody has read, and it reads secrets or deletes files | `lunite run` grants no files, no shell, and no environment without a flag (ADR-0099, M6.11), and limits output as well as memory and work (ADR-0100, M6.10) |
| A script crate turns hostile in an update | It gets only the permissions that it declares and its host approves (ADR-0101, M9), and it can't change the library for other code (ADR-0098, M6.9) |
| A hostile project makes `lunite` run a program through Cargo, or read a file outside a crate (ADR-0081, ADR-0082) | `lunite` runs only `cargo metadata`, which runs no crate's code; the commands that only read a project start it outside the project's folder, so its Cargo and rustup settings don't apply; links that leave a crate are refused; hostile-input tests for each, and a fuzz target for the metadata (M4) |
| crates.io's team decides that script crates don't belong there (ADR-0081) | The owner asks before the first one is published; each script crate is a Rust library that Cargo builds; paths, Git, and another registry work without crates.io |
| A conformance script and its Lua 5.5 twin drift apart, so a pair passes while testing different things | Twins keep each statement on the same line and make the same calls in the same order; reviews read them side by side; the runner fails on a script without a twin |
| Without a coverage-guided fuzzer, deep bugs go unfound | Grammar-based generation of valid Lua, mutation of saved inputs, and differential testing between the interpreter and the JIT (see [`04-quality.md`](04-quality.md)) |
