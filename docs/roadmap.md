# Roadmap

This file is the plan for building Lunite, from an empty workspace through the first release on
crates.io to the analysis tools and the just-in-time (JIT) compiler. Each milestone ends with
something a user can see or use, and each task says what to build, how to tell it worked, and the
commands that check it. Why each choice was made is in [`decisions.md`](decisions.md); how each part
works is in [`specs/`](specs/).

## How to use this file

- Work from the top down. A task is unblocked when every task in its `Depends` line is ticked.
- Milestones and tasks are numbered in the order they are listed. The owner asked for that on
  2026-12-30, so earlier commits use other numbers. [Old task numbers](#old-task-numbers) gives the
  new number of each.
- Tick a task only after its `Accept` results hold and its `Verify` commands ran and passed, along
  with every check in "Definition of done" in [`../CLAUDE.md`](../CLAUDE.md). Those checks apply to
  every task, so `Verify` lists only the commands that belong to the task itself.
- A task with a `Decide first` line waits for the owner's answer before work starts.
- A milestone's exit criteria are checked by a person, who closes the milestone.
- Within each milestone, work happens on Linux on x86-64. From M3.26 on, CI also builds and tests
  every target in [`03-platforms.md`](03-platforms.md), and a task's checks pass on each.
- A task that needs PUC-Rio Lua 5.5.1 to record output, on a machine without it, leaves its box
  unticked with a `⏳ needs PUC-Rio Lua 5.5.1` line naming the check that remains.
- A conformance script that a task adds comes with its Lua 5.5 twin in
  `tests/conformance/reference/` and the twin's recorded `.out` file, as
  [`04-quality.md`](04-quality.md#conformance-scripts) describes.
- A Lunite script that a task finished before 2026-12-22 names as `.lua`, such as
  `tests/extensions/truth.lua`, is now a `.lit` file (ADR-0092: Lunite's files end in `.lit`). Only
  the Lua 5.5 twins in `tests/conformance/reference/` end in `.lua`.

## M0 — A workspace where every check runs

**Goal:** A contributor can clone the repository and run every check, including coverage, the
fuzzer, and the conformance recorder, on an empty workspace, locally and in CI.

- [x] **M0.1 — workspace: create the Cargo workspace**
  - Note: Built on 2026-11-24 with Rust 1.100.0 (rustc `0ef1bc386`, 2026-11-09), Cargo 1.100.0, and
    `resolver = "3"`. The 21 members follow the crate map's order, and no crate depends on another
    yet: each task adds the dependencies its code needs.
  - Note: `[workspace.lints]` holds the lints `.claude/rules/rust.md` names (`unsafe_code` forbidden,
    `unsafe_op_in_unsafe_fn` and `clippy::undocumented_unsafe_blocks` denied, and `missing_docs`,
    `missing_debug_implementations`, and `unreachable_pub`), plus Clippy lints for the rule's other
    points: `allow_attributes`, `allow_attributes_without_reason`, `unwrap_used`, `dbg_macro`,
    `todo`, `unimplemented`, `print_stdout`, `print_stderr`, and four `cast_*` lints. `clippy.toml`
    allows `unwrap` in tests, but not in a helper function in a crate's `tests/` folder, which uses
    `expect` instead.
  - Note: No crate sets `version`, so Cargo gives each one 0.0.0 and won't publish it.
  - Note: 2026-12-02, the owner's choice (ADR-0052: publish every crate at 0.1.0 from a version
    tag, to reserve its name): every member now has the workspace's version, 0.1.0, and
    `lunite-toml` and `lunite-package` joined the workspace with only their crate docs.
  - Note: Step 3 of the definition of done, coverage, couldn't run, because M0.3 builds
    `cargo xtask coverage`. Until then, `cargo xtask` runs an empty `main` and exits with status 0
    whatever it is given.
  - Do:
    - Write the root `Cargo.toml` with every crate in the crate map of
      [`01-architecture.md`](01-architecture.md#crate-map) as a member, `[workspace.package]` with
      edition 2024, `rust-version = "1.100"`, and the MIT license, and `[workspace.lints]` as
      `.claude/rules/rust.md` describes.
    - Write `rust-toolchain.toml` pinning Rust 1.100.0 with Clippy, rustfmt, and `llvm-tools`, plus
      `clippy.toml` and `.cargo/config.toml` with the `xtask` alias.
    - Create each crate with a `lib.rs` or `main.rs` that holds only its crate-level doc comment,
      and commit `Cargo.lock`.
  - Accept:
    - `cargo build --workspace --locked` builds every crate with no warnings.
    - The tree command lists only Lunite's own crates.
  - Verify: `cargo build --workspace --locked`;
    `cargo tree --workspace --edges normal,build,dev --target all --prefix none` (expect only
    `lunite` crates and `xtask`)

- [x] **M0.2 — testkit: seeded generator and property tests**
  - Note: Built on 2026-11-25. The xoshiro authors publish reference C code, not a list of outputs,
    so the expected numbers in `crates/testkit/tests/random.rs` come from `splitmix64.c` and
    `xoshiro256starstar.c` at <https://prng.di.unimi.it/>, compiled with GCC 13.3.0 on x86-64 Linux.
    From the state `{1, 2, 3, 4}`, xoshiro256** gives `11520`, `0`, and `1509978240` first. Seeded
    with 0, which fills the state from SplitMix64, it gives `11091344671253066420` first.
  - Note: The runner shrinks the record of a generator's random choices, not the case itself, so no
    generator needs a shrinking function of its own. A run checks 256 cases from seed 0 by default,
    tries at most 10,000 edits while shrinking, and gives case `i` the seed `seed + i`. The crate
    never prints: `Config::assert` panics with a report that holds the seed, and the test harness
    prints the report.
  - Note: The property `x <= 1000`, on numbers below `u64::MAX` from seed 0, fails on its first case,
    `11091344671253066419`, which shrinks to `1001` after 61 smaller failing cases.
  - Note: Step 3 of the definition of done, coverage, couldn't run as written, because M0.3 builds
    `cargo xtask coverage`. Measured by hand with `-C instrument-coverage`, `llvm-profdata`, and
    `llvm-cov report` from the `llvm-tools` component, the crate's tests cover all 235 of its lines
    and all 236 of its regions.
  - Depends: M0.1
  - Do:
    - Build `lunite-testkit` as [`04-quality.md`](04-quality.md#lunite-testkit) describes: a
      SplitMix64 seed expander, xoshiro256**, and a property runner that shrinks a failing case and
      prints its seed.
  - Accept:
    - The same seed gives the same sequence on every run, matching the reference outputs that the
      xoshiro256** authors publish.
    - A property that fails for values above 1,000 is reported with a shrunk case of 1,001.
  - Verify: `cargo test -p lunite-testkit --locked`

- [x] **M0.3 — xtask: coverage command**
  - Note: Built on 2026-11-25. `cargo xtask coverage` runs `cargo test --workspace --locked --tests`
    with `RUSTFLAGS="-C instrument-coverage"` in `target/coverage/`, twice: once with `--no-run`,
    to list the programs Cargo built, and once to run them. It merges the profiles with
    `llvm-profdata merge -sparse`, then reads the regions from `llvm-cov export -format=text` and the
    lines from `llvm-cov export -format=lcov`. It finds both tools from
    `rustc --print sysroot --print host-tuple`, in `lib/rustlib/<host>/bin/`. It reads Cargo's and
    `llvm-cov`'s JSON with a reader of its own, in `xtask/src/json.rs`.
  - Note: It takes the union of every instantiation, the second option in M0.2's note: a region
    counts as covered when any copy of its function ran it, and a line when `llvm-cov`'s view of
    the whole file, which adds up every copy, shows that it ran. In the fixture of
    `xtask/tests/coverage.rs`, whose tests run each branch of a generic function in a different
    copy, `llvm-cov report` gives the function 4 of its 5 regions, and the command gives all 5.
  - Note: It counts each crate's files outside `tests/`, `benches/`, and `examples/`, the same
    files M0.2 measured by hand. The owner confirmed this rule on 2026-11-25. Integration tests can
    hold code that never runs by design, such as the end of a `#[should_panic]` test, or a
    generator that a run of 0 cases never calls, as in `crates/testkit/tests/property.rs`. Doc
    tests don't run under it, because stable Rust can't instrument them. Build scripts aren't
    measured either, and no crate has one yet.
  - Note: On 2026-11-25, on this machine (x86-64 Linux, Rust 1.100.0), a run from an empty
    `target/coverage/` took 2.1 s and covered all 1,691 lines and 1,986 regions, in `lunite-cli`,
    `lunite-testkit`, and `xtask`. `crates/cli/tests/cli.rs` runs the `lunite-cli` binary, and
    `xtask/tests/coverage.rs` runs the `xtask` binary, so each `main` runs under the tests.
  - Note (from M0.1): `crates/cli/src/main.rs` and `xtask/src/main.rs` each hold an empty
    `fn main` that no test calls, so the coverage run has to reach both, for example by running
    each binary from an integration test.
  - Note (from M0.2): `llvm-cov report` scores a generic function by its one instantiation that
    covers the most regions, not by the union of all its instantiations. A generic function that
    tests call with different closures can therefore show a missed region that a test does run.
    `lunite-testkit` reaches 100% on that measure because its tests share named generator and
    property functions. The coverage command should either keep that measure, or take the union of
    every instantiation's regions from `llvm-cov export`.
  - Depends: M0.1
  - Do:
    - Build `cargo xtask coverage` as [`04-quality.md`](04-quality.md#xtask) describes, finding
      `llvm-profdata` and `llvm-cov` under `rustc --print sysroot`.
  - Accept:
    - It prints line and region coverage for each crate, and fails below 100%.
    - Its own test, on a fixture crate with one uncovered function, sees it fail.
  - Verify: `cargo xtask coverage` (expect 100% of lines and regions); `cargo test -p xtask --locked`

- [x] **M0.4 — fuzz: the fuzzer and regression replay**
  - Note: Built on 2026-11-25. `lunite-fuzz` is a program, as `xtask` is, and `cargo xtask fuzz`
    runs it with `cargo run --locked --package lunite-fuzz`, in Cargo's dev profile. It sends
    1,000 runs to each child process, and gives each input 1,000 ms unless `--time-limit` says
    otherwise. The parent hands a child its batch, and reads its progress, through two files in a
    work folder, `lunite-fuzz-<process ID>` in the system's temporary folder, which it removes
    when it ends. On this machine (x86-64 Linux, an Intel Core i7-11800H, Rust 1.100.0), one
    million runs of `fixture-panic` from an empty corpus take 8.3 s.
  - Note: Without coverage guidance, a fuzzer doesn't find a 4-byte prefix from nothing, so
    `fixture-panic`'s corpus, `fuzz/corpus/fixture-panic/fuz.bin`, holds the text
    `FUZ, one byte short of what fixture-panic panics on`. From seed 0, run 676 splices it into a
    52-byte input that starts with `FUZZ`, which shrinks to `FUZZ`, saved as
    `fuzz/regressions/fixture-panic/c6d0a3857a0d9820.bin`. The command exits with status 1, because
    a run failed.
  - Note: `fixture-hang` follows links through its input, where each byte is the index of the next,
    with no bound on the steps. From seed 0 and no corpus, run 1750 hangs on a 3-byte input, which
    shrinks to the single byte 0. Shrinking a hang costs the time limit for each smaller input that
    still hangs, so the whole run takes about 3 s at 1,000 ms. A child that the runner stops never
    writes its coverage profile, so every line of the fixture also runs on inputs that pass.
  - Note: The saved `FUZZ` input stays in `fuzz/regressions/`, so `cargo test` replays it. Each
    target says how its saved inputs must replay: a fixture's must still fail as it is built to,
    and the input of a target that checks Lunite's code must pass.
  - Note: 2026-12-03, the user's choice: on Linux, the time limit now counts the CPU time that a
    child uses on an input, which the runner reads from `/proc/<pid>/stat`, in `fuzz/src/runner.rs`.
    A child that makes no progress for 30 times the limit by the wall clock is stopped, and its
    input is reported as `stalled`, which shrinks and replays as a hang. Wall-clock time had turned
    other jobs' load and a disk busy with swap into false hangs in M2.21's million-run campaigns.
    Other systems still count wall-clock time, because `std` can't read another process's CPU time
    there.
  - Note: 2026-12-06, the user's choice: on Linux, only the time a child sleeps counts toward a
    stall, its state `S` in `/proc/<pid>/stat`, and each look adds at most 10 ms. Time it waits for
    the disk or a processor, or is stopped, no longer counts. The wall-clock rule had stalled the
    replay test in `fuzz/tests/fuzzer.rs`, whose 100 ms limit gives a 3 s window, at a load average
    of 44 on 16 threads with `/proc/pressure/io` full near 80%. It would also have stalled a
    campaign suspended with Ctrl-Z for more than 30 s.
  - Depends: M0.2
  - Do:
    - Build `lunite-fuzz` in `fuzz/` as [`04-quality.md`](04-quality.md#lunite-fuzz)
      describes: targets, mutation, a fixed seed, child processes with a time limit, shrinking, and
      saving to `fuzz/regressions/`.
    - Add `cargo xtask fuzz`, and a test that replays every saved input.
  - Accept:
    - A fixture target that panics on inputs starting with `FUZZ` is found from seed 0, shrunk to
      those 4 bytes, saved, and then replayed by `cargo test`.
    - A fixture target that loops forever is reported as a hang within its time limit.
  - Verify: `cargo xtask fuzz fixture-panic --seed 0 --runs 100000` (expect one saved input);
    `cargo test -p lunite-fuzz --locked`

- [x] **M0.5 — xtask: conformance recorder**
  - Note: Built on 2026-11-25. `cargo xtask record` finds the workspace's root with
    `cargo metadata`, as `cargo xtask coverage` does, then runs `lua -E -v`, and `lua -E <name>` on
    each script, from `tests/conformance/reference/`. `-E` makes Lua ignore `LUA_INIT` and its other
    environment variables. It accepts an interpreter whose first line of output from `-v` is
    `Lua 5.5.1`, alone or followed by whitespace, so it refuses `Lua 5.5.10` and LuaJIT. It saves
    the `.out` files only after every script exits with status 0, and prints `new`, `changed`, or
    `unchanged` for each one. The 5.5.1 sources on lua.org, read on 2026-11-25, keep `-E`, and
    their `lua.h` defines the line that `-v` prints as
    `Lua 5.5.1  Copyright (C) 1994-2026 Lua.org, PUC-Rio`.
  - Note: CI never installs PUC-Rio Lua, so `xtask/tests/record.rs` runs the task with a stand-in
    interpreter, a Rust program that the tests compile with `rustc`. The tests check that it
    refuses Lua 5.4.7, an interpreter that prints no version, and one whose `-v` fails, and that
    recording a script twice reports its `.out` file `unchanged` the second time.
  - Note: On 2026-11-25, with the owner's go-ahead, PUC-Rio Lua 5.5.1 was built in a scratch folder
    with `make linux` and GCC 13.3.0, from `lua-5.5.1.tar.gz` on lua.org: 398,643 bytes, SHA-256
    `1c4b4068d67061f2a2231ad2b5422e77acea1487ea9890f6320af614f4373dce`, as lua.org lists. Its
    `lua -v` printed the line above. `cargo xtask record tests/conformance/reference/hello.lua`
    saved `hello.out`, the 13 bytes `hello, world` and a newline, and reported it `new`. A second
    run, and a run with no script named, reported it `unchanged`.
  - Depends: M0.1
  - Do:
    - Build `cargo xtask record`, which runs PUC-Rio Lua 5.5.1 on the reference scripts in
      `tests/conformance/reference/` and writes their `.out` files, as
      [`04-quality.md`](04-quality.md#xtask) describes.
    - Add `tests/conformance/hello.lua`, which prints one line, its twin
      `tests/conformance/reference/hello.lua`, and the twin's recorded `.out` file.
  - Accept:
    - It refuses, with a clear message, an interpreter whose `lua -v` doesn't report Lua 5.5.1.
    - Recording a script twice gives the same `.out` file.
  - Verify: `cargo xtask record tests/conformance/reference/hello.lua`;
    `cargo test -p xtask --locked`

- [x] **M0.6 — ci: the CI workflow**
  - Note: Written on 2026-11-25. `.github/workflows/ci.yml` runs seven jobs on `ubuntu-latest`, one
    for each automated check of [`04-quality.md`](04-quality.md#automated-checks) and one that
    fuzzes: Format, Clippy, Test, Documentation, Coverage, Dependencies, and Fuzz. Each job checks
    out the code with `actions/checkout` v7.0.1, the newest release that `git ls-remote` listed on
    2026-11-25, pinned to its commit `3d3c42e5aac5ba805825da76410c181273ba90b1`. It then runs
    `rustup toolchain install`, which with no toolchain named installs the one that
    `rust-toolchain.toml` pins, with its components, as rustup 1.29.3's help says. Each job has only
    `contents: read`, runs its steps in `bash` with `-e` and `-o pipefail`, and fails if it runs
    longer than 30 minutes.
  - Note: The fuzzer has two new options for the Fuzz job. `--seconds <n>` stops a campaign once
    `n` seconds have passed, checking the time before each batch of 1,000 runs, and without
    `--runs` it sets no limit on the runs. On this machine (x86-64 Linux, an Intel Core i7-11800H),
    `cargo xtask fuzz fixture-panic --seconds 5` with an empty corpus made 2,438,000 runs in 5.04 s.
    `--list` prints each target whose saved inputs replay as `Kind::Passed`, which leaves out the
    fixtures. The job runs `cargo xtask fuzz <target> --seed 0 --seconds 60` on each, so it fuzzes
    nothing until M1.9. With a stand-in `--list` that printed `fixture-panic`, the job's script
    stopped with status 1 at the panic in run 676, and `--seed 676 --runs 1` found it again.
  - Note: The Dependencies job fails when `cargo tree` prints a line that is neither empty nor a
    crate named `lunite`, `lunite-<part>`, or `xtask` with a path under `$GITHUB_WORKSPACE`.
    Run on this workspace, its script passed. On a made-up list with a crates.io package and a Git
    package, it printed those two lines and stopped with status 1.
  - Note: Checked on GitHub on 2026-11-25, in pull request #2. On `d64cbbf`, CI run 45705186779
    passed all seven jobs with `rustc 1.100.0`: Test ran 268 tests with none failed or ignored,
    Coverage reported all 3,573 lines and 4,187 regions covered, and Fuzz printed
    `No fuzz target checks Lunite's code yet.` Commit `7cbc896` removed the spaces in one closure
    in `fuzz/src/target.rs`, and run 45736347594 failed the Format job with that diff while the
    other six passed. Its revert, `6c94d5d`, passed run 45736497912. The owner then made the seven
    jobs required checks from GitHub Actions in the `BestBranch` ruleset, which GitHub's rules
    API listed for `main`.
  - Note (from M0.4): The fuzzer stops after `--runs` runs, and has no option for a length of time,
    so the run of 60 s per target needs one, such as `--seconds`, or a number of runs measured to
    take about 60 s. `cargo xtask fuzz` exits with status 1 when a run fails, which fails the job.
    The two fixture targets fail on purpose, so CI fuzzes only the others, and there are none
    until M1.9.
  - Depends: M0.3, M0.4
  - Do:
    - Write `.github/workflows/ci.yml`, running the automated checks of
      [`04-quality.md`](04-quality.md#automated-checks) and a fuzz run of 60 s per target, on
      `ubuntu-latest`, with `permissions: {}` at the top, each job's permissions set to the least
      it needs, and every action pinned to a full commit hash.
    - Update `CONTRIBUTING.md` and the pull request template to say CI runs the checks.
  - Accept:
    - A pull request shows every job, and a pull request with a formatting error fails.
  - Verify: open a pull request and observe its checks on GitHub; the owner then makes each job
    required for `main`

**Exit criteria (M0):** A fresh clone runs every check with the documented commands; CI runs them
on every pull request; the owner has made the jobs required.

---

## M1 — Parse Lunite, with errors that point at the problem

**Goal:** `lunite parse` reads any Lunite file, reports syntax errors in the words PUC-Rio
Lua 5.5.1 uses wherever the syntax is Lua's, and prints a lossless tree, which every later tool
builds on.

- [x] **M1.1 — syntax: source text, spans, and line maps**
  - Note: Built on 2026-11-25. `crates/syntax/src/source.rs` holds `SourceId`, with `new` and
    `index`; `Span`, with public fields and its end excluded; `LineMap`, with `new` and `line_col`;
    and `MAX_SOURCE_LEN`. `crates/syntax/src/error.rs` holds the crate's error enum, `Error`, whose
    one variant so far is `SourceTooLong`.
  - Note: `MAX_SOURCE_LEN` is `u32::MAX - 1` bytes, one byte less than the spec first said. In a
    source of `u32::MAX` bytes with no line break, the column just past the end would be `2^32`,
    which a `u32` can't hold. `line_col` gives an offset past the end the position of the end, so
    it never panics.
  - Note: The line counting follows `inclinenumber` in Lua 5.5.1's `llex.c`, read on lua.org on
    2026-11-25. `crates/syntax/tests/source.rs` checks the line map against a model of it on all
    21,845 sources of up to seven bytes made from `a`, `\n`, `\r`, and 0xFF. The project has no
    mutation tool, so the change was checked by hand: each of nine edits to `source.rs`, such as
    pairing `\n\n`, dropping the clamp at the end, or moving the length limit, failed at least one
    test.
  - Depends: M0.1
  - Do:
    - Build `Span`, `SourceId`, and `LineMap`, as [`specs/syntax.md`](specs/syntax.md#source-and-spans)
      describes.
  - Accept:
    - Line and column are right for every line ending PUC-Rio counts, and for sources that aren't
      valid UTF-8.
  - Verify: `cargo test -p lunite-syntax --locked`

- [x] **M1.2 — syntax: the lexer**
  - Note: Built on 2026-11-25. `crates/syntax/src/token.rs` holds `TokenKind`, `Token`, `Trivia`,
    and `TriviaKind`. `crates/syntax/src/lexer.rs` holds `lex`, `Lexed`, and `Origin`, with
    `lexer/error.rs` for `LexError`, `LexErrorKind`, and `Near`, `lexer/escape.rs` for escapes and
    long brackets, and `lexer/numeral.rs` for `Number` and `numeral_value`. Each token keeps its
    leading and trailing trivia, and the lexer goes on after an error, as
    [`specs/syntax.md`](specs/syntax.md#lexer) describes.
  - Note: PUC-Rio Lua 5.5.1 was already built on this machine, in
    `~/.local/share/lua/src/lua-5.5.1`, from a `lua-5.5.1.tar.gz` whose SHA-256 matches the one
    M0.5 records, and its sources matched the tarball's. Its `llex.c`, `lobject.c`, and
    `lauxlib.c` decided each rule and message. `cargo xtask record` with `LUNITE_PUC_LUA` set to
    its `lua` saved `lexer.out`, 17 lines, and a second run reported it `unchanged`. The 54 broken
    chunks in `crates/syntax/tests/lexer.rs` hold the messages its `load` gave them.
  - Note: With `Origin::File`, the lexer skips a byte order mark and a first line that starts with
    `#`, up to its first `\n`, as `luaL_loadfilex` does, and builds the line map so that a lone
    `\r` in that line ends no line: for a file `cr.lua` holding `#!x\ry\nx = 0x`, PUC-Rio gave
    `cr.lua:2: malformed number near '0x'`. `load` skips neither, so `Origin::String` doesn't.
  - Note: `Number` and `numeral_value` are public because rustc's `dead_code` lint, an error
    under the check commands, reports an enum's payload that no code reads, and because `tonumber`
    and the compiler will need the same conversion. Hexadecimal floats are converted by Lunite's own code, which rounds as
    glibc's `strtod` does; 19 values near the limits of rounding match the bits PUC-Rio gave.
  - Note: The f-string details that ADR-0026 left open are in
    [`specs/language.md`](specs/language.md#formatted-string-literals-adr-0025), with the
    messages for f-string errors: a field may span lines, a method call after `:` needs a name and
    `(` touching it, and so on.
  - Note: PUC-Rio Lua 5.5.1's default build sets `LUA_COMPAT_GLOBAL`, which keeps `global` a name
    outside declarations, so `load("global = 1")` compiles there. The lexer reserves `global`, as
    the manual and `specs/language.md` do.
  - Note: In a release build on this machine (x86-64 Linux, an Intel Core i7-11800H), the lexer
    read inputs of 1, 4, and 16 MB, each one unit repeated: ordinary code, strings of bad escapes,
    f-strings of braces and nested fields, 16 MB of `f"{` opening 5.3 million nested f-strings,
    runs of `]=]`, and f-string colons. Its time grew in proportion to the size, and 16 MB took
    160–440 ms. M1.8's hostile-input test makes such a check part of the tests.
  - Note: The project has no mutation tool, so the tests were checked by hand: with recovery after
    a failed escape going on past the failing byte instead of from it, one test of strings failed,
    and a test of f-strings was added for the same change.
  - Note: 2026-11-24, the owner's choice (ADR-0023): the lexer reads Python's operators instead of
    `..` and `~=`.
  - Note: 2026-11-24, the owner's choice (ADR-0025): the lexer also reads f-strings.
  - Note: 2026-11-24, the owner accepted ADR-0026 (the details of f-strings, locals by default,
    collections, and truth), which sets the `f` prefix and keeps `[[` a long string.
  - Note (from M1.1): `LineMap::new` already rejects a source longer than `MAX_SOURCE_LEN` with
    `Error::SourceTooLong`, so a lexer that builds the line map first needn't check the length
    again. In Lua 5.5.1, `inclinenumber` stops with `chunk has too many lines` when the line
    number reaches `INT_MAX`. `luaL_loadfilex`, in `lauxlib.c`, skips a UTF-8 byte order mark, then
    a first line that starts with `#` up to the first `\n` only, and puts a `\n` in its place. So a
    lone `\r` in that line doesn't end a line for PUC-Rio, though `LineMap` counts it, and how the
    lexer skips the line decides which count Lunite keeps.
  - Depends: M1.1
  - Do:
    - Build the lexer of [`specs/syntax.md`](specs/syntax.md#lexer), with trivia on every token.
    - Add `tests/conformance/lexer.lua`, covering numbers, escapes, and long strings, with its
      recorded output.
  - Accept:
    - Every token form of §3.1 of the manual lexes, apart from `..` and `~=`, and so do `**`, `!=`,
      and the reserved word `is`. Every malformed form gives PUC-Rio's error, such as
      `malformed number near '0x'`.
    - `f"a{x}b"`, `f'{x!r:>8}'`, and `f[[{x}]]` lex as f-strings with their fields, `{{` as a brace,
      and `f "x"` as a name and a string.
  - Verify: `cargo test -p lunite-syntax --locked`

- [x] **M1.3 — syntax: parser events and the lossless tree**
  - Note: Built on 2026-11-25. `crates/syntax/src/event.rs` holds `Event` and `NodeKind`,
    `crates/syntax/src/tree.rs` holds `SyntaxTree`, `SyntaxNode`, `SyntaxToken`, `SyntaxElement`,
    and `Children`, and `crates/syntax/src/ast.rs` holds the `AstNode` trait and the views `Chunk`,
    `Block`, and `ErrorNode`. `SyntaxTree::build` refuses a list of events that makes no tree with
    one of three new `Error` variants, as [`specs/syntax.md`](specs/syntax.md#lossless-tree)
    describes, so every tree it returns gives back its source.
  - Note: 2026-11-25, the owner accepted ADR-0009 (one parser for the compiler and the tools).
  - Note: 2026-11-25, the owner's choice: this task builds the tree first, with only the node kinds
    that frame a source, `Chunk`, `Block`, and `Error`. The parser that emits the events, with its
    markers and its `parse` function, moves to M1.4, and each statement and expression gets its
    node kind and view in M1.4 and M1.5, with its grammar.
  - Note: `Event` has no `Error` variant yet, because nothing reports a syntax error before M1.4.
    Nodes don't link to their parents yet; the first task that needs to walk up the tree adds the
    link.
  - Note: The project has no mutation tool, so the tests were checked by hand: each of 15 edits to
    `tree.rs` and `ast.rs`, such as dropping the check of a token's kind or span, stepping into a
    child node's descendants, or comparing nodes of different trees as equal, failed at least one
    test of `crates/syntax/tests/tree.rs`. The walks in that file stop at a bound, because one such
    edit made the walk of the 100,000-level tree grow quadratically and run out of memory instead
    of failing.
  - Note (from M1.2): ADR-0009 (one parser for the compiler and the tools), which this task builds,
    is still `Proposed`. `Lexed::leading` and `Lexed::trailing` give each token's trivia, and
    `round_trip` in `crates/syntax/tests/lexer.rs` writes a source back out from them.
  - Depends: M1.2
  - Do:
    - Build the event stream and the lossless tree builder, with typed views for each node kind.
  - Accept:
    - Printing the tree gives back the source, byte for byte.
  - Verify: `cargo test -p lunite-syntax --locked`

- [x] **M1.4 — syntax: statements**
  - Note: Built on 2026-11-26. `crates/syntax/src/parser.rs` holds `parse`, with the cursor over
    the tokens, the markers, and the errors; `parser/statement.rs` and `parser/expression.rs`
    hold the grammar, and `parser/error.rs` holds `ParseError` and `ParseErrorKind`. `Event` gains
    `Error(ParseError)`, and `NodeKind` 40 kinds, each with a view in `ast/statement.rs` or
    `ast/expression.rs`, where `Stat` and `Expr` view every statement and every expression, as
    [`specs/syntax.md`](specs/syntax.md#statement-nodes) lists.
  - Note: `crates/syntax/tests/parser.rs` compares 188 broken chunks with the message and line
    that `load` gave on PUC-Rio Lua 5.5.1 on 2026-11-25. Lunite reserves `global`, so the
    `global` cases come from a second build of the same 5.5.1 sources with `LUA_COMPAT_GLOBAL` set
    to 0, made with GCC in a scratch folder; it gave the default build's messages for every other
    case. The project has no mutation tool, so the tests were checked by hand: 14 of 15 edits to
    the parser, such as flipping the line test in `Parser::expect_closing`, which names the opener
    only when it is on another line, or ignoring an attribute written before the names, failed a
    test. The one that didn't, finding the token of the first lexical error with `>=`, led to the
    test of `@"abc`.
  - Note: The parser makes the checks of `lparser.c` that need only the statement and the
    constructs around it, such as `break outside loop`, and leaves to the compiler those that need
    names resolved. Until M1.6, it stops at the first error, and puts the rest of the source in an
    error node, as [`specs/syntax.md`](specs/syntax.md#stopping-at-the-first-error) describes.
  - Note: 2026-11-25, the owner's choice: this task also parses the expressions that statements
    are built from, moved here from M1.5: names, parenthesized expressions, fields, indexes, calls
    with `(...)` or a string, method calls, `nil`, `true`, `false`, numerals, strings, and `...`,
    each with its node kind and view. M1.5 keeps the rest.
  - Note: 2026-11-25, the owner's choice: this task also parses `nonlocal` (ADR-0025), which no
    task had, as `nonlocal Name {',' Name}`, a keyword only at the start of a statement and before
    a name (ADR-0026).
  - Note (from M1.3): 2026-11-25, the owner's choice: this task also builds the parser that emits
    events, moved here from M1.3: its cursor over the tokens, the markers that open and close
    nodes, a way to start a node before a part already read, which an assignment or a call
    statement needs, since its first expression is read before its kind is known, and the public
    `parse` function. It adds a `NodeKind` and a view in `crates/syntax/src/ast.rs` for each
    statement, and `Event::Error` with the first syntax error it reports, whose payload M1.6 makes
    the `Diagnostic`.
  - Note (from M1.3): `SyntaxTree::build(source, &lexed, &events)` builds the lossless tree, and
    refuses events whose `Token`s don't name every lexed token once, in order, by kind and span,
    `Eof` included. The views read children through the crate-private `SyntaxNode::child` and
    `SyntaxNode::child_token`, which return `None` for a missing part. `flat_events` and
    `events_of` in `crates/syntax/tests/tree.rs` make events from tokens and walk a tree back to
    its events.
  - Note (from M1.2): A byte that starts no token is a `TokenKind::Unknown` token, which PUC-Rio's
    parser reports as `unexpected symbol near '@'`, writing a byte that isn't printable as
    `'<\N>'` with `N` in decimal, as `luaX_token2str` does.
  - Depends: M1.3
  - Do:
    - Parse every statement of §3.3 and §9 of the manual, including `global` declarations in every
      form, attributes, `goto` and labels, and named varargs.
  - Accept:
    - Each statement form parses to its node kind, and each nearby error has a test with its message.
  - Verify: `cargo test -p lunite-syntax --locked`

- [x] **M1.5 — syntax: expressions and operator precedence**
  - Note: Built on 2026-11-26. `crates/syntax/src/parser/expression.rs` reads every expression by
    precedence climbing over the table of [`specs/language.md`](specs/language.md#precedence), and
    `NodeKind` gains 14 kinds, each with a view in `ast/expression.rs`, where `TableField`,
    `FStringPart`, and `CompareOp` join them, as
    [`specs/syntax.md`](specs/syntax.md#expression-nodes) lists. Every comparison is a
    `CompareExpr`, chained or not. `ParseErrorKind` gains `LuaConcatenation`, `LuaNotEqual`, and
    `LuaBitwiseXor`, whose messages, such as `'..' is not an operator: use '+' to join strings`,
    [`specs/language.md`](specs/language.md#operators-adr-0023) records.
  - Note: An `if` after the last value of an assignment, of a `local` or `global` declaration, or
    after `until`'s condition starts an `if` statement unless `else` follows its condition. The
    parser moves the events of the `if` and the condition aside, in `Parser::pending_if`, until
    the statement is finished, so no token is read twice. Anywhere else, the `if` starts a
    conditional expression, and a missing `else` is `'else' expected`.
  - Note: The spec's grammar settles a table field that starts with `[`: it is a key only when one
    expression, `]`, and `=` follow, and otherwise the brackets are a list, so `{[1, 2]}` holds a
    list. Five broken fields therefore get messages other than PUC-Rio's, which
    [`specs/language.md`](specs/language.md#lists-tuples-and-sets-adr-0025) lists.
  - Note: `crates/syntax/tests/expression.rs` compares 48 broken chunks of Lua's syntax with the
    message and line that `load` gave on PUC-Rio Lua 5.5.1 on 2026-11-26, from the build in
    `~/.local/share/lua/src/lua-5.5.1` that M1.2 checked. Its precedence property test checks
    3,000 generated expressions against the grouping the grammar gives and against a precedence
    climber written in the test. The project has no mutation tool, so the tests were checked by
    hand: each of 20 edits to the parser and the views, such as making `**` group from left to
    right or letting an expression list go on past a pending `if`, failed a test, once
    `{[a, b] * 2}` was added for the one that didn't.
  - Note: 2026-11-24, the owner's choice (ADR-0023): expressions follow Python's operators and
    precedence, with chained comparisons, conditional expressions, `in`, and `is`.
  - Note: 2026-11-24, the owner accepted ADR-0024 (the details Python's operators and 0-based
    indexes leave open), which makes `is` a reserved word.
  - Note (from M1.4): `Parser::expr`, in `crates/syntax/src/parser/expression.rs`, is the stand-in
    to replace with the full grammar, and `simple_expr` reads its atoms. `Parser::precede` starts
    a node around a completed one, in constant time. Until this task, `{`, `function`, unary
    operators, and f-strings are an `unexpected symbol`, and `Args` holds no table constructor.
    `f'a'` touching its string is an f-string, so the tests of calls with a string use `g`.
  - Note (from M1.4): 2026-11-25, the owner's choice: M1.4 parses the expressions that statements
    are built from, moved there from this task: names, parenthesized expressions, fields, indexes,
    calls with `(...)` or a string, method calls, `nil`, `true`, `false`, numerals, strings, and
    `...`. This task keeps operators and precedence, table constructors and calls with one,
    function expressions, lists, tuples, f-strings, and conditional expressions.
  - Note (from M1.3): 2026-11-25, the owner's choice: this task adds a `NodeKind` and a view in
    `crates/syntax/src/ast.rs` for each expression, with its grammar, and wraps a left operand with
    the parser's way, from M1.4, to start a node before a part already read.
  - Note (from M1.2): The lexer reads `..` as `TokenKind::DotDot` and `~=` as
    `TokenKind::TildeEqual`, so the parser can name their replacements. A field's `=` is an
    ordinary `Equal` token at the field's top level, before a conversion, a spec, or its end. A
    spec comes as `FStringSpec` and `FStringText` tokens, and the fields inside it as fields.
  - Depends: M1.3
  - Do:
    - Parse expressions with the precedence, grouping, and grammar of
      [`specs/language.md`](specs/language.md#precedence), including chained comparisons,
      conditional expressions, `in`, `not in`, `is`, and `is not`, plus table constructors,
      function definitions, calls, and method calls.
    - Report `..`, `~=`, and binary `~` with messages that name their replacements, and record the
      messages in the language spec.
    - Add the precedence property test of [`specs/language.md`](specs/language.md#tests).
    - Parse list and tuple literals and f-string fields, as
      [`specs/language.md`](specs/language.md#lists-tuples-and-sets-adr-0025) and
      [`specs/language.md`](specs/language.md#formatted-string-literals-adr-0025) describe
      (ADR-0025).
  - Accept:
    - `2 ** -3 ** 2`, `-x ** 2`, `not a == b`, `a < b < c`, `1 + 2 << 3`, and
      `x if a else y if b else z` group as the precedence table says.
    - `x = f if c then g() end` parses as an assignment followed by an `if` statement.
    - `(x)` parses as a parenthesized expression, `(x,)` and `()` as tuples, `[ [1], [] ]` as a list
      of lists, and `f"{p:length()}"` as a method call where `f"{x:>8}"` has a spec.
  - Verify: `cargo test -p lunite-syntax --locked`

- [x] **M1.6 — syntax: error recovery and the diagnostic type**
  - Note: Built on 2026-11-26. `crates/syntax/src/diagnostic.rs` holds `Diagnostic`, `Code`, `Tool`,
    `Severity`, `Label`, `Fix`, and `Edit`, as
    [`specs/diagnostics.md`](specs/diagnostics.md#the-diagnostic) describes, and
    `crates/syntax/src/source_error.rs` holds `SourceError`, `source_errors`, `diagnostics`, and the
    `diagnostic` methods of `LexError` and `ParseError`. The parser goes on after each error as
    [`specs/syntax.md`](specs/syntax.md#recovery) describes: it skips to the next token that can
    start or end a statement, or close what is open, unwinds what it had started, and goes on at a
    block's statements or at the token it next asks for.
  - Note: 2026-11-26, the owner's choice: `Event::Error` keeps the `ParseError`, which the
    `Diagnostic` doesn't replace, because `load` needs PUC-Rio's message as bytes and its line,
    which a `Diagnostic`'s `String` and span can't give exactly. `source_errors` puts the lexical
    and syntax errors in the order PUC-Rio meets them, so its first is the one `load` reports.
  - Note: 2026-11-26, the owner's choice: each kind of lexical and syntax error has a `P` code of
    its own, `P0001` to `P0027`, which the registry in `specs/diagnostics.md` lists and a unit test
    in `source_error.rs` compares with the codes. The diagnostics of Lua's `~=` and binary `~` carry
    a fix that writes `!=` or `^`; the one for `..` has none, because `+` binds more tightly than
    `..` did and joins only strings.
  - Note: `tests/conformance/syntax_errors.lua` loads 43 broken chunks, each a long string, and its
    twin is the same script. `cargo xtask record`, with `LUNITE_PUC_LUA` set to the `lua` built
    in `~/.local/share/lua/src/lua-5.5.1`, saved the twin's output, 43 lines, and a second run
    reported it `unchanged`. Until the conformance runner (M2.18), `crates/syntax/tests/recovery.rs`
    takes each chunk from the script and checks that the first of `source_errors` is the recorded
    line.
  - Note: Every message test of M1.2, M1.4, and M1.5 still passes with recovery. Their helper
    `first_error`, in `tests/parser.rs` and `tests/expression.rs`, now takes the first of
    `source_errors` instead of asserting that the parser reports at most one error. The tests of
    the tree after an error, `puts_the_tokens_it_skips_after_an_error_in_an_error_node_and_goes_on`
    and `puts_the_tokens_it_skips_after_an_error_where_the_parser_recovers`, now expect the trees
    recovery makes, and the property test of invariant 10 checks the new invariant; a run of
    300,000 cases of it passed. The project has no mutation tool, so the tests were checked by hand:
    each of 24 edits to recovery and to `source_errors`, such as letting a name at the start of a
    line stop the skipping inside brackets or putting a syntax error before a lexical error at the
    same token, failed a test or made one hang, once tests were added for the two that didn't:
    letting a `,` stop the skipping in a block, and not adding the token at the stop after a failed
    `expect`.
  - Note: Recovery is a heuristic. When a missing token, such as the `(` of `local function f`,
    leaves a block to read, the statements after it become that block, and a missing `end` is a
    second error. The same rule keeps the block of an `if` that lacks only its `then` whole, when
    the `end` follows.
  - Note (from M1.5): `Parser::error_with`, in `crates/syntax/src/parser.rs`, is the one place a
    syntax error is reported. When the parser stops inside the condition of an `if` after a value,
    as in `x = f if @`, the condition's events and the error node move into the `if` statement
    that the `if` starts, so recovery decides where such an error belongs. Lua's `..`, `~=`, and
    binary `~` are errors with no `near`, a span on the operator, and a fix that a `Diagnostic`
    could offer: the operator to write instead.
  - Note (from M1.4): `Event::Error` carries a `ParseError`, with PUC-Rio's message, line, and
    `near` text, which the `Diagnostic` replaces. The parser stops at its first error in
    `Parser::skip_rest`, which recovery replaces, and reports no syntax error at or past the token
    of the first lexical error, so only the first error of a source matches PUC-Rio's.
  - Note (from M1.2): Each `LexError` has the line PUC-Rio's message names and `message()`, the
    bytes after the chunk name and the line. Only a source's first error is the one PUC-Rio
    reports. `Lexed::lines` is the line map to use, because a file's skipped first line changes
    the count.
  - Depends: M1.4, M1.5
  - Do:
    - Build the `Diagnostic` type of [`specs/diagnostics.md`](specs/diagnostics.md#the-diagnostic),
      and recovery as [`specs/syntax.md`](specs/syntax.md#parser-and-events) describes.
    - Add `tests/conformance/syntax_errors.lua`, which loads chunks that are broken alike in
      Lunite and Lua 5.5 and prints each message.
  - Accept:
    - A file with three separate errors gets three diagnostics, and the statements between them
      still appear in the tree.
    - `load`'s message for each broken chunk matches PUC-Rio's.
  - Verify: `cargo test -p lunite-syntax --locked`

- [x] **M1.7 — syntax: compact tree for the compiler**
  - Note: Built on 2026-11-26. `crates/syntax/src/compact.rs` holds `CompactTree` and the types of
    the statements, expressions, and parts it holds, and `crates/syntax/src/compact/build.rs`
    builds it from the events with a stack, never recursing, as
    [`specs/syntax.md`](specs/syntax.md#compact-tree) describes. `string_value` and
    `fstring_text_value` in `crates/syntax/src/lexer.rs` give the value of a string and of an
    f-string's text, and `string_as_read` now writes a string's delimiters around `string_value`, so
    the parser's tests of `near` text, recorded from PUC-Rio Lua 5.5.1, check the values too.
    `build` returns `Error::SourceHasErrors` for a source with an error and `Error::MalformedNode`
    for a node without the parts of its kind.
  - Note: 2026-11-26, the owner's choices: each statement, expression, target, function body,
    call's arguments, and operator keeps its span, and the tree keeps the line map, rather than one
    line for each node, because PUC-Rio takes a call's line from its `(` and an operator's from the
    operator; names and literals are values, rather than spans the compiler decodes; and the
    tree's enums are exhaustive, though `rust.md` asks for `#[non_exhaustive]` on enums that may
    grow, so the compiler can match them with no `_` arm that no test reaches.
  - Note: `crates/syntax/tests/compact.rs` writes the shape of each tree twice, from the compact
    tree and from the lossless tree's views, and compares them for 2,000 generated programs, every
    conformance script, and 65 forms of the statements and expressions. `generate_program` moved
    from `tests/parser.rs` to `tests/program/mod.rs`, which both tests use. The project has no
    mutation tool, so the tests were checked by hand: each of 18 edits to the builder and to the
    reading of literals, such as swapping a `for`'s start and stop or giving a comparison's `not in`
    the span of `not` alone, failed a test, once a test was added for the one that didn't: a comma
    after the last value of a list that refuses one.
  - Note (from M1.6): The parser goes on after each error, so an `Error` node can be anywhere a node
    can, including as an operand: a token the lexer couldn't read, such as `0x`, is an `Error` node
    in an expression's place. The compact tree is built only when `source_errors` gives nothing, so
    its builder never meets one.
  - Note (from M1.5): The events stay in source order when a pending `if` moves, so a builder
    that reads them in order meets each `if` statement after the statement before it. Every
    comparison is a `CompareExpr`, with `not in` and `is not` as two tokens each, and a positional
    table field is a node that holds its value, as
    [`specs/syntax.md`](specs/syntax.md#expression-nodes) lists.
  - Note (from M1.2): `numeral_value` gives a numeral's value. The lexer checks strings but keeps
    no value: `read_escape` in `crates/syntax/src/lexer/escape.rs` gives the bytes of one escape,
    as PUC-Rio's `read_string` saves them, and a long string's value turns each line break, `\r\n`
    and `\n\r` included, into `\n`, as `read_long_string` does. A short f-string's text has the
    same escapes, and in text, not specs, `{{` and `}}` stand for one brace each.
  - Depends: M1.6
  - Do:
    - Build the compact tree from the same events, as [`specs/syntax.md`](specs/syntax.md#compact-tree)
      describes.
  - Accept:
    - For generated valid programs, the compact tree matches the lossless tree's structure.
  - Verify: `cargo test -p lunite-syntax --locked`

- [x] **M1.8 — syntax: size and nesting limits**
  - Note: Built on 2026-11-26. `crates/syntax/src/limits.rs` holds `Limits`, whose `source_len` is
    16 MB by default and `MAX_SOURCE_LEN` under `Limits::trusted()`, and `MAX_DEPTH`, 197.
    `lex(source, id, origin, &limits)` refuses a longer source before it reads a byte, with
    `Error::SourceTooLong { len, limit }`, and the parser counts levels where `lparser.c` calls
    `enterlevel`, plus one for each conditional's `else` value, and stops one level past the limit
    with `ParseErrorKind::NestingTooDeep`, `C stack overflow`, code `P0028`, as
    [`specs/syntax.md`](specs/syntax.md#limits) describes.
  - Note: 2026-11-26, the owner's choices, which ADR-0041 records: the limit is 197 levels
    everywhere, the count for `load` from a script's main chunk, with no host setting, though
    PUC-Rio allows 198 for a file `lua` runs and one fewer for each C call around `load`; the
    source limit reaches the lexer as a `Limits` argument of `lex`; the lexer gives neither `chunk
    has too many lines` nor `lexical element too long`, an intended difference for sources of
    gigabytes; and the 16 MB criterion is checked on inputs of few tokens, with M1.11 added for the
    memory that dense code takes.
  - Note: `load` on PUC-Rio Lua 5.5.1, from a script's main chunk, accepted 197 levels in all for
    each of 19 constructs, which `crates/syntax/tests/hostile_syntax.rs` lists with their counts,
    such as 195 parentheses after `return` and 97 nested function expressions. 16 MB of dense code
    lexes and parses in 10 s in a debug build, in proportion to its size (0.55 s per MB), and peaks
    at 4.6 GB, which M1.11 addresses. At the limit, a debug build needs at most 208 KB of stack,
    for tuples, after `sub_expr` was kept to one stack frame for each level.
  - Note: 2026-12-01, found in M2.8: a conditional expression whose condition is in parentheses,
    `x = y if (y if ( ... ) else z) else z`, which no test nested, needed 252 KB of stack one level
    past the limit in a debug build, so a caller's own frames could overflow a 256 KB thread. The
    expression parser's functions on the path of the deepest nesting now keep what they don't do
    on every level in functions of their own, which took that shape to 145 KB and the most any
    construct needs to 170 KB, for local functions, as
    [`specs/syntax.md`](specs/syntax.md#limits) records. `hostile_syntax.rs` nests the
    shape too, and runs every construct on a 192 KB thread as well as a 256 KB one.
  - Note: Every test that calls `lex` now passes `&Limits::default()`, and each test of
    `Error::SourceTooLong` expects its `limit` too. The two tests that build a source of 4 GB read
    it as a file whose `#` line is all of it: when a mutation removed the lexer's cap on the limit,
    the old form lexed 4 GB of zero bytes and the system killed the tests for lack of memory. The
    project has no mutation tool, so the tests were checked by hand: each of 11 edits to the limits,
    such as allowing level 198, not counting assignment targets, reporting each try past the
    limit, or making recovery look back over every token, failed a test, apart from one that made a
    redundant check always pass, which was then removed. The last, a quadratic step, made the
    timing test run for hours, so the test now gives the large input a deadline and fails at it.
  - Note: 2026-12-01, the owner's choice: the timing test now parses the 16 MB input once, with a
    deadline of 64 times the 1 MB input's shortest time, as its comment said. The deadline had
    covered two runs, so each got about 32 times. Under `cargo xtask coverage`, one run takes
    17–19 times as long and two took 35–39 times, so load from other work that began after the
    1 MB runs could fail the test. It did once: the 1 MB runs of the `x = = 1` lines took their
    usual 0.75 s, and the two 16 MB runs more than 48 s, against about 25 s on an idle machine.
    With 16 memory-copy processes started 4 s into the test, the old code failed, and the new code
    passed with the 16 MB run at 48 times. The test now takes about 50 s in a debug build, down
    from 85 s.
  - Note (from M1.7): `CompactTree::build` reads the events with a stack of the nodes that are
    open, so it needs no limit of its own, and builds and drops 100,000 nested parentheses in
    `crates/syntax/tests/compact.rs`. The hostile-input tests can build each valid input's compact
    tree as well as its lossless tree.
  - Note (from M1.6): After an error, the parser unwinds through every level it is in, and goes on
    at the next block's statements, so the error for one level past the limit can recover like any
    other: its tokens up to the next stop go in an `Error` node. Recovery calls
    `Parser::starts_line` for each token it skips that may stop it, a binary search in the line map
    each time, so the hostile-input test of time should include a source of many errors, such as
    16 MB of `x = = 1` lines.
  - Note (from M1.5): The parser also calls itself for each unary operator, the right operand of
    each binary operator, each `**` in a chain, each conditional expression's `else` value, and each
    nested table, list, tuple, function, f-string, and field, so a chain of 100,000 `**`, `-`, or
    conditionals can overflow the stack. A chain of an operator that groups from left to right is a
    loop, and `crates/syntax/tests/expression.rs` parses 100,000 `+` and 100,000 `<`. PUC-Rio's
    `subexpr` counts a level for each of its calls, with `enterlevel`, so matching its limit for
    Lua's own syntax means counting where it does.
  - Note (from M1.4): The parser calls itself once for each level of a nested block, function
    body, parenthesized expression, index, or argument list, with no limit yet, so deep nesting can
    overflow the stack. A chain of fields, indexes, and calls is a loop, and 100,000 of them parse
    in `crates/syntax/tests/parser.rs`.
  - Note (from M1.2): The lexer doesn't reproduce `chunk has too many lines`, which PUC-Rio gives at
    line 2^31 − 1, or `lexical element too long`, about 2.9 GB into one token on a 32-bit target.
    No test can build such a source, and the 16 MB source limit rules both out, but
    `Options::trusted()` sets no source limit, so this task decides how to handle them.
  - Depends: M1.6
  - Do:
    - Enforce the source size and nesting limits of [`specs/sandbox.md`](specs/sandbox.md#limits),
      with hostile-input tests in `crates/syntax/tests/hostile_syntax.rs`.
  - Accept:
    - Nesting at PUC-Rio Lua 5.5.1's limit parses, and one level more stops with PUC-Rio's message,
      both recorded in the syntax spec.
    - A 16 MB file parses in time proportional to its size.
  - Verify: `cargo test -p lunite-syntax --test hostile_syntax --locked`

- [x] **M1.9 — fuzz: lexer and parser targets**
  - Note: Built on 2026-11-28. `generate_program` moved from `crates/syntax/tests/program/mod.rs`
    to `crates/testkit/src/program.rs`, unchanged apart from its docs, and `Source::from_seed` makes
    a source outside a property test, with the choices that the property test's case of the same
    seed gets. A target in `TARGETS` may now name a generator, and the `lexer` and `parser` targets
    name `generate_program`. Each run of such a target makes its input, from the run's seed, in one
    of three ways, each about a third of the time, in `fuzz/src/generate.rs`: a generated program,
    a generated program with one to eight edits, or a mutated corpus input. The fixtures name no
    generator, and `mutate` draws its choices in the same order as before, so their inputs, and the
    runs their tests expect, such as run 676 for `fixture-panic`, are unchanged.
  - Note: The targets are in `fuzz/src/syntax.rs`, and both read each input under
    `Limits::default()`. `lexer` lexes it as a string and as a file, and checks that the spans of
    its tokens and trivia cover it in order with no gap and no overlap, that the last token is
    `Eof` at its end, and that each lexical error lies within it. `parser` lexes it as a string,
    and checks that the lossless tree gives it back, that each diagnostic and each edit of its fixes
    lies within it, and that `CompactTree::build` succeeds exactly when it has no diagnostic. No
    diagnostic has a label yet, so the target checks no label's span. Every check goes through one
    function, `check`, which panics with its message, so the targets hold no branch that only a bug
    takes, and coverage stays at 100%. `fuzz/corpus/parser/` holds five constructs nested at the
    limit, from `crates/syntax/tests/hostile_syntax.rs`: parentheses, `do` blocks, functions,
    f-strings, and conditionals, each of which gives `C stack overflow` with one level more, and
    `fuzz/corpus/lexer/tokens.lua` holds each kind of token and trivia.
  - Note: On 2026-11-28, on this machine (x86-64 Linux, an Intel Core i7-11800H), in Cargo's dev
    profile, `cargo xtask fuzz lexer --seed 0 --runs 1000000` found no failure in 9 min 43 s,
    about 0.58 ms a run, and `cargo xtask fuzz parser --seed 0 --runs 1000000` found none in
    14 min 48 s and again, on the final build, in 20 min 46 s, about 0.89–1.25 ms a run; none of
    the three saved an input. The second parser campaign ran the same inputs but used 19 min 19 s
    of processor time to the first's 14 min 33 s, so the difference is the machine's, not the
    work's. A million runs need no optimized profile, then, which settles the question that M0.4,
    which built the fuzzer, left open. In CI's 60 s, these rates give about 48,000–67,000 parser
    runs and 100,000 lexer runs. Before the corpus was added, 10,000 parser runs took 2.7 s, about
    0.27 ms a run: the corpus's inputs, nested at the limit and spliced into each other, make runs
    longer.
  - Note: Six tests changed with the new targets, each to expect the new behavior, and none was
    loosened. `lists_no_target_while_only_the_fixtures_exist` in `fuzz/tests/fuzzer.rs` is now
    `lists_the_lexer_and_parser_targets_and_leaves_out_the_fixtures`, and expects `lexer` and
    `parser`; the usage test there expects the two targets' lines; and four tests that used
    `parser` as the name of no target now use `no-such-target`: `rejects_what_it_does_not_know` in
    `fuzz/src/cli.rs`, `fails_when_a_folder_is_named_after_no_target` in `fuzz/src/folder.rs`,
    `fails_when_the_saved_inputs_cannot_be_read` in `fuzz/src/replay.rs`, and
    `fails_when_a_folder_of_saved_inputs_is_named_after_no_target` in `fuzz/tests/fuzzer.rs`.
  - Note (from M1.8): `lex` takes `&Limits`, and `Limits::default()` refuses inputs past 16 MB.
    The parser stops at 197 levels of nesting, so no input can overflow its stack, and the targets
    can grow inputs from the deeply nested constructs of `crates/syntax/tests/hostile_syntax.rs`.
  - Note (from M1.7): `generate_program` moved to `crates/syntax/tests/program/mod.rs`, which the
    tests in `tests/parser.rs` and `tests/compact.rs` share. The `parser` target can also build the
    compact tree of each input that `source_errors` finds no error in, which must succeed.
  - Note (from M1.6): The parser goes on after each error, so a loop in recovery is a hang the
    `parser` target must catch. `makes_a_tree_of_every_generated_source_that_gives_it_back` in
    `crates/syntax/tests/parser.rs` checks 5,000 generated sources, and a run of 300,000 on
    2026-11-26 found no failure. The target can also call `source_errors` and `diagnostics`, which
    read the events.
  - Note (from M1.5): `generate_program` in `crates/syntax/tests/program/mod.rs` writes every expression
    too, with each operator's operands simple or in parentheses, so every program it writes is
    valid. `generate_expression` in `crates/syntax/tests/expression.rs` writes expressions from the
    precedence grammar, with the grouping of each.
  - Note (from M1.4): `generate_program` in `crates/syntax/tests/program/mod.rs` writes valid programs
    of the statements and the expressions M1.4 reads. Its loops go on only for a choice of 1:
    while shrinking, the runner gives 0 once a case's choices run out, so a loop that went on for
    0 never ended.
  - Note (from M0.2): A generator in `lunite-testkit` is a function of `&mut Source` that makes
    each choice with `Source::below`. The program generator shrinks well if a choice of 0 gives the
    simplest program, for example when alternative 0 of each grammar rule is its shortest. Only the
    property runner can make a `Source` today, so the fuzzer needs a way to make one as well.
  - Note (from M0.4): A target is an entry in `TARGETS` in `fuzz/src/target.rs`, with
    `replays_as: Kind::Passed`, and its corpus goes in `fuzz/corpus/<target>/`. The fuzzer makes
    each run's input only by mutation, in `fuzz/src/campaign.rs`, which is where generation from
    the run's seed joins it. The fuzzer runs in Cargo's dev profile, which keeps overflow checks but
    doesn't optimize; whether a million parser runs need a profile that does both is open.
  - Note (from M1.2): `lex` is public, so the `lexer` target can call it on each input with both
    `Origin` values. `gives_back_every_generated_source_from_its_tokens_and_trivia` in
    `crates/syntax/tests/lexer.rs` checks the round trip on bytes drawn from an alphabet of the
    bytes that start or end tokens.
  - Note (from M0.6): CI's Fuzz job runs `cargo xtask fuzz <target> --seed 0 --seconds 60` on each
    target that `cargo xtask fuzz --list` prints, so the `lexer` and `parser` targets join it with no
    change to `.github/workflows/ci.yml`. The test `lists_no_target_while_only_the_fixtures_exist`
    in `fuzz/tests/fuzzer.rs` expects `--list` to print nothing, so this task changes it to expect
    the two names.
  - Depends: M0.4, M1.7
  - Do:
    - Add the Lunite program generator to `lunite-testkit`, and the `lexer` and `parser`
      targets, which check the round trip and that nothing panics.
  - Accept:
    - One million runs of each target from seed 0 find no crash, and every input they ever crashed on
      is saved.
  - Verify: `cargo xtask fuzz parser --seed 0 --runs 1000000` (expect no new saved input)

- [x] **M1.10 — cli: `lunite parse`**
  - Note: Built on 2026-11-29. The binary is `lunite`, with `doc = false` on its `[[bin]]`
    target, as the note from M0.1 says. `crates/cli/src/main.rs` holds the entry point, `Status`,
    the exit statuses of [`specs/cli.md`](specs/cli.md#exit-status), and `Report`, a command's
    status and the text it writes to standard error; `args.rs` holds the argument parser and the
    help text; `parse.rs` the command; `text.rs` the text format of diagnostics; and `tree.rs` the
    tree printer.
  - Note: Conventions chosen, none of which changes a public API or a file format: the tree goes to
    standard output and the diagnostics and errors to standard error, as `rustc` and `luac` write
    them; `parse` reads under `Limits::default()`, so a file over 16 MB exits with 2, and reads at
    most one byte past the limit; `lunite` with no arguments is a usage error until M3.24; and
    output that can't be written, such as to a closed pipe, exits with 2, which the exit-status
    table of [`specs/cli.md`](specs/cli.md#exit-status) now lists. The test that expected the
    empty binary to exit with 0 and print nothing now expects the usage error, with status 2.
  - Note: The text format, in
    [`specs/diagnostics.md`](specs/diagnostics.md#the-text-format), shows at most 100 bytes of a
    source line and escapes each control and invisible character, so a hostile file can't make the
    output long or move the terminal's cursor. It shows no labels, notes, or fixes yet, because no
    `P` diagnostic has a label or a note.
  - Note: `cargo test -p lunite-cli --locked` runs 46 unit tests and 23 end-to-end tests: 10 of
    the command line in `tests/cli.rs`, with the property test of 256 argument lists; 7 of `parse`
    in `tests/parse.rs`, with one that parses every conformance script with status 0; and 6 of
    hostile files in `tests/hostile_parse.rs`.
  - Note (from M1.8): `lex` takes the `Limits` to read a file under: `Limits::default()` refuses a
    file over 16 MB with `Error::SourceTooLong`, and `Limits::trusted()` reads any file up to
    `MAX_SOURCE_LEN`. A file nested too deep gets `P0028`, `C stack overflow`.
  - Note (from M1.6): `diagnostics(&lexed, &events)` gives every lexical and syntax error of a file
    as a `Diagnostic`, in the order PUC-Rio meets them, with a `Code` that displays as `P0013`, the
    message, and the span, which `LineMap::line_col` turns into a line and a column.
  - Note (from M0.1): Naming the binary `lunite` makes `cargo doc --workspace` warn of an output
    filename collision with the `lunite` library
    ([Cargo issue 6313](https://github.com/rust-lang/cargo/issues/6313)). Setting `doc = false` on
    the `[[bin]]` target in `crates/cli/Cargo.toml` removes the warning, as a scratch workspace
    showed on 2026-11-24 with Cargo 1.100.0.
  - Depends: M1.6
  - Do:
    - Build the `lunite` binary's argument parser and the `parse` command of
      [`specs/cli.md`](specs/cli.md#commands).
  - Accept:
    - A valid file exits with 0, a broken one prints its diagnostics and exits with 1, and a missing
      file exits with 2.
  - Verify: `cargo test -p lunite-cli --locked`

- [x] **M1.11 — syntax: the memory of reading a large source**
  - Note: added on 2026-11-26, the owner's choice, when M1.8 measured that lexing and parsing
    16 MB of `x = f(a, "s") + t.k[1] * 2` lines peaks at 4.6 GB in a debug build: 10.5 million
    tokens of 32 bytes, 31.7 million events of 64 bytes each, because an `Event` holds a whole
    `ParseError`, and the lossless tree. Its time grows in proportion to its size, so only its
    memory is at fault. A `load` of 16 MB, the default source limit, can so allocate far more than
    the default memory limit of 256 MB, which doesn't count it.
  - Note: 2026-11-29, the owner's choices, which ADR-0042 records: reading a source into a compact
    tree takes at most 176 bytes of heap at its peak for each byte of source, measured on the
    x86-64 Linux development machine; a state's memory limit counts that memory by fixed charges,
    as ADR-0021 counts the heap; and M3.4, a task of its own, builds the charges, so this task
    cuts the memory and records the budget. The owner chose 160 bytes per byte first, then 176
    once `f{}` repeated still read at 165 after the cuts, rather than change `Event` further.
  - Note: Built on 2026-11-29. A scratch program that counts every allocation measured 16 MB of
    each input in a release build on the development machine: each reads into a compact tree
    within 165 bytes per byte (`f{}` repeated), where it took up to 880 (`f(a)` repeated); dense
    code takes 84, where it took 353, and nesting at the limit 92, where it took 438.
    [`specs/syntax.md`](specs/syntax.md#the-memory-of-reading-a-source) lists the measurements.
  - Note: The cuts: an `Event::Error` holds a `Box<ParseError>`, so an event takes 16 bytes, not 64.
    The parser keeps each of its own events in one word, with its kind in two bits and its errors
    in a list beside them, and a node's parent as an `Option<NonZeroUsize>`, so a node takes 16
    bytes, not 24. The parser gives back both lists' spare room before it copies the events. The
    lexer gives back its lists' spare room, and a token keeps its trivia in three offsets, 28
    bytes, not 32. The compact tree's builder counts the events first, to reserve its statements,
    expressions, fields, targets, and items at the length they fill, and grows its other lists by
    a quarter, not by doubling. It keeps a block's statements apart from its items, drops the
    expressions of a call statement and of an assignment's targets, and keeps each item in 24
    bytes, not 40.
  - Note: `crates/syntax/tests/hostile_syntax.rs` now times 1 MB and 16 MB of each of its seven
    kinds, which took 17–19 times as long for 16 times the input, about 85 s in all in a debug
    build. A test can't measure the heap, because a counting allocator needs `unsafe`, so unit
    tests check the sizes the budget rests on, on 64-bit targets: 8 bytes for the parser's own
    event, 16 for its node and for an `Event`, 28 for a `Token`, and 24 for the builder's item. They
    also check that the builder reserves exactly what it fills. The budget leaves out the lossless
    tree, with which 16 MB of dense code takes 119 bytes per byte, and `f{}` repeated 237.
  - Depends: M1.8
  - Decide first: how much memory reading a source may take for each of its bytes, and how a
    state's memory limit counts that memory ([`specs/sandbox.md`](specs/sandbox.md#limits)).
  - Do:
    - Measure the memory that lexing, parsing, and building each tree take for 16 MB of dense code,
      and cut it to the budget, for example by keeping a parse error out of line in `Event::Error`
      and in the parser's own events, and by building the compact tree without keeping every event.
    - Record the measurements and the budget in [`specs/syntax.md`](specs/syntax.md#limits).
  - Accept:
    - Reading 16 MB of dense code into a compact tree peaks within the budget, measured on the
      x86-64 Linux development machine.
    - `crates/syntax/tests/hostile_syntax.rs` parses 16 MB of each kind of input it times.
  - Verify: `cargo test -p lunite-syntax --test hostile_syntax --locked`

**Exit criteria (M1):** `lunite parse` handles every Lunite script in `tests/conformance/`,
reports errors in PUC-Rio's words wherever the syntax is Lua's, and the fuzz targets run clean.

---

## M2 — Run Lunite scripts in the interpreter

**Goal:** `lunite run` runs scripts that use the core language and the base library, printing
what PUC-Rio Lua 5.5.1 prints for their Lua 5.5 twins, with memory freed by reference counting.

- [x] **M2.1 — bytecode: instructions and prototypes**
  - Note: 2026-11-30, the owner accepted ADR-0010 (Lunite's own register bytecode, with every
    precompiled chunk verified), and chose to leave the `ARITY` opcode to M8.5 and the class opcodes
    to the task on classes, because ADR-0008 (strict mode) and ADR-0007 (classes) are still
    proposed. So `Prototype` leaves out `optional_params` and `strict_arity` until M8.5.
  - Note: Built on 2026-11-30, with 93 opcodes in the bytes 0 to 92, which
    [`specs/bytecode.md`](specs/bytecode.md#instructions) lists with their forms, operands, and
    effects. Bytes 93 to 127 are free, and 128 to 255 are kept for the specialized forms of
    ADR-0031. `Instruction::decode` accepts only the one word that each instruction encodes to,
    with every unused operand at 0 and each flag 0 or 1. Unlike PUC-Rio Lua 5.5.1's set, it has no
    `CONCAT`, `MMBIN`, `VARARGPREP`, or `GETVARG`; its `SELF` loads the running closure, and
    PUC-Rio's `SELF` is `METHOD`; and it adds opcodes for function-wide locals, `in`, `is`, unary
    `+`, lists and tuples, f-strings, and a named `...`.
  - Note: `crates/bytecode/tests/spec.rs` reads the spec's opcode tables, and fails when a row's
    byte, name, form, or operands drift from the code.
  - Note: 2026-12-01, the owner's choice: `FORPREP`, `FORLOOP`, `TFORPREP`, `TFORCALL`, and
    `TFORLOOP` take PUC-Rio Lua 5.5.1's registers, with one register of loop state fewer than the
    Lua 5.4 layout they had at first, so the loops that M2.8 compiles keep the registers that
    `luac -l` shows. Their bytes, forms, and operands are unchanged.
  - Depends: M0.1
  - Do:
    - Define the instruction words and `Prototype` of [`specs/bytecode.md`](specs/bytecode.md), and
      record the full opcode list in that spec.
  - Accept:
    - Every opcode encodes and decodes to itself, and the spec lists every opcode with its operands.
  - Verify: `cargo test -p lunite-bytecode --locked`

- [x] **M2.2 — vm: heap of counted slots and generational handles**
  - Note: 2026-11-24, the owner's choice (ADR-0021): bytes count by fixed charges set in the memory
    spec, so they are the same on every target.
  - Note: 2026-11-30, the owner accepted ADR-0011 (the heap is safe Rust, with generational
    handles).
  - Note: Built on 2026-11-30 as `Arena`, `Handle`, `Object`, `Arenas`, `Meter`, and `Error` in
    `lunite-vm`. No kind of object exists before M2.3, so the heap is generic over the kind, and
    its tests use kinds of their own; each kind's task sets its charge. An object whose count
    reaches 0 joins its arena's dying list, linked through the slots, and `Arenas::release` frees
    from those lists, so freeing allocates nothing. A slot is retired at generation `u32::MAX`.
    Buffers grow to twice their capacity, at least 4, reserved exactly with `try_reserve_exact`.
  - Note: Invariant 1 of the memory spec is checked by counting the objects an arena drops: a test
    allocator would need `unsafe`, which `lunite-vm` forbids. The tests in
    `crates/vm/tests/heap.rs`, two of them on chains of 10,000,000 links, take 2.5–5 s in a debug
    build on the x86-64 Linux development machine.
  - Depends: M0.1
  - Do:
    - Build the arenas, slots, handles, counting, and freeing work list of
      [`specs/memory.md`](specs/memory.md).
    - Count bytes by the fixed charges of
      [`specs/memory.md`](specs/memory.md#memory-accounting), with each buffer sized by Lunite's
      own growth rules, and record the charges this task sets there (ADR-0021).
  - Accept:
    - A stale handle returns the internal error.
    - Dropping a 10,000,000-node list doesn't overflow the stack.
    - A dropped heap has freed every byte.
    - Each charge is no smaller than `size_of` of the type it stands for, and a fixed sequence of
      allocations counts exactly the bytes its charges add up to.
  - Verify: `cargo test -p lunite-vm --locked`

- [x] **M2.3 — vm: values, strings, and interning**
  - Note (from M2.2): The heap is generic: implement `Arenas` for the state's set of arenas, with
    `Value` as its `Ref`, and take from the arenas in a fixed order in `free_dying`. Record the
    string charge in [`specs/memory.md`](specs/memory.md#charges-and-growth), the first kind's, and
    charge each string's bytes to the `Meter`.
  - Note: 2026-11-30, the owner chose SipHash-1-3 of Lunite's own for the string hash, and to
    count the intern table's probe steps in M2.4, with a table's (ADR-0043: strings hash with
    SipHash-1-3, and the intern table's probes count as work units).
  - Note: Built on 2026-11-30 as `Heap` and `Value` in `lunite-vm`, as
    [`specs/vm.md`](specs/vm.md#strings) describes. `Value` has `Nil`, `Boolean`, `Integer`,
    `Float`, and `String` only, and is `#[non_exhaustive]` until each later task adds its object's
    variant. A seed is a `u64`, which SplitMix64 expands into SipHash's key; `Heap::new` takes one
    from `RandomState`, and on `wasm32-unknown-unknown` that seed is predictable, so M3.15 passes
    the host's. A short string leaves the intern table when its last reference goes, before its
    arena frees it. A string counts 48 bytes, 1 for each byte, and 32 for its intern table entry.
  - Note: SipHash-1-3 matches CPython 3.12's `hash` of `bytes` under `PYTHONHASHSEED=0` and the
    standard library's `DefaultHasher` in Rust 1.100.0, both keyed with 0, for inputs of 1 to 64
    bytes; the unit tests keep CPython's values. Raw equality of numbers and of other objects is
    left to M2.4 and M2.10: `Heap::strings_equal` compares only strings.
  - Depends: M2.2
  - Do:
    - Build `Value`, strings, interning of short strings, and the per-state hash seed, random
      unless the caller gives one (ADR-0020), as [`specs/vm.md`](specs/vm.md#strings) describes.
  - Accept:
    - Two short strings with the same bytes share one handle, and two states get different seeds.
    - Two states given the same seed hash every string alike.
  - Verify: `cargo test -p lunite-vm --locked`

- [x] **M2.4 — vm: tables**
  - Note: 2026-11-24, the owner's choice (ADR-0020): probe steps count against the instruction
    limit, not a cap.
  - Note: 2026-11-24, the owner's choice (ADR-0023): the array part holds keys 0 to n − 1.
  - Note (from M2.3): 2026-11-30, the owner's choice (ADR-0043): count each probe step past the
    first in the string intern table (`Interned` in `crates/vm/src/string.rs`) as a work unit too,
    reported the same way as a table's. Add tables as a `Value` variant and an arena in `Heap`,
    which `free_dying` takes from in a fixed order with the strings' arena. `Heap::string_hash`
    gives a string key's hash under the state's seed, and `Heap::strings_equal` compares two
    strings.
  - Note: 2026-11-30, the owner's choice: a table's hash part follows PUC-Rio Lua 5.5.1's
    `ltable.c`, with chains linked through its nodes and Brent's variation, rather than linear
    probing, so that a table rehashes at the same insertions as its twin's, deletions included.
    Integers, floats, and booleans take PUC-Rio's main positions, an integer key that of its Lua
    index, the key plus one; strings and tables take the low bits of their hashes under the seed.
  - Note: 2026-11-30, the owner's choice: functions don't exist until M2.9, so the check of the
    second `Accept` line with functions as keys moves to M2.9. This task checks strings and
    tables, which hash through the same code by handle as functions will.
  - Note: Built on 2026-11-30 as `Heap::create_table`, `table_get`, `table_set`,
    `table_length`, `table_next`, `table_entries`, and `work_units`, with `Value::Table`, as
    [`specs/vm.md`](specs/vm.md#tables) describes. A table counts 88 bytes, 16 for each slot of its
    array part, and 40 for each node of its hash part. `Error` gains PUC-Rio's `table index is nil`,
    `table index is NaN`, `invalid key to 'next'`, and `table overflow`. `#` searches the hash part
    with the third output of SplitMix64 from the seed, where PUC-Rio uses its state's seed. A
    deleted entry drops its key's reference but keeps the handle, which then matches only itself.
  - Note: `tests/conformance/length.lua` and its twin cover constructors with holes, a sequence
    emptied from its end, appends with `a[#a] = v`, borders in the hash part, an array part that a
    rehash grows past a key or removes, and integer keys deleted before others are added. Its
    `length.out` was recorded on 2026-11-30 with the PUC-Rio Lua 5.5.1 that M0.5 built, at
    `~/.local/share/lua/src/lua-5.5.1/src/lua` on the development machine, through
    `LUNITE_PUC_LUA`, and eight runs of the twin printed the same output.
    `crates/vm/tests/tables.rs` builds the same tables through the heap's API and compares each
    `#` with it, under four seeds.
  - Note: As a check outside the tests, 8,000 tables built by random operations on integer, float,
    and boolean keys, deletions included, gave the same 158,587 lengths in Lunite as in PUC-Rio
    Lua 5.5.1 built with its seed fixed to the bits Lunite takes from seed 1; under seed 2, they
    differed. The scripts stayed in the session's scratch folder, as CI has no PUC-Rio.
  - Depends: M2.3
  - Do:
    - Build tables with an array part for keys 0 to n − 1 and a hash part, a count of entries
      (ADR-0025), key normalization, `#`
      borders, `next`, reference keys hashed by handle, and each probe step past the first counted
      as a work unit, as [`specs/vm.md`](specs/vm.md#tables) describes.
  - Accept:
    - For each table in `tests/conformance/length.lua`, `#t` returns the border PUC-Rio Lua 5.5.1
      returns for its twin's table, whose integer keys are each one higher, once M2.18 can run it.
    - Two states given the same seed that build the same table, with strings, tables, and
      functions as keys, visit its keys in the same order.
    - Each table operation reports one work unit for each probe step past the first, for a set of
      keys crafted to collide under a known seed as for any other; M3.5 enforces the limit.
  - Verify: `cargo test -p lunite-vm --locked`

- [x] **M2.5 — compiler: names, upvalues, globals, and self-recursion**
  - Note: 2026-11-24, the owner's choice (ADR-0025): names are local to the whole function that
    assigns them, unless `global` or `nonlocal` says otherwise.
  - Note: 2026-11-30, the owner's choices (ADR-0044: the rules for declarations and self-recursion
    that name resolution settled): this task ships `resolve`, a public resolution that the code
    generator of M2.7 and M2.8 reads, rather than a `compile` that emits prototypes for part of
    the language; Lunite's two scoping errors read `no enclosing variable for nonlocal 'x'` and
    `global 'x' declared after its use on line N`; and `resolve` takes the source and its tokens,
    for the token PUC-Rio's limit errors quote. On 2026-12-01 the owner accepted the rest of
    ADR-0044: what counts as a use before a declaration, declarations that disagree, `nonlocal`
    past a `global`, `global *`, and when a function-wide local's function is self-recursive.
  - Note: Built on 2026-12-01 as `resolve`, `Resolution`, `Error`, and their types in
    `lunite-compiler`, as [`specs/compiler.md`](specs/compiler.md#name-resolution) describes.
    `lunite-syntax` gains `Near::of`, which the parser's own errors now call, and a public
    `Near::append_to`. The first `Accept` line's "and so does `function f() ... end`" reads with
    its first clause, as [`specs/compiler.md`](specs/compiler.md#self-recursion) says: such a
    function has no upvalue for its own name.
  - Note: PUC-Rio Lua 5.5.1's `luaK_semerror` names the line where the last token its parser used
    ends: for `x` on line 2 and `= 2` on line 3, with `x` a `<const>` local, line 2, the name's.
    Its limit errors name the line of the token after the name, which they are near. The tests
    hold the messages and lines that the PUC-Rio M0.5 built printed for the same sources on
    2026-11-30.
  - Note: The walk and the scan of each function keep stacks of tasks, not recursion. Walking blocks
    and functions by recursion took 1.8 KB of a debug build's stack for each nested `do` block and
    7 KB for each nested function expression, over the 256 KB that ADR-0028 gives the compiler at
    the parser's limit of 197 levels. Each function keeps what each name means in the functions
    around it, so 100,000 reads of a variable 150 functions out take 1 s, not 9, in a debug build.
  - Note: `cargo xtask coverage` reports 100% of lines and regions, 984 lines and 1,070 regions of
    `lunite-compiler`. The `parser` fuzz target now resolves each compact tree twice, and 60 s
    from seed 0 ran 102,000 inputs with no failure.
  - Note (from M1.7): The compiler reads `CompactTree`: `tree[tree.block()]` gives the chunk's
    statements, and `tree[id]` and `tree[list]` give each part. Its enums are exhaustive, so each
    `match` needs no `_` arm. An assignment's targets are `Target`s, a name, a field, or an index,
    and each declared name already has its attribute, its own or the list's. `build` checks the
    shape of each node, not the parser's rules, so the events of a `break` outside a loop without
    their `Error` event would still build; the compiler meets only trees of sources that
    `source_errors` passed.
  - Note (from M2.1): A function-wide local's register starts with `UNASSIGN`, and a read the
    compiler can't prove comes after an assignment is followed by `CHECKASSIGNED`, whose `Bx` is
    the name's index among the constants plus 1, or 0 when that doesn't fit in 16 bits, as in
    Lua 5.5's `ERRNNIL`. `global x = 1` and `global function x` run `CHECKGLOBAL`, Lua 5.5's
    `ERRNNIL`, before they assign, which raises `global 'x' already defined` when `x` has a value.
    The running closure is `SELF`, which the code calls `Instruction::LoadSelf`.
  - Depends: M1.7, M2.1
  - Do:
    - Build name resolution by [`specs/compiler.md`](specs/compiler.md#name-resolution), with
      function-wide locals, `global` and `nonlocal` declarations, the check for a local read
      before assignment, upvalue capture, and the `SELF` rule of
      [`specs/compiler.md`](specs/compiler.md#self-recursion).
    - Add the scoping property test of [`specs/language.md`](specs/language.md#tests).
  - Accept:
    - A self-recursive local function has no upvalue for its own name; a reassigned one does, and
      so does `function f() ... end` at a chunk's top level when nothing else assigns `f`.
    - `if c then x = 1 else x = 2 end print(x)` reads the function's local; an assignment in a
      nested function makes its own local unless `nonlocal` names the outer one; only names under
      a `global` declaration compile to global writes; and `global *` makes them all global.
    - A `nonlocal` with no enclosing variable, and a `global` after the name's first use, are
      compile errors.
    - Assigning to a `<const>` local, a `for` variable, or a `global <const>` is a compile error
      with PUC-Rio's message.
  - Verify: `cargo test -p lunite-compiler --locked`

- [x] **M2.6 — math: floating-point functions with the same bits on every target**
  - Note: added on 2026-11-24, when the owner chose math functions of Lunite's own (ADR-0027).
    It is listed where it is to be done, before M2.7, whose constant folding uses it.
  - Note: 2026-11-24, the owner accepted ADR-0028 (the targets, host services, math, and tests of
    the six platforms), which sets the crate and the accuracy.
  - Note: Built on 2026-12-01 as `sin`, `cos`, `tan`, `asin`, `acos`, `atan`, `atan2`, `exp`,
    `log`, `log2`, `log10`, `log_base`, and `pow` in `lunite-math`, as
    [`specs/math.md`](specs/math.md#how-each-function-is-computed) describes. Each carries its value
    as a double-double, two floats that hold about 106 bits, and rounds once at the end. Sine,
    cosine, and tangent reduce every argument above π/4 by the method of Payne and Hanek, with
    1,280 bits of 2/π. `log_base` gives `log2` and `log10` for bases 2 and 10, and `pow(x, 2)` is
    `x * x`, as Lua 5.5 does. Every NaN result has the bits `0x7ff8_0000_0000_0000`, because
    processors give a new NaN different signs and IEEE 754 lets an operation pass on any NaN.
  - Note: `crates/math/tests/stored.txt` holds 1,271 inputs, the worst 0.53 units in the last place
    (ulp) from its exact value. Its exact values, the tables, and the coefficients were computed with Python 3.12's
    `decimal` module at 60 to 1,400 significant digits, by scripts that stayed in the session's
    scratch folder, as the spec lets any high-precision tool do.
  - Note: As a check outside the tests, about 1.4 million random inputs over three seeds, 120,000
    for each function but sine, cosine, and tangent and 60,000 for each of those, gave no result
    1 ulp or more from its exact value. The worst were 0.74 ulp for `exp` and 0.69 for `pow`
    with a subnormal result, which rounds twice; 0.56 for sine, cosine, and tangent; and 0.50 to
    0.51 for the rest.
  - Note: On the x86-64 Linux development machine, an Intel Core i7-11800H, a release build takes
    7 ns for `exp`, 25–33 ns for the logarithms, 33–52 ns for the trigonometric functions and their
    inverses, and 56 ns for `pow`, against 4–20 ns for glibc 2.39's: about 2–6 times as long, with
    `exp` faster. `cargo xtask coverage` reports 100% of lines and regions, 531 lines and 922
    regions of `lunite-math`.
  - Depends: M0.2
  - Do:
    - Build `lunite-math`, with the functions of §6.7 of the manual that IEEE 754 doesn't define
      exactly, such as sine, cosine, tangent, their inverses, `exp`, and `log` in every base, and
      float `**`, using only the operations
      [`03-platforms.md`](03-platforms.md#the-same-results-on-every-target) allows.
    - Store a file of inputs, each with its exact value to 40 digits and the bits of Lunite's
      result, including zeros, subnormal numbers, the largest floats, `inf`, `nan`, and the inputs
      near which each function's result changes fastest.
  - Accept:
    - Every stored result is within one unit in the last place of its exact value.
    - Every function gives the stored bits, which M3.26 then checks on every target.
  - Verify: `cargo test -p lunite-math --locked`

- [x] **M2.7 — compiler: expressions, registers, and constant folding**
  - Note: 2026-12-02, the owner's choice: once M2.10 settled that no pair of numbers makes `**`
    raise an error (ADR-0047), the folder folds a float `**` with an infinite result too, such as
    `0 ** -1` to `inf`, as PUC-Rio's `constfolding` does. The evaluator's model in
    `crates/compiler/tests/folding.rs` now expects that fold, and
    `crates/compiler/tests/generate.rs` checks it.
  - Note: 2026-12-01, the owner's choices (ADR-0045: a partial `compile` in M2.7, folding checked by
    an evaluator in the test, and joins folded up to 40 bytes): this task ships a public `compile`
    that compiles every expression and the statements that only evaluate and store values, with an
    error of a kind of its own for each statement M2.8 builds; a property test runs the code that
    didn't fold in an evaluator written in the test and compares it with the folded value; and `+`
    on two strings folds only to a string of 40 bytes or fewer.
  - Note: Built on 2026-12-01 as `compile`, `ErrorKind::TooMany` with `Limit`,
    `ErrorKind::ControlStructureTooLong`, and the temporary `ErrorKind::NotCompiledYet` in
    `lunite-compiler`, as [`specs/compiler.md`](specs/compiler.md#registers-and-expressions)
    describes. The code generator ports PUC-Rio Lua 5.5.1's `lcode.c` descriptors onto a stack of
    tasks, so it doesn't recurse, and for the code Lunite shares with Lua 5.5 it emits the
    registers and instructions `luac -l` printed on 2026-12-01, apart from the differences the
    bytecode spec lists. The limits on registers, local variables, returns, and multiple results
    give PUC-Rio's message, line, and token for the 17 sources tested against it.
  - Note: Three choices the spec left open, made here: folding follows PUC-Rio's `constfolding`
    and never folds a NaN or a zero float, nor a float `**` with an infinite result, which M2.10
    decides; a function whose nested closure takes its running closure keeps it in a register of
    its own, filled with `SELF` at the start, rather than loading `SELF` before each `CLOSURE` as
    M2.5's note had it, because an upvalue taken from a register stays open on that register; and
    a list of jumps is joined by walking both lists at once, so 100,000 `and`s compile in time in
    proportion to their number, where PUC-Rio's join takes the square.
  - Note: The builder records the first limit a function's code passes and goes on with operands in
    range, and the generator reports it once the step ends, so the many steps that take a register
    or a constant need no error path of their own, which no test could reach. Unit tests lower the
    limits on constants, functions, jumps, and the fields of a constructor, which only sources of
    more than 32 MB reach.
  - Note: Fixed here, from M2.5: a method's `self` was never declared, so `self` in
    `function t:m()` read a global. The resolver now declares it as the method's first parameter,
    and `resolve` folds a `<const>` local's value with the folder's rules, as the note from M2.5
    asked.
  - Note: `crates/compiler/tests/folding.rs` compared 5,000 generated expressions folded and
    unfolded with no difference, and failed for each of two bugs planted in the folder to check
    it. `cargo xtask coverage` reports 100% of lines and regions, 3,560 lines and 4,128 regions of
    `lunite-compiler`. The `parser` fuzz target now compiles each valid input twice, and 60 s
    from seed 0 ran 188,000 inputs with no failure. Code generation for 100,000 `and`s takes about
    0.2 s in a debug build on the x86-64 Linux development machine.
  - Note: 2026-12-01, the owner's choice: the test of 100,000 `and`s now compares their time with
    that of 6,250, not with a fixed 30 s, as the note on M2.8 of the same day says.
  - Note (from M2.6): `lunite_math::pow(x, y)` gives the float result of `x ** y`, for the
    folder here and the VM in M2.10 alike, and its special values follow Annex F of the C standard,
    such as `inf` for `pow(0, -1)`.
  - Note (from M2.5): `resolve` in `crates/compiler/src/resolve.rs` gives each name's `Meaning`
    by the offset of its token, each function's function-wide locals, and its upvalues in
    PUC-Rio's order. A function-wide local takes a register for the whole call, from `UNASSIGN`
    at the start, and a read whose `Place` has `check` is followed by `CHECKASSIGNED`. PUC-Rio's
    `too many local variables (limit is 200)` counts registers held by locals, so this task
    records it with the function-wide locals among them. `Binding::Running` loads `SELF`, and a
    function whose nested closure has an upvalue from `UpvalueSource::Running` loads `SELF` into a
    register before that closure's `CLOSURE`.
  - Note (from M2.5): `VariableKind::Constant` marks a `<const>` local whose value is a literal, a
    name of another such local, or either in parentheses. PUC-Rio's `luaK_exp2const` also takes
    the constants it folds, such as `-1` and `2 ** 10`, so this task adds them to `is_constant` in
    `crates/compiler/src/resolve.rs`, which keeps such a local out of the upvalues, as PUC-Rio
    does.
  - Note (from M1.7): A chain of 100,000 additions or fields, each the left operand of the next, is
    valid, as PUC-Rio's `subexpr` and `suffixedexp` read such chains in a loop, and its compact
    tree nests 100,000 levels deep, so the compiler needs a stack of its own, not recursion, for
    a left operand. Each binary operator and comparison keeps its operator's span, and a call its
    arguments' span, which give the lines PUC-Rio's `luaK_posfix` and `funcargs` use.
  - Note (from M2.1): A constant in a `B` or `C` operand must be among the first 256, and `LOADK`
    reaches the first 65,536; past those, `LOADKX` takes its index from an `EXTRA` word. `SETLIST`
    is always followed by an `EXTRA` word that holds the batch's first position. An f-string
    compiles to `REPR` and `FORMAT` for its fields with `!r` or a spec, then one `JOIN`; a list
    literal to `NEWLIST` and `APPEND`, and a tuple literal adds `TUPLE`.
    [`specs/bytecode.md`](specs/bytecode.md#limits-that-the-operands-set) lists the limits whose
    errors this task records.
  - Note (from M2.4): For `#` to give PUC-Rio's border, a constructor builds its table as PUC-Rio
    Lua 5.5.1's does: `NEWTABLE` asks for the number of positional fields and the number of named
    ones, each named field is set where it appears, and the positional fields are stored by
    `SETLIST` in batches whose size PUC-Rio's `maxtostore` in `lparser.c` picks from the registers
    left free: a fifth of them, 10, or 1. A constructor with more than 255 of either passes what
    `NEWTABLE`'s operands hold, so its table can grow at other points than its twin's.
  - Depends: M2.5, M2.6
  - Do:
    - Compile every expression, including chained comparisons that evaluate each middle operand
      once, conditional expressions that evaluate one branch, truth tests, f-strings, and list and
      tuple literals (ADR-0025), allocate registers as
      [`specs/compiler.md`](specs/compiler.md#registers-and-expressions) describes, and fold
      constants.
  - Accept:
    - Folded and unfolded constant expressions give the same values, including at overflow,
      division by zero, and `**` of integers.
  - Verify: `cargo test -p lunite-compiler --locked`

- [x] **M2.8 — compiler: statements and control flow**
  - Note: Built on 2026-12-01 in `lunite-compiler`, as
    [`specs/compiler.md`](specs/compiler.md#statements) describes: `compile` compiles every
    statement, and `ErrorKind::NotCompiledYet` gave way to `LabelAlreadyDefined`,
    `NoVisibleLabel`, `JumpIntoScope`, and `BreakOutsideLoop`. The builder of each function ports
    PUC-Rio Lua 5.5.1's blocks, labels, and gotos (`enterblock`, `leaveblock`, `solvegotos`, and
    `closegoto`). For the code Lunite shares with Lua 5.5, the instructions are the ones
    `luac -l` printed on 2026-12-01, apart from the differences the compiler spec lists, and the
    errors of the 19 label and `goto` sources tested give PUC-Rio's message and line.
  - Note: The loops keep the register layout of [`specs/bytecode.md`](specs/bytecode.md#loops),
    PUC-Rio Lua 5.4's, which has one register of state more than Lua 5.5.1's. So the registers from
    a loop's variable on are one higher than `luac -l` shows, and 64 nested numeric loops are
    `too many registers`, where PUC-Rio's limit on local variables stops at its 67th loop. One
    register of each loop's state doesn't count toward the 200 local variables, so that limit gives
    PUC-Rio's error at the same local. Lua 5.5's layout would remove the difference; it changes
    what `FORPREP`, `FORLOOP`, `TFORPREP`, `TFORCALL`, and `TFORLOOP` do, which only the owner
    can decide, best before M2.9 builds them.
  - Note: 2026-12-01, the owner's choice: the loops take Lua 5.5.1's layout, which
    [`specs/bytecode.md`](specs/bytecode.md#loops) now gives. A numeric loop keeps two registers of
    state and its variable in the third, and a generic loop keeps three, with its variables from
    the fourth once `TFORPREP` has swapped its control value and its closing value. The registers,
    frames, and debug locals of the loops tested are now the ones `luac -l` printed, apart from the
    differences the compiler spec lists; 66 nested numeric loops take 199 registers, and the 67th
    is PUC-Rio's `too many local variables` on the same line. Every register of a loop's state
    counts toward the 200 local variables again, as in PUC-Rio.
  - Note: Choices the spec left open, made here: a label is found by its name in a map, since the
    labels visible in a function differ in name, and each block's pending gotos are joined in one
    pass, so 100,000 labels and 100,000 gotos compile in time in proportion to their number, where
    PUC-Rio's searches take the square; the dead `CLOSE` after each goto names register 0, so a
    function with a goto has a frame of at least one register; a `global` declaration is no scope
    for a goto (ADR-0044); and a `break` outside a loop, which only a tree built without the
    parser's error has, is `break outside a loop at line N`, PUC-Rio Lua 5.4's message.
  - Note: `cargo xtask coverage` reports 100% of lines and regions, 4,179 lines and 4,834 regions
    of `lunite-compiler`. The `parser` fuzz target, which now compiles every statement, ran
    101,000 inputs in 60 s from seed 0 with no failure, with another check running beside it. On
    the x86-64 Linux development machine, 100,000 labels and 100,000 gotos compile in about 1 s in
    a debug build.
  - Note: Found here: in a debug build, the parser needed 252 KB of stack to reject
    `x = y if (y if ( ... ) else z) else z` nested past the limit, so adding the statements to the
    function of `crates/compiler/tests/generate.rs` that nests that shape overflowed its 256 KB
    thread (ADR-0028). The statements stay in a function of their own, and a change of its own the
    same day cut the parser's frames, as the note on M1.8 says.
  - Note: 2026-12-01, the owner's choice: the tests of 100,000 labels and `goto` statements here
    and of 100,000 `and`s from M2.7 now compile 6,250 of each five times, then 100,000 once on a
    thread of its own. Each fails once the large source takes 64 times the small one's shortest
    time. Their fixed limit of 30 s left about 1.7 times room under `cargo xtask coverage`, where
    the labels' test took 17.6 s alone and failed once. On one core shared with one busy process,
    the old labels' test passed, and with two it failed; the new bound held with four, at 17 and 23
    times. The large sources take 14–26 times as long as the small ones, in a debug build and
    under coverage.
  - Note (from M2.7): `compile` returns `ErrorKind::NotCompiledYet` for `if`, `while`, `repeat`,
    both `for` loops, `goto`, labels, `break`, and `<close>` variables, from `statement` and `local`
    in `crates/compiler/src/generate.rs`; this task compiles them and removes the kind, its
    message, and its tests (ADR-0045). The builder in `crates/compiler/src/generate/function.rs`
    has PUC-Rio's jump lists (`jump`, `concat`, `patch_list_with`, `patch_to_here`, `label`), and
    `close_block`, which already emits a `CLOSE` for a `do` block whose local a closure captures;
    `go_if_true` in `expression.rs` compiles a condition. `return f()` is always a `TAILCALL` until
    `<close>` variables exist.
  - Note (from M2.5): `Variable::captured` says which locals a closure captures, whose block needs
    a `CLOSE` when it ends. The resolver checks no label, so this task reports a label defined
    twice and a `goto` with no visible label.
  - Note (from M1.4): The parser accepts a label defined twice and a `goto` with no visible label,
    which PUC-Rio's parser rejects with `label 'x' already defined on line N` and
    `no visible label 'x' for <goto> at line N`, so this task reports them. On PUC-Rio,
    `::x::\n::x::` gives `input:2: label 'x' already defined on line 2`, because its check of the
    first label runs after it has read the second.
  - Note (from M2.1): `FORLOOP`, `TFORPREP`, and `TFORLOOP` jump at most 65,535 instructions, and
    `JMP` at most 8,388,608 back, so a longer loop or jump gets PUC-Rio's
    `control structure too long`. No `TAILCALL` goes in a block with a `<close>` variable.
  - Depends: M2.7
  - Do:
    - Compile every statement, including `goto`, both `for` forms, with the numeric `for`'s
      half-open range of [`specs/language.md`](specs/language.md#indexes-and-ranges-adr-0023), and
      `<close>` variables.
  - Accept:
    - Every prototype the compiler emits for the conformance scripts passes the verifier.
  - Verify: `cargo test -p lunite-compiler --locked`

- [x] **M2.9 — vm: the interpreter loop, calls, and varargs**
  - Note: 2026-12-01, the owner's choice (ADR-0046): the loop runs every instruction but the
    operators, the tests of truth, and the instructions of f-strings, lists, and tuples, which raise
    `Error::NotRunYet` until M2.10 and M2.13 build them; and native functions run to their end, and
    can't call back into Lua until M2.14 and M2.16.
  - Note: Built on 2026-12-01 in `lunite-vm` as `Vm`, as
    [`specs/vm.md`](specs/vm.md#the-interpreter) describes: `Vm::load` puts a chunk's prototypes in
    the heap and gives it the table of globals as `_ENV`, and `Vm::call` runs a function. Lua calls
    suspend their caller's frame in a list instead of recursing in Rust, a tail call takes its
    caller's frame, a vararg frame starts above its arguments, closures made in one frame share the
    cell of each local they capture, and `SETLIST` grows a table's array part as PUC-Rio's
    `luaH_resizearray` does. `Heap::create_native` makes a native function, a `NativeFunction`
    called with a `NativeCall`. The memory spec records the charges of prototypes, closures, native
    functions, cells, the register stack, and the lists of frames and open cells.
  - Note: The messages for a numeric `for`, a `<close>` variable, a named vararg table's `n`, a
    call, an index, and a stack overflow, and the limit of 1,000,000 slots, come from PUC-Rio Lua
    5.5.1's source at lua.org, read on 2026-12-01. This machine has no PUC-Rio Lua 5.5.1, so no
    script recorded them; `tests/conformance/errors.lua` (M2.14) checks them against its output.
  - Note: `cargo xtask coverage` reports 100% of lines and regions, 3,162 lines and 4,488 regions of
    `lunite-vm`. The 10,000,000 tail calls of `crates/vm/tests/interpreter.rs` end with the
    bytes of one, and a state that runs the same loop without tail calls ends with more. On the
    x86-64 Linux development machine they take about 43 s in a debug build, 66 s under coverage,
    and 3.3 s in a release build, where decoding one word takes about 108 ns in a debug build; the
    test binary's other tests take about 1 s. M6.8's benchmarks measure the interpreter against
    PUC-Rio.
  - Note: The test of key order under one seed now uses two states, with 6 Lua and 6 native
    functions among its keys, 53 in all, and compares the bytes left with those of a state that
    made and released the same functions, since a state keeps its table of globals and its stack.
  - Note (from M2.7): A frame starts with the named parameters, then, in a vararg function other
    than the main chunk, the register of its `...`, which holds the table of a named `...` and
    nothing for `...` alone; then the register of the running closure, which a `SELF` at the start
    fills when a nested closure takes it as an upvalue; then the function-wide locals, which an
    `UNASSIGN` at the start marks. A `TAILCALL` is followed by `RETURN A 0`, as in PUC-Rio. The main
    chunk's one upvalue description, for `_ENV`, is `Register(0)`, which nothing reads: the host
    gives the chunk its `_ENV`.
  - Note (from M2.1): A return closes the frame's upvalues and `<close>` variables with no flag
    in the instruction, so the VM finds them itself, and it sets up a vararg frame from
    `is_vararg`, as there is no `VARARGPREP`. A named `...` builds its table with `VARARGPACK`, and
    `...` reads it with `VARARGTAB`, so this task records the error for a field `n` that isn't a
    count.
  - Note (from M2.4): 2026-11-30, the owner's choice: the check of M2.4's second `Accept` line with
    functions as keys moves here, because functions are built here. `Key::hash_handle` in
    `crates/vm/src/hash.rs` hashes any handle, so the check adds functions to the keys of
    `two_heaps_with_the_same_seed_visit_a_tables_keys_in_the_same_order` in
    `crates/vm/tests/tables.rs`.
  - Note (from M2.4): `SETLIST` grows a table's array part to exactly the last position it stores
    when the part is shorter, as PUC-Rio's `luaH_resizearray` does, before it stores the values.
    The heap has no operation for that yet; `rebuild` in `crates/vm/src/table.rs` does the work.
  - Note (from M2.8): The loops take PUC-Rio Lua 5.5.1's registers, the owner's choice on
    2026-12-01, as [`specs/bytecode.md`](specs/bytecode.md#loops) records: `FORPREP` and `FORLOOP`
    keep a numeric loop's state in `R[A]` and `R[A+1]` and its variable in `R[A+2]`, `TFORPREP`
    swaps a generic loop's control value and closing value, and `TFORCALL` may use `R[A+3]` to
    `R[A+5]` to call the iterator, which the compiler keeps in the frame. Each `goto`
    and `break` is a `JMP` followed by a `CLOSE` that never runs, or a `CLOSE` and then the `JMP`
    when the jump leaves a captured local or a `<close>` variable; `TBC` marks a `<close>` variable,
    and a block's `CLOSE` and each return close it.
  - Depends: M2.4, M2.8
  - Do:
    - Build the interpreter loop, frames, calls, returns, multiple results, varargs, named vararg
      tables numbered from 0, and proper tail calls.
  - Accept:
    - 10,000,000 tail calls in a loop use the stack of one.
    - Two states given the same seed that build the same table with functions as keys visit its
      keys in the same order (moved from M2.4).
  - Verify: `cargo test -p lunite-vm --locked`

- [x] **M2.10 — vm: operators and number printing**
  - Note: Built on 2026-12-02 in `lunite-vm`, as [`specs/vm.md`](specs/vm.md#operators)
    describes. `crates/vm/src/number.rs` holds the operators on numbers, exact comparisons of
    integers and floats, and `Value::to_number_text`; `crates/vm/src/vm/operators.rs` runs the
    operators, the tests, `in`, and `is`; and `crates/vm/src/vm/text.rs` runs `JOIN` and `REPR`.
    `Heap::truth` and `Heap::raw_equal` give truth and raw equality, and `Error` gains a variant
    for each error of ADR-0047's table. `in` on two strings searches with the Knuth–Morris–Pratt
    algorithm, in time linear in their lengths. The VM now depends on `lunite-math`, for `**`.
  - Note: `tests/conformance/arithmetic.out` and `tostring.out` were recorded on 2026-12-02 with
    the PUC-Rio Lua 5.5.1 at `~/.local/share/lua/src/lua-5.5.1/src/lua`, through
    `LUNITE_PUC_LUA`, and a second `cargo xtask record` of each reported `unchanged`.
    `tostring.lua` prints 277 lines of numbers, floats with exponents from -188 to 187
    among them. `tests/extensions/operators.out` and `truth.out` were written from the spec before
    the VM first ran the scripts.
  - Note: `crates/vm/tests/folding.rs` ran 5,000 generated constant expressions, folded and with
    every operation run by the VM, and found no value or error on which the folder and the VM
    differ (ADR-0045). On 2026-12-02, the owner chose that the folder fold a float `**` with an
    infinite result too, as the note on M2.7 records, and the comparison found no difference after
    that change either.
  - Note: `cargo xtask coverage` reports 100% of lines and regions, 4,293 lines and 6,283 regions of
    `lunite-vm`. The project has no mutation tool, so the tests were checked by hand: each of 17
    edits, such as rounding `//` toward zero, flipping a zero's sign in `%`, swapping the operands
    of `GTI`'s message, or printing floats with 16 digits, failed a test, once a case was added
    for the one that didn't: a Knuth–Morris–Pratt search that falls back one step instead of as
    many as it needs.
  - Note: The 10,000,000 tail calls of `crates/vm/tests/interpreter.rs` took 2.8 s in a release
    build after this task and 3.3 s before it, and 49.6 s and 48.4 s in a debug build, measured
    back to back on the x86-64 Linux development machine while another project's tests ran.
  - Note (from M2.9): The operators, the tests from `EQ` to `TESTSET`, `NOT`, and `REPR`, `FORMAT`,
    and `JOIN` raise `Error::NotRunYet` from the last arm of `step` in
    `crates/vm/src/vm/interpreter.rs` (ADR-0046); this task runs them and takes them out of that
    arm. `crates/vm/tests/interpreter.rs` shows how a test compiles a source and runs it with
    `Vm::load` and `Vm::call`, and how a native function such as its `append` records values.
  - Note (from M2.7): `crates/compiler/tests/folding.rs` compares folded and unfolded constant
    expressions through an evaluator written in the test; this task runs the same comparison
    through the VM's operators (ADR-0045). The folder in `crates/compiler/src/fold.rs` doesn't fold a
    float `**` whose result is infinite, so that this task can decide which of those raise an
    error.
  - Note: 2026-11-24, the owner's choice (ADR-0023): operators give Python's results, `+` joins
    strings, and nothing converts between strings and numbers.
  - Note: 2026-11-24, the owner's choice (ADR-0025): truth follows Python's rule.
  - Note: 2026-11-24, the owner's choice (ADR-0027): float `**` comes from `lunite-math`, and
    every NaN prints as `nan` (ADR-0028).
  - Note (from M2.6): `lunite_math::pow` gives Annex F's results, such as `inf` for
    `pow(0, -1)`. [`specs/math.md`](specs/math.md#accuracy-and-method) says that the VM decides
    which of them raise an error, such as a power of zero with a negative exponent, but
    [`specs/language.md`](specs/language.md#meanings) names no error for `**`, so this task settles
    which is meant. The function's NaN results all have the bits `0x7ff8_0000_0000_0000`; a NaN that
    the VM's own arithmetic makes, such as `inf - inf`, still takes the processor's sign.
  - Note: 2026-12-02, the owner's choices (ADR-0047: M2.10's scripts checked in the VM's tests, and
    the parts that need later tasks left to them). M2.18's runner and M2.17's `print` come after
    this task, so `crates/vm/tests/scripts.rs` runs the four scripts through `Vm` with a `print` of
    its own until the runner takes them over, and `Verify` runs the VM's tests instead of the
    runner. `__bool` moves to M2.11, `FORMAT` to M3.8, and `JOIN` and `REPR` of any value but `nil`,
    a boolean, a number, or a string to M2.17. `**` raises no error for any pair of numbers, so
    `0 ** -1` and `10.0 ** 400` are both `inf`, and the operators' messages are those ADR-0047
    lists.
  - Depends: M2.6, M2.9
  - Do:
    - Build the operators of [`specs/language.md`](specs/language.md#meanings) on numbers and
      strings, `in`, `is`, and chained comparisons, and number to string conversion with PUC-Rio's
      exact rules. Record each operator's edge cases and error messages, and the conversion rules,
      in [`specs/vm.md`](specs/vm.md#the-interpreter).
    - Add `tests/conformance/arithmetic.lua` and `tests/conformance/tostring.lua` for what Lua 5.5
      shares, and `tests/extensions/operators.lua` for the rest.
    - Build truth, with `__bool`, as [`specs/language.md`](specs/language.md#truth-adr-0025)
      defines it (ADR-0025), and add `tests/extensions/truth.lua`.
  - Accept:
    - Both conformance scripts print their recorded output, and `operators.lua` and `truth.lua`
      their written output.
    - `"10" + 1`, `1 / 0`, `1 << -1`, and `3.0 | 1` raise their recorded errors, and `2 ** 10` is
      the integer 1024.
  - Verify: `cargo test -p lunite-vm --locked`

- [x] **M2.11 — vm: metatables, metamethods, finalizers, and weak tables**
  - Note: 2026-12-02, the owner's choices (ADR-0048: M2.11's scripts checked in the VM's tests, the
    metamethods the VM reads, `__mode` read at `setmetatable`, and warnings to a host sink).
    `crates/vm/tests/scripts.rs` runs this task's scripts with test-written base functions until
    M2.18's runner takes them over, so `Verify` runs the VM's tests instead of the runner.
    `__tostring`, `__name`, `__metatable`, and `__pairs` move to M2.17, `__format` stays with M3.8,
    and `__close` when an error closes a variable moves to M2.14.
  - Note: Built on 2026-12-02 in `lunite-vm`, as [`specs/vm.md`](specs/vm.md#metamethods) and
    [`specs/memory.md`](specs/memory.md#finalizers) describe. `crates/vm/src/meta.rs` holds the
    metatables, a table's own or its type's, with `Heap::set_metatable` and `Heap::metatable`, the
    names of the events, and the marks for finalization; `crates/vm/src/vm/metamethods.rs` calls
    metamethods, each Lua one in a frame whose return finishes the instruction that called it, as
    PUC-Rio's `luaV_finishOp` does; and `crates/vm/src/vm/finalizers.rs` runs `__gc` at safe points
    and when a `Vm` is dropped. `Heap::truth` returns `None` for a table whose `__bool` decides, and
    `Vm::set_warning_sink` sets the sink. A table's charge rose from 88 to 104 bytes, for its
    metatable and weak mode, and `TABLE` in `crates/vm/tests/tables.rs` with it.
  - Note: PUC-Rio Lua 5.5.1's source and its `lua`, read and run on 2026-12-02, gave the limits and
    messages the VM keeps: `'__index' chain too long; possible loop` and its `__newindex` twin after
    `MAXTAGLOOP`, 2,000; `'__call' chain too long` at a sixteenth object; `C stack overflow` at
    `LUAI_MAXCCALLS`, 200, which `lua` reaches at a depth of 196 metamethods; a `__close` that gets
    one argument when no error closes its variable; and `error in __gc (` and the message and `)` as
    the warning, which `lua` writes after `Lua warning: ` once `warn("@on")` turns warnings on.
  - Note: `tests/conformance/reference/metamethods.out` was recorded on 2026-12-02 with the PUC-Rio
    Lua 5.5.1 at `~/.local/share/lua/src/lua-5.5.1/src/lua`, through `LUNITE_PUC_LUA`, and a
    second `cargo xtask record` reported `unchanged`. `tests/extensions/metamethods.out`,
    `tests/extensions/gc/finalizers.out`, `tests/extensions/gc/weak.out`, and the `__bool` lines of
    `tests/extensions/truth.out` were written from the specs before the VM first ran the scripts.
  - Note: The 10,000,000 tail calls of `crates/vm/tests/interpreter.rs`, which call a native function
    each pass, took 4.9–5.5 s of processor time in a release build after this task and 4.4–4.8 s
    before it, in runs that took turns on the x86-64 Linux development machine while another
    program kept 11 of its 16 threads busy; a second set, under a lighter load, took 5.1–6.1 s after
    and 5.0–7.6 s before, so the difference is within the noise of a loaded machine. That path now
    also resolves `__call` and checks the queue of finalizers after each instruction. M6.8's
    benchmarks measure it properly.
  - Note: `cargo xtask coverage` reports 100% of lines and regions, 5,269 lines and 7,540 regions of
    `lunite-vm`, up from 4,293 and 6,283.
  - Note (from M2.9): `index`, `set_into`, and `invoke` in `crates/vm/src/vm/interpreter.rs` read
    and write tables raw and raise `Error::NotIndexable` and `Error::NotCallable` for any other
    value. `check_closable` raises `Error::NonClosable` for every value but `nil` and `false`, from
    `TBC` and `TFORPREP`, and the VM keeps no list of `<close>` variables, so this task adds one that
    `CLOSE`, each return, and an error close.
  - Note (from M2.2): An object whose count reaches 0 joins its arena's dying list in
    `Arena::decrement`, so that is where a marked object goes to the queue of pending finalizers
    instead.
  - Note (from M2.10): 2026-12-02, the owner's choice (ADR-0047): `__bool` moves here from M2.10. A
    truth test of a table or a userdata whose metatable has `__bool` calls it, and `__bool` must
    return a boolean, as [`specs/language.md`](specs/language.md#truth-adr-0025) says; add its cases
    to `tests/extensions/truth.lua`. `Heap::truth` in `crates/vm/src/heap.rs` reads only a table's
    count of entries. This task's `Verify` line names M2.18's runner too, which comes after it;
    M2.10 ran its scripts in `crates/vm/tests/scripts.rs` instead.
  - Depends: M2.10
  - Do:
    - Build every metamethod of [`specs/vm.md`](specs/vm.md#metamethods), finalizers at safe points,
      and weak tables, as [`specs/memory.md`](specs/memory.md) describes.
    - Record PUC-Rio's warning for an error in a finalizer in `specs/memory.md`.
    - Add `tests/conformance/metamethods.lua` and the scripts in `tests/extensions/gc/`.
  - Accept:
    - The conformance script prints its recorded output, and the extension scripts their written
      output.
  - Verify: `cargo test -p lunite-vm --locked`

- [x] **M2.12 — vm: the deterministic loop collector**
  - Note: 2026-12-02, the owner's choices (ADR-0049: M2.12's scripts and logs checked in the VM's
    tests, §2.5.4 for every finalized object, and the collector's lists counted). M2.18's runner
    depends on this task, so `crates/vm/tests/scripts.rs` runs its scripts with a test-written
    `collectgarbage` over the VM's operations, stores the collection logs of the conformance scripts
    it runs in `tests/conformance/logs/`, and `Verify` runs the VM's tests instead of the runner.
    M2.17 builds the library's `collectgarbage`.
  - Note: Built on 2026-12-02 in `lunite-vm` as `Heap::collect` and `Vm::collect`, in
    `crates/vm/src/collector.rs`, as [`specs/memory.md`](specs/memory.md#the-loop-collector)
    describes: candidates recorded at each decrement that leaves a count above 0, trial deletion
    with its table of trial counts named through a new `collector` field of the slot, the
    ephemeron rule, weak tables swept before and after each collection, finalizers queued in the
    reverse of the order their tables were marked, the schedule by allocation count checked after
    each instruction, the `collectgarbage` options as operations on `Heap`, and the collection log,
    `Heap::record_collections` and `lunite_vm::Collection`. The slot's field took the padding
    every object's slot had, so no object's charge changed; the list of candidates counts 16 bytes
    an entry and the list of weak tables 8 (ADR-0049).
  - Note: The property test of the memory spec found that an ephemeron entry must keep its value
    alive only while both its table and its key are alive, not its key alone, as the first design
    had it; [`specs/memory.md`](specs/memory.md#weak-tables) records the rule. It runs 256 cases;
    8,192 ran once on 2026-12-02 and found nothing more. It found too that a table of weak values
    can let go of a strong key one collection earlier than PUC-Rio Lua 5.5.1, when counting freed
    the key's value earlier, which the memory spec records as allowed.
  - Note: `tests/conformance/reference/gc.out` was recorded on 2026-12-02 with the PUC-Rio Lua 5.5.1
    at `~/.local/share/lua/src/lua-5.5.1/src/lua`, through `LUNITE_PUC_LUA`, and a second
    `cargo xtask record` reported `unchanged`. That `lua` starts in generational mode, as `lua.c`
    switches to it, where PUC-Rio's library starts in incremental mode, as a Lunite heap does, so
    `gc.lua` sets a mode before it prints one. `tests/extensions/gc/order.out` and
    `resurrected.out` were written from the spec before the VM first ran the scripts.
  - Note: The logs in `tests/conformance/logs/` were recorded on 2026-12-02 with
    `LUNITE_RECORD_LOGS=1` for `arithmetic.lua`, `tostring.lua`, `metamethods.lua`, and
    `gc.lua`. Each first collection runs at instruction 1, because the test's own setup allocates
    past the schedule's first threshold, the bytes of a new state's table of globals.
  - Note: The loop of the memory spec's stack test is 1,000,000 tables, not the 10,000,000 links of
    the freeing test: a loop of tables that long would take about 3 GB while it is built, and the
    development machine had about 1 GB free on 2026-12-02. On that x86-64 Linux machine the test,
    which builds the loop and collects it on a 256 KiB stack, took 3.6 s in a debug build.
  - Note: `cargo xtask coverage` reports 100% of lines and regions, 6,104 lines and 8,551 regions of
    `lunite-vm`, up from 5,269 and 7,540.
  - Note: The tests whose expected bytes changed, each because the list of candidates now counts
    (ADR-0049): `a_stale_argument_from_the_host_is_the_internal_error_and_changes_nothing` in
    `crates/vm/tests/hostile_code.rs` now expects the list's 64 bytes, then the same bytes after a
    collection; `two_heaps_with_the_same_seed_visit_a_tables_keys_in_the_same_order` in
    `crates/vm/tests/tables.rs` compares the two states after a collection in each; and
    `freeing_a_table_frees_what_only_it_held_without_recursion` expects the list's 2,097,152 bytes,
    then 0 after a collection. The slot's new field grew the slots of two test objects:
    `Thing`'s charge in `crates/vm/src/arena.rs` went from 16 to 20, and `Point`'s in `Arena`'s
    example from 24 to 32. `a_table_that_holds_itself_stays_until_its_heap_is_dropped` became
    `a_table_that_holds_itself_stays_until_a_loop_collection`, which also collects.
  - Note: added on 2026-11-24, when the owner chose a deterministic loop collector on top of
    reference counting (ADR-0018). It is listed where it is to be done, after M2.11.
  - Note (from M2.2): A decrement that leaves a count above 0, which records a candidate, is the
    last arm of `Arena::decrement`'s `match`, and the slot has no `candidate` flag yet.
  - Note (from M2.11): The heap keeps its marks for finalization in `Heap::marks`, in the order they
    were marked, with each marked object's position in its slot's `link` (`Arena::mark`), and its
    queue of pending finalizers in `Heap::finalizers`, whose capacity always has room for every
    marked object. `Heap::queue_marked` queues every marked object, the last marked first, as
    dropping a `Vm` does. A weak table deletes its dead entries only when it rehashes
    (`Table::remove_dead` in `crates/vm/src/table.rs`), so a collection should delete them too.
  - Note (from M2.11): settle §2.5.4 of the manual for objects that counting queues for
    finalization: PUC-Rio removes an object being finalized from weak values before its finalizer
    runs, and from weak keys only after, while Lunite keeps it in both until it is freed. On
    2026-12-02, a finalizer on PUC-Rio Lua 5.5.1 found `values.x == o` false and `keys[o]` still
    set, after `collectgarbage()`.
  - Depends: M2.11
  - Do:
    - Build candidate recording, trial deletion, the schedule by allocation count, the ephemeron
      rule, and the collection log, as [`specs/memory.md`](specs/memory.md#the-loop-collector)
      describes, plus the `collectgarbage` options in
      [`specs/memory.md`](specs/memory.md#collectgarbage).
    - Run each collection's finalizers in the call that ran it, as
      [`specs/memory.md`](specs/memory.md#finalizers) describes (ADR-0021).
    - Store each conformance script's collection log, counted bytes included, make the runner
      compare each run with it, and describe where the logs live and how they are recorded again in
      [`04-quality.md`](04-quality.md#conformance-scripts) (ADR-0021).
    - Add `tests/conformance/gc.lua`, which builds loops, drops them, calls `collectgarbage()`, and
      prints what weak tables still hold, and the ordering scripts in `tests/extensions/gc/`.
  - Accept:
    - 100,000 dropped tables that each refer to themselves are freed by one `collectgarbage()`, and
      the heap returns to its size before.
    - No object a register, the registry, or the host can reach is ever freed, in the property test
      of the memory spec.
    - Two runs of every conformance script with a fixed hash seed give the same collection log,
      which matches the log stored for the script.
    - `gc.lua` prints its recorded output.
  - Verify: `cargo test -p lunite-vm --locked`

- [x] **M2.13 — vm: lists, tuples, and sets**
  - Note: 2026-12-02, the owner's choices (ADR-0050: element metamethods, loops in the `TFOR`
    instructions, tuples that hold `nil` as keys, and Python's messages): `==`, `<`, `<=`, and `in`
    on lists and tuples call the metamethods of their elements; a generic `for` over a collection
    runs in `TFORPREP`, `TFORCALL`, and `TFORLOOP`, with no new opcode; a tuple that holds `nil` or
    NaN can be a key; and the errors are `list index out of range`, `tuple index out of range`, and
    `unhashable type: 'list'`. As for M2.10 to M2.12, `crates/vm/tests/scripts.rs` runs
    `tests/extensions/collections.lua`, with a test-written `set`, so its `Accept` line holds before
    M2.18.
  - Note: Built on 2026-12-02 in `lunite-vm`, in `crates/vm/src/collection.rs` and
    `crates/vm/src/vm/compare.rs`, as [`specs/vm.md`](specs/vm.md#lists-tuples-and-sets) describes.
    A list or a tuple counts 56 bytes and 16 for each slot of its buffer, and a set what a table
    with its members as keys counts. Weak tables hold lists and sets weakly but tuples strongly, as
    strings, because a table must read a tuple key's hash for as long as it holds the key (ADR-0050).
    The agent chose two limits: a tuple used as a key may have at most 200 levels of tuples, the
    ADR's limit for one comparison, so comparing two keys never recurses deeper, and a list or a
    tuple holds at most 2^31 values, as a table's array part does.
  - Note: `the_instructions_later_tasks_build_are_not_run_yet` in `crates/vm/tests/interpreter.rs`
    lost its `NEWLIST` case, which this task runs; `Error::NotRunYet` stays for `FORMAT`, and for
    `JOIN` and `REPR` of a value with no text yet, until M3.8 and M2.17 (ADR-0047).
    `tests/extensions/truth.lua` gained the cases of lists, tuples, and sets that ADR-0047 left to
    this task. The stored collection logs are unchanged: only the scripts that call `set` get it.
  - Note: `cargo xtask coverage` reports 100% of lines and regions, 7,114 lines and 9,812 regions of
    `lunite-vm`, up from 6,104 and 8,551.
  - Note (from M2.12): A list, a tuple, or a set joins the loop collector as a variant of
    `Collectable` in `crates/vm/src/collector.rs`, in the order of the memory spec's table of
    arenas, after tables, with an arm in `slot_field`, `set_field`, `count`, `children`, and
    `free_object`, and its values as its references; `Heap::decrement_value` records it as a
    candidate. A weak table holds it weakly once `collectable` in `crates/vm/src/table.rs` names it.
  - Note (from M2.9): `NEWLIST`, `APPEND`, and `TUPLE` raise `Error::NotRunYet` (ADR-0046); this
    task runs them and removes the kind, its message, and its tests.
  - Note: added on 2026-11-24, when the owner chose lists, tuples, and sets beside tables
    (ADR-0025). It is listed where it is to be done, after M2.12.
  - Note (from M2.1): `TFORLOOP` stops at the first `nil`, but a generic `for` over a list, a
    tuple, or a set visits `nil` values too, so this task settles how such a loop runs, in
    `TFORCALL` and `TFORLOOP` or with an opcode of its own from byte 93 on.
  - Note (from M2.10): 2026-12-02, the owner's choice (ADR-0047): `FORMAT`, and `JOIN` and `REPR` of
    a table or a function, raise `Error::NotRunYet` until M2.17 and M3.8, so this task runs
    `NEWLIST`, `APPEND`, and `TUPLE` but leaves the kind for M3.8 to remove.
  - Depends: M2.11, M2.12
  - Do:
    - Build lists, tuples, and sets as [`specs/vm.md`](specs/vm.md#lists-tuples-and-sets) and
      [`specs/language.md`](specs/language.md#lists-tuples-and-sets-adr-0025) describe: their
      arenas and charges in [`specs/memory.md`](specs/memory.md#memory-accounting), indexing,
      `#`, `in`, `==`, the orderings, `+`, `*`, the set operators, hashing tuples by value, the
      shared metatables, `type`'s names, the generic `for` over their values, and their place in
      the loop collector.
    - Add the tuple hashing property test of [`specs/language.md`](specs/language.md#tests), and
      `tests/extensions/collections.lua`.
  - Accept:
    - A list that holds itself, dropped, is freed by one `collectgarbage()`.
    - `[1, nil, 3]` has length 3, `xs[3]` and `xs[-4]` raise the index error, and a list used as a
      key raises the unhashable error.
    - Equal tuples built apart are one key in a table and one member in a set.
    - `collections.lua` prints its written output, once M2.18 can run it.
  - Verify: `cargo test -p lunite-vm --locked`

- [x] **M2.14 — vm: errors and protected calls**
  - Note: 2026-12-02, the owner's choices (ADR-0051: M2.14's script checked in the VM's tests,
    protected calls as frames of the one loop, runtime errors kept typed, and `pcall` catching all
    but internal errors). M2.18's runner comes after this task, so `crates/vm/tests/scripts.rs` runs
    `tests/conformance/errors.lua` with test-written `pcall`, `xpcall`, `error`, and `select`, and
    `Verify` runs the VM's tests instead of the runner.
  - Note: Built on 2026-12-02 in `lunite-vm`, as [`specs/vm.md`](specs/vm.md#errors) describes.
    An error an instruction raises is `Error::Runtime`, a `RuntimeError` with its kind, a
    `Position`, and the `Variable` its message names, of a `VariableKind`; `error(v)` raises
    `Error::Value`, and `Error::ErrorInErrorHandling` is new. `crates/vm/src/vm/names.rs` ports
    PUC-Rio Lua 5.5.1's `getobjname` and `funcnamefromcode` to Lunite's instructions, and
    `crates/vm/src/vm/protect.rs` runs protected calls, message handlers, and `__close` on an error
    as frames of the loop, of three new kinds. `NativeCall::protected_call` asks for a protected
    call and `NativeCall::position` gives a caller's chunk and line, and `Heap::error_text` gives
    any error's text. `Error` is no longer `Eq`, since it can hold a float. The list of protected
    calls counts 48 bytes an entry, and the stack may hold 200 slots more while the error of an
    overflow is handled.
  - Note: PUC-Rio Lua 5.5.1's source and its `lua`, read and run on 2026-12-02, gave the behavior
    the VM follows: the message handler runs where the error was raised; an error in it calls it
    again, until 220 nested C calls give `error in error handling`; `nil` becomes
    `<no error object>` after the handler; `__close` runs after the error has left the frames, with
    the error's value, and an error in it replaces that value; an error a C function raises, such as
    `invalid key to 'next'`, or `pcall(42)`'s, has no position; and after a stack overflow the
    handler gets `ERRORSTACKSIZE`, 200 more slots. `lua` reached `C stack overflow` at 198 nested
    `pcall`s, where Lunite reaches it at 200, since `lua` runs the script inside C calls of its
    own; `errors.lua` prints the message, not the depth.
  - Note: `tests/conformance/reference/errors.out` was recorded on 2026-12-02 with the PUC-Rio Lua
    5.5.1 at `~/.local/share/lua/src/lua-5.5.1/src/lua`, through `LUNITE_PUC_LUA`, and a second
    `cargo xtask record` reported `unchanged`. It also checks the messages the note from M2.9 names:
    a numeric `for`, a `<close>` variable, a named vararg table's `n`, a call, an index, and a stack
    overflow.
  - Note: `crates/vm/tests/scripts.rs` now names each script's chunk `@` and its file name, as `lua`
    does, so the stored logs of `arithmetic.lua`, `tostring.lua`, `metamethods.lua`, and `gc.lua`
    count the names' bytes: 30, 13, 560, and 77 more, one name in each prototype. `gc.lua`'s third
    collection moved from instruction 336 to 338, since its schedule starts from the higher count;
    each frees what it freed before. The logs were recorded again with `LUNITE_RECORD_LOGS=1`,
    with `errors.log` new.
  - Note: The tests whose expectations changed, each because errors now carry their context: the
    helpers of `crates/vm/tests/collections.rs`, `interpreter.rs`, `operators.rs`, `metamethods.rs`,
    `folding.rs`, and `hostile_code.rs` that compare an error from compiled code now compare its
    `Error::kind`, and `crates/vm/tests/errors.rs` checks positions and names;
    `an_error_deep_in_a_finalizer_unwinds_its_frames_and_becomes_a_warning` expects the warning's
    position, `[string ""]:2:`; the two warning lines of `tests/extensions/gc/finalizers.out` gained
    `finalizers.lua:72:` with `(local 'missing')`, and `(metamethod '__gc')`; and
    `the_stack_stops_at_a_million_slots` in `crates/vm/src/stack.rs` checks the 200 slots after an
    overflow before it checks that the limit holds again.
  - Note: `cargo xtask coverage` reports 100% of lines and regions, 7,958 lines and 10,779 regions
    of `lunite-vm`, up from 7,114 and 9,812. The branches that only a refused allocation or a
    broken invariant could take are written as chains of `Result` combinators, as the rest of the
    crate's are, so an error whose message string can't be allocated has the value `nil` (ADR-0051).
  - Note: 2026-12-09, the owner's choices (ADR-0069: a protected call of a native function's own
    arguments, used by `pcall` and `xpcall` only): `NativeCall::protected_call_of_arguments` calls
    the arguments where they lie, as PUC-Rio's `lua_pcallk` does, with an argument as the message
    handler if one is named, so `pcall` and `xpcall` no longer push a copy of each. Before, the
    copy halved the room for arguments: `pcall(select, "#", table.unpack(t))` took at most 499,994
    values, against PUC-Rio's 999,965, and past 499,995 the copy's own overflow came before the
    protected call, so that `pcall` didn't catch it. Now `table.unpack` refuses before `pcall`
    overflows, at 999,991 values. `tests/conformance/errors.lua` calls both with 900,000
    arguments, `crates/vm/tests/errors.rs` and `crates/stdlib/tests/base.rs` check the call up to a
    full stack, and `errors.log` and `io.log` were recorded again. With its script unchanged, four
    of `errors.log`'s collections came two instructions later, with the same bytes, and the new
    lines moved the rest; `io.lua`, without the copies, no longer allocates enough for its second
    collection.
  - Note (from M2.13): A comparison of lists or tuples that waits for an element's metamethod is in
    `Vm::waiting`, with its levels in `Vm::levels`, each naming its frame's base. `unwind` drops
    those of the frames it leaves (`abandon_comparisons` in `crates/vm/src/vm/compare.rs`), so a
    `pcall` that catches an error inside such a metamethod keeps the comparisons of the frames below
    it, and goes on with them when they return (ADR-0050).
  - Note (from M2.11): 2026-12-02, the owner's choice (ADR-0048): `__close` when an error closes a
    variable moves here. `unwind` in `crates/vm/src/vm.rs` forgets the open `<close>` variables of
    the frames it leaves, in `Vm::to_close`, without calling them; PUC-Rio Lua 5.5.1 calls each with
    the error object as a second argument. `finalize` in `crates/vm/src/vm/finalizers.rs` unwinds to
    its own frames, `unwind(func, frames)`, as `pcall` will, and `Vm::call` restores
    `Vm::nested`, the count of metamethods waiting to return, as `pcall` must too. PUC-Rio names a
    metamethod in an error, as in `attempt to call a number value (metamethod '__gc')`, which this
    task adds.
  - Note (from M2.9): Runtime errors are variants of `lunite_vm::Error` with PUC-Rio's messages,
    without the `chunk:line:` before them or the variable name after them. `Vm::call` stops at an
    error, and `unwind` in `crates/vm/src/vm.rs` closes the cells of the frames it leaves and
    releases their values. A native function can't run Lua yet (ADR-0046), so `pcall` needs a way
    to call its function that leaves the interpreter's loop the one loop.
  - Depends: M2.11
  - Do:
    - Build errors as values, `<close>` on unwinding, and the variable descriptions in runtime
      messages, as [`specs/vm.md`](specs/vm.md#errors) describes.
    - Add `tests/conformance/errors.lua`, printing each message caught by `pcall`.
  - Accept:
    - Every message matches PUC-Rio's, including `(global 'x')`, `(local 'x')`, `(field 'x')`,
      `(upvalue 'x')`, and `(method 'x')`.
  - Verify: `cargo test -p lunite-vm --locked`

- [x] **M2.15 — vm: spans and hints for runtime errors**
  - Note: 2026-12-03, the owner's choice (ADR-0056: an error points at the value at fault, the VM
    gathers its hint when it leaves the script, and hosts get a `RuntimeError` with its location
    and hint). The compiler records each instruction's span as
    [`specs/compiler.md`](specs/compiler.md#spans) lists; `Position::span` and the five hints of
    `lunite_vm::Hint` are built in `crates/vm/src/vm/names.rs` and `crates/vm/src/vm/hints.rs`,
    as [`specs/vm.md`](specs/vm.md#errors) describes; and `lunite::Error::Runtime` holds a
    `RuntimeError` with `message`, `location`, and `hint`.
  - Note: The ten stored collection logs were recorded again: each starts 8 bytes higher for each
    instruction of its chunk, from 32 bytes for `hello.lua` to 11,080 for `base.lua`; every
    collection that frees an object frees the same objects after the same instruction; and only
    scheduled collections that free nothing moved or went, since the schedule counts bytes. Every
    script's output is unchanged.
  - Note: `crates/lunite/tests/hints.rs` holds 20 tests: the span of each kind of value at fault,
    and each hint with scripts that get it and near misses that get none. `cargo xtask coverage`
    reports 100% of lines and regions, 24,917 lines and 31,301 regions, of which `lunite-vm` has
    9,455 and 12,522, `lunite-compiler` 4,353 and 5,048, and `lunite` 192 and 187.
  - Note (from M2.18): `lunite::Error::Runtime` holds only the error's text, from
    `Heap::error_text`, and `convert` in `crates/lunite/src/error.rs` is the one place a VM
    error becomes the API's, so the span and the hint join it there (ADR-0055).
  - Note (from M2.14): An error an instruction raises is `Error::Runtime`, whose `RuntimeError`
    holds the kind, a `Position` with the chunk's name and the line, and the `Variable` the message
    names; both structs are `#[non_exhaustive]`, so the span goes in `Position` and the hint can go
    beside them. `describe` in `crates/vm/src/vm/names.rs` makes the context from the running
    frame's instruction, the one place that knows the span's index (ADR-0051). Hosts and tests match
    on `Error::kind`, never on the message.
  - Note: added on 2026-11-24, when the owner asked for five improvements to draft (ADR-0029). It
    is listed where it is to be done, after M2.14.
  - Note: 2026-11-24, the owner accepted ADR-0029 (runtime errors with their source line, a caret,
    and a hint).
  - Depends: M2.14, M2.18
  - Do:
    - Have the compiler record each instruction's span in its debug information, and carry the span
      and the hints of ADR-0029 in `lunite::Error`, working out each hint only when the error
      reaches the host.
  - Accept:
    - Each hint has a test with a script that triggers it and a near miss that gets none.
    - Every message in `tests/conformance/errors.lua` is unchanged.
  - Verify: `cargo test -p lunite-vm -p lunite --locked`

- [x] **M2.16 — vm: coroutines**
  - Note: 2026-12-02, the owner's choice (ADR-0053: coroutines as states the one loop switches
    between, and plain calls from native functions): `table.sort` comes in M3.10 and a native
    function couldn't call Lua, so this task builds `NativeCall::call`, and a test-written `sort`
    in `crates/vm/tests/coroutines.rs` checks the second `Accept` line. The same day the owner kept
    PUC-Rio's 200 levels of plain calls, which took 2,704 bytes of stack each in a release build and
    13,600 in a debug build on x86-64 Linux, and narrowed ADR-0028's 256 KB rule to the parser and
    the compiler.
  - Note: Built on 2026-12-02 in `crates/vm/src/vm/thread.rs` and `crates/vm/src/vm/native.rs`, as
    [`specs/vm.md`](specs/vm.md#coroutines) describes: `Heap::create_thread`, `Value::Thread`,
    `NativeCall::resume`, `NativeCall::yield_values`, `NativeCall::close_thread`,
    `NativeCall::call`, and `Vm::thread_status`. A thread counts 304 bytes, and its stack and lists
    count as the state's own. Lua 5.5.1's source in the Lua team's repository on GitHub, read on
    2026-12-02, gave the messages and `close` of the running coroutine. One intended difference
    from PUC-Rio: closing the running coroutine while a host's call, a finalizer, or a plain call
    runs inside it raises `attempt to yield across a C-call boundary`.
  - Note: `cargo xtask coverage` reports 100% of lines and regions, 8,670 lines and 11,555 regions
    of `lunite-vm`, from 7,958 and 10,779 after M2.14. `crates/vm/tests/coroutines.rs` holds 33
    tests.
  - Note (from M2.14): A protected call is a frame of the one loop (ADR-0051): `Vm::protections`
    lists them, each naming the slot of the native that asked for it, its callee's slot, the frames
    below, and how the native's call returns, and the callee, the message handler, and each
    `__close` an error calls run as frames of the kinds `Protected`, `Handler`, and `Unwind` in
    `crates/vm/src/vm.rs`. A coroutine needs its own list of protections beside its frames, so a
    yield inside `pcall` keeps them, and `Vm::catch` catches only the protections from the base the
    running call started at. `Vm::nested` counts protected calls and handlers as C calls.
  - Note (from M2.12): A thread joins the loop collector as a variant of `Collectable` in
    `crates/vm/src/collector.rs`, whose references are its stack's values, its frames' closures,
    and its open cells' slots, so that a coroutine whose function refers to the coroutine is freed
    by a collection.
  - Depends: M2.14
  - Do:
    - Build threads, `resume`, `yield`, and `close` inside the VM, and the yield rules for native
      calls, as [`specs/vm.md`](specs/vm.md#coroutines) describes. The `coroutine` library comes in
      M3.13.
  - Accept:
    - VM tests resume and yield across `pcall`, and get PUC-Rio's error for a yield across
      `table.sort`.
  - Verify: `cargo test -p lunite-vm --locked`

- [x] **M2.17 — stdlib: the base library**
  - Note: 2026-12-03, the owner's choices (ADR-0054: M2.17's scripts checked in the standard
    library's tests, `load`'s text compiled in the VM, `dofile` and `loadfile` moved to M3.16, and
    `__pairs` called by a plain call). M2.18's runner comes after this task, so
    `crates/stdlib/tests/scripts.rs` runs the three scripts, and `Verify` runs the VM's and the
    standard library's tests instead of the runner. `dofile` and `loadfile` moved to M3.16, the
    owner's choice.
  - Note: Built on 2026-12-03 in `crates/stdlib/src/base.rs` and `crates/stdlib/src/arguments.rs`,
    as [`specs/stdlib.md`](specs/stdlib.md#libraries) describes: `lunite_stdlib::open_base` puts
    every base function but `dofile` and `loadfile` in a state, with `_G`, `_VERSION`, and the
    registry's `_LOADED`. The VM gained what the library needs (ADR-0054): `Heap::object_id`, with
    the flag in the top bit of a slot's `collector` field and 32 bytes an entry; the text of
    tables, functions, and threads in `JOIN`, `REPR`, and `NativeCall::tostring`, with `__name` and
    `__tostring`; `Vm::load_text`, which compiles text with `lunite-syntax` and
    `lunite-compiler`, now dependencies of `lunite-vm`, and gives `Error::Syntax`;
    `Vm::registry`; `Vm::set_output_sink`; `Heap::metamethod` with the public `Event`;
    `Heap::is_finalizing`; `Value::from_number_text`; and `NativeCall::callee`, `called_as`,
    `index`, `truth`, `error_value`, `load_text`, `registry`, `write_output`, and `warn`.
    `Error::NotRunYet` names its work as a string, and `Error::TostringNotString` is new.
  - Note: PUC-Rio Lua 5.5.1's `lbaselib.c` and `lauxlib.c`, read on 2026-12-03, and its `lua`, run
    the same day, gave each argument check and message. `tests/conformance/reference/base.out` was
    recorded on 2026-12-03 with the PUC-Rio Lua 5.5.1 at `~/.local/share/lua/src/lua-5.5.1/src/lua`,
    through `LUNITE_PUC_LUA`. `lua` runs the main chunk under a message handler that `load`'s
    protected parser inherits, so an error a reader raises, and `C stack overflow`, came back with
    a traceback; `base.lua` and its twin call those `load`s inside `pcall`, which runs without the
    handler.
  - Note: The tests whose expectations changed, each because this task builds what they checked
    was missing: `the_instructions_later_tasks_build_are_not_run_yet` in
    `crates/vm/tests/interpreter.rs` became `the_work_later_tasks_build_is_not_run_yet`, which
    expects `Error::NotRunYet` for `FORMAT` and the text of a list or a tuple, and
    `an_f_string_names_a_table_or_a_function_by_its_object_id` expects the text of the table and
    the function its old cases raised errors for (ADR-0047, the owner's choice that M2.17 builds
    them); `the_interpreter_s_own_errors_name_what_went_wrong` in `crates/vm/src/error.rs` checks
    `NotRunYet`'s text with a string; and the two `take_live` tests in `crates/vm/src/arena.rs`
    also check the ID flag it returns.
  - Note: `cargo xtask coverage` reports 100% of lines and regions: 9,090 lines and 12,053 regions
    of `lunite-vm`, from 8,670 and 11,555 after M2.16, and 625 and 927 of `lunite-stdlib`.
    `crates/vm/tests/library.rs` holds 13 tests, and `crates/stdlib/tests/base.rs` 20.
  - Note (from M2.14): `pcall` and `xpcall` push their callee and its arguments and call
    `NativeCall::protected_call`, with the handler for `xpcall`; `error` raises `Error::Value`, with
    `NativeCall::position(level)` and `: ` before a string, as `luaB_error` does; and the argument
    errors take `position(1)`, as `luaL_argerror` does through `luaL_error`.
    `crates/vm/tests/scripts.rs` and `crates/vm/tests/errors.rs` have test-written versions without
    argument checks, so `pcall()`'s `bad argument #1 to 'pcall' (value expected)` and `xpcall`'s for
    a handler that isn't a function are this task's (ADR-0051). A native function still can't call
    Lua and go on afterward, so `assert` with `__bool` and `tostring` with `__tostring` need a way
    to: a continuation through a protected call, or plain calls from natives, which this task
    settles.
  - Note (from M2.16): plain calls settle it: `NativeCall::call(function, arguments)` returns the
    results, as counted references the native owns, or the error, which the native returns, so the
    protected call that catches it closes the `<close>` variables of the frames it stopped
    (ADR-0053). A yield inside one raises `attempt to yield across a C-call boundary`.
  - Note (from M2.13): `Value::type_name` gives `"list"`, `"tuple"`, and `"set"`. `setmetatable` on
    a collection raises an error (ADR-0026), while `Heap::set_metatable` on one sets its type's
    shared metatable, which M3.11's libraries use. `JOIN` and `REPR` of a list, a tuple, or a set
    raise `Error::NotRunYet` until `tostring` writes them (M3.11). The base functions `list`,
    `tuple`, and `set` come in M3.11; `crates/vm/tests/scripts.rs` and
    `crates/vm/tests/collections.rs` have a test-written `set` over `Heap::create_set` and
    `Heap::set_add`.
  - Note (from M2.12): `collectgarbage`'s options are operations on `Heap`: `collect` (which
    returns `false`, and so `collectgarbage` `fail`, inside a finalizer), `bytes` divided by 1,024
    for `"count"`, `set_automatic` and `is_automatic`, `set_collector_mode`, and
    `collector_param` and `set_collector_param` with `CollectorParam`; the finalizers a collection
    queues run at the safe point after the call. `crates/vm/tests/scripts.rs` has a test-written
    `collectgarbage` over them, without argument checks.
  - Note (from M2.11): 2026-12-02, the owner's choice (ADR-0048): `__tostring`, `__name`,
    `__metatable`, and `__pairs` move here, with `tostring`, `getmetatable`, `setmetatable`, and
    `pairs`. `Heap::set_metatable` and `Heap::metatable` do what `lua_setmetatable` and
    `lua_getmetatable` do, and `crates/vm/tests/scripts.rs` has test-written versions of these and
    of `rawget`, `rawset`, `rawequal`, `rawlen`, `next`, `type`, and `collectgarbage`, without
    argument checks. `warn` writes to the sink of `Vm::set_warning_sink` (ADR-0048). `Heap::truth`
    returns `None` for a table whose `__bool` decides, so `assert` needs to call Lua (M2.14).
  - Note (from M2.9): A native function is a `lunite_vm::NativeFunction`,
    `fn(&mut NativeCall<'_>) -> Result<(), Error>`, which `Heap::create_native` makes. It reads its
    arguments, borrowed, from `NativeCall::arguments` and pushes its results, counted references, with
    `NativeCall::push`; it holds no captured values and can't call Lua yet (ADR-0046).
  - Note (from M2.10): 2026-12-02, the owner's choice (ADR-0047): `JOIN` and `REPR` run on `nil`,
    booleans, numbers, and strings, and raise `Error::NotRunYet` for every other value until this
    task, which writes those values as `tostring` does, with object IDs. `Value::to_number_text`
    in `crates/vm/src/value.rs` gives the text `tostring` gives for a number, with PUC-Rio's rules,
    and `Heap::truth` the truth `assert` tests.
  - Depends: M2.14
  - Do:
    - Build the base library of [`specs/stdlib.md`](specs/stdlib.md#libraries), with the argument
      checks shared by every library, which convert nothing between strings and numbers, and with
      `select` and `ipairs` counting from 0, as
      [`specs/stdlib.md`](specs/stdlib.md#arguments-and-errors) describes.
    - Assign object IDs as [`specs/memory.md`](specs/memory.md#object-ids) describes, and print
      them from `tostring` and `print` in the formats of
      [`specs/stdlib.md`](specs/stdlib.md#object-ids-in-output) (ADR-0019).
    - Add `tests/conformance/base.lua`, `tests/extensions/object_ids.lua`, and
      `tests/extensions/positions.lua` for `select` and `ipairs`.
  - Accept:
    - Every base function, and each of its argument errors, prints its recorded output.
    - `positions.lua` prints its written output, and a numeric string passed where a base function
      takes a number raises the wrong-type error.
    - `object_ids.lua` prints its written output, and no `tostring` result contains an address.
  - Verify: `cargo test -p lunite-vm -p lunite-stdlib --locked`

- [x] **M2.18 — lunite: a minimal embedding API and the conformance runner**
  - Note: 2026-12-03, the owner's choices (ADR-0055: every script runs through the embedding API
    with the real base library, `set` is built ahead of M3.11, hosts can read the collection log,
    and the runner writes warnings into the output as `lua -W` writes them). The base function
    `set` moved here from M3.11, and `crates/vm/tests/scripts.rs` and
    `crates/stdlib/tests/scripts.rs` were removed, the owner's choices, since the runner runs every
    script they ran and only one setup can match a stored log.
  - Note: Built on 2026-12-03 in `crates/lunite/src/`, as
    [`specs/lunite.md`](specs/lunite.md#the-minimal-api) describes: `Lua::new` with
    `Options::hash_seed`, `Lua::set_output_sink`, `Lua::set_warning_sink`,
    `Lua::record_collections`, `Lua::collections`, `Lua::load`, `Chunk::name`, `Chunk::exec`,
    `Chunk::eval`, `Value`, `FromLua`, and `Error`, and `set` in `crates/stdlib/src/base.rs`.
    `crates/lunite/tests/` holds the runner, `conformance.rs`, with 11 tests; `api.rs`, with 21;
    and `numeric_for.rs`, with 4.
    Each of the 10 conformance and 10 extension scripts runs twice; the 10 extension scripts were
    checked through the base library first on 2026-12-03, and all but `collections.lua` and
    `truth.lua`, which needed `set`, printed their written output.
  - Note: The logs of all ten conformance scripts were recorded on 2026-12-03, four of them for the
    first time. In the six stored before, every collection a script asks for runs at the same
    instruction and frees the same objects; the bytes are the base library's more, the registry and
    `_LOADED` take two more table slots, so `gc.lua`'s tables are two slots higher, and the
    collections the schedule runs by allocation count move with the bytes. The real `print` makes a
    string of each argument, which the test-written one didn't, so `tostring.log` holds 8 such
    collections where it held 1. Every log starts with a collection at instruction 1, because a
    `Vm` starts its schedule before `open_base` allocates the library.
  - Note: The tests whose code changed, each with what it expects unchanged:
    `assert_tests_truth_by_python_s_rule`, `a_collection_and_a_coroutine_are_named_by_type`, and
    `raw_access_refuses_an_unhashable_key` in `crates/stdlib/tests/base.rs` call the base
    library's `set` with a list, `set([1])`, where the test's own `set` took its members as
    arguments, `set(1)`, and the test's own `set` is gone (ADR-0055).
  - Note: `cargo xtask coverage` reports 100% of lines and regions: 162 lines and 164 regions of
    `lunite`, 681 and 998 of `lunite-stdlib`, from 625 and 927 after M2.17, and 9,090 and
    12,053 of `lunite-vm`, as after M2.17. Only the deleted `crates/vm/tests/scripts.rs` had
    reached `Heap::collect` inside a finalizer, which the base library's `collectgarbage` never
    calls there, so `a_collection_asked_for_inside_a_finalizer_runs_nothing` in
    `crates/vm/tests/collector.rs` is new.
  - Note: ADR-0044's follow-up names `tests/conformance/compile_errors.lua` and the extension
    scripts of the scoping rules for this runner, but no task writes them yet; the runner runs
    them once they exist.
  - Note (from M2.17): `lunite_stdlib::open_base` puts the base library in a `Vm`, and
    `Vm::load_text(source, chunk, env)` compiles text with PUC-Rio's message for the first error in
    `Error::Syntax`, so `Lua::load` builds on it (ADR-0054). `print` writes to the sink of
    `Vm::set_output_sink`, a piece at a time, and `warn` to the warning sink, control messages
    included. `crates/stdlib/tests/scripts.rs` runs `tests/conformance/base.lua`,
    `tests/extensions/object_ids.lua`, and `tests/extensions/positions.lua`, names each chunk `@`
    and its file name with `load_text`, keeps warnings out of the output, as `lua` writes them to
    standard error, and checks that no output holds an address; the runner takes those over.
  - Note (from M2.14): `crates/vm/tests/scripts.rs` runs `tests/conformance/errors.lua` with
    test-written `pcall`, `xpcall`, `error`, and `select`, which only that script gets, and names
    each script's chunk `@` and its file name, as `lua` does, so that messages name `errors.lua`;
    the stored logs count those names' bytes (ADR-0051). An `Error::Value` that reaches the host
    holds a counted reference the host releases.
  - Note (from M2.13): `crates/vm/tests/scripts.rs` runs `tests/extensions/collections.lua`, and the
    cases of lists, tuples, and sets in `tests/extensions/truth.lua`, with a test-written `set` that
    only those two scripts get, so the stored logs keep their bytes (ADR-0050).
  - Note (from M2.12): `crates/vm/tests/scripts.rs` also runs `tests/conformance/gc.lua`,
    `tests/extensions/gc/order.lua`, and `tests/extensions/gc/resurrected.lua`, each twice with
    seed 0, and compares each conformance script's collection log with the one stored in
    `tests/conformance/logs/`, written again with `LUNITE_RECORD_LOGS=1` (ADR-0049). The stored
    logs hold the instructions of that test's own setup, so the runner records every conformance
    script's log again, as [`04-quality.md`](04-quality.md#collection-logs) describes.
  - Note (from M2.9): `Vm::load` takes a main prototype, puts it in the heap, and gives the chunk
    the state's table of globals as its first upvalue, `_ENV`. `Vm::call` returns each result as a
    counted reference that the caller releases.
  - Note (from M2.7): `compile` leaves `debug.source` empty in every prototype, because nothing it
    takes names the chunk, so `load` sets the chunk's name in each.
  - Note (from M1.8): `Lua::load` passes its source limit to `lex` as a `lunite_syntax::Limits`.
    For `ParseErrorKind::NestingTooDeep`, `load` returns `C stack overflow` with no chunk name or
    line before it, as PUC-Rio's `load` does for this error, which `lstate.c` raises.
  - Note (from M2.10): Until this runner runs them, `crates/vm/tests/scripts.rs` runs
    `tests/conformance/arithmetic.lua`, `tests/conformance/tostring.lua`,
    `tests/extensions/operators.lua`, and `tests/extensions/truth.lua` through `Vm`, with a `print`
    of its own that writes `nil`, booleans, numbers, and strings (ADR-0047).
  - Note (from M2.11): It also runs `tests/conformance/metamethods.lua`,
    `tests/extensions/metamethods.lua`, and the scripts in `tests/extensions/gc/` (ADR-0048). It
    drops the state before it compares the output, so that the finalizers a dropped state runs
    print, and writes each warning to the output as `Lua warning: `, the warning, and a line feed,
    as `lua` writes one to standard error. The runner settles where warnings go.
  - Depends: M2.12, M2.13, M2.17
  - Note: 2026-11-24, the owner accepted ADR-0034 (handles with no lifetime, checked against their
    state), which sets the shape of every handle.
  - Note (from M0.5): `cargo xtask record` runs each twin with an empty standard input, so the
    runner should give each Lunite script an empty standard input too.
  - Note (from M1.2): `tests/conformance/lexer.lua` uses only `print` and operators, so it runs on
    the base library of M2.17. Its twin is the same script, as it uses no syntax Lunite changes.
  - Note (from M2.4): `tests/conformance/length.lua` uses only `print`, operators, constructors,
    and numeric `for` loops. Until the runner runs it, `crates/vm/tests/tables.rs` builds its
    tables through the heap's API and compares each `#` with `length.out`.
  - Do:
    - Build `Lua::new`, `Lua::load`, and `exec` and `eval` for `nil`, booleans, numbers, and strings, as
      [`specs/lunite.md`](specs/lunite.md) sketches.
    - Build the conformance runner in `crates/lunite/tests/conformance.rs`, as
      [`04-quality.md`](04-quality.md#conformance-scripts) describes, pairing each script with its
      twin's `.out` file.
    - Add the numeric `for` property test of [`specs/language.md`](specs/language.md#tests).
  - Accept:
    - Every script in `tests/conformance/` prints its recorded output, and every script in
      `tests/extensions/` its written output.
    - A script without a twin, or a twin without a script, fails the runner.
    - Generated numeric `for` loops run as Python's `range` does, including `for i = 3, 0, -1 do`,
      which visits 3, 2, and 1.
  - Verify: `cargo test -p lunite --test conformance --locked`;
    `cargo test -p lunite --locked`

- [x] **M2.19 — cli: `lunite run`**
  - Note (from M2.18): `Lua::new`, `Lua::load(source).name(format!("@{file}")).exec()`, and
    `Lua::set_output_sink` and `Lua::set_warning_sink` give `run` what it needs. The conformance
    runner writes warnings into the output, starting on, but `lua` writes them to standard error and
    starts with them off unless `-W` turns them on, which `run` should follow (ADR-0055).
  - Note (from M1.10): `args::parse` in `crates/cli/src/args.rs` reads the command line into a
    `Command` enum, which the `run` command joins as a new variant. The arguments after its script
    go to the script, so the rule of `parse` that reads any argument after `--` as the file doesn't
    fit it. Each command returns a `Report`, its status and its text for standard error, which
    `main.rs` writes once standard output is flushed.
  - Note: 2026-12-03, the owner's choice (ADR-0057: `Chunk::args` gives a chunk its arguments, and
    `run` builds `arg` with a chunk of its own). The minimal API that the note from M2.18 names
    couldn't set `arg` or `...`: it has no tables, and it ran a chunk with no arguments.
  - Note: Built on 2026-12-03 in `crates/cli/src/run.rs`, as
    [`specs/cli.md`](specs/cli.md#lunite-run) describes, with `-W` and `Script` in
    `crates/cli/src/args.rs` and `Chunk::args` in `crates/lunite/src/lua.rs`.
    `crates/cli/tests/run.rs` holds the binary pass,
    `every_conformance_script_prints_what_puc_rio_printed_for_its_twin`, and 18 more tests;
    `tests/cli.rs` gained three and `crates/lunite/tests/api.rs` four. `run` with no script is
    the usage error `no script to run` until M4.6.
  - Note: A write to standard output that fails ends the binary at once, with status 2, from the
    output sink, because the minimal API gives a sink no way to stop the script (ADR-0057).
  - Depends: M2.18
  - Do:
    - Build `lunite run <script> [args...]`, with the `arg` table set as PUC-Rio's `lua` sets it.
  - Accept:
    - The conformance runner's binary pass prints every script's recorded output.
  - Verify: `cargo test -p lunite-cli --locked`

- [x] **M2.20 — cli: runtime errors with their source line, a caret, and a hint**
  - Note: added on 2026-11-24 with M2.15 (ADR-0029).
  - Note: Built on 2026-12-03 in `failure` in `crates/cli/src/run.rs` and `render_runtime` in
    `crates/cli/src/text.rs`, as [`specs/diagnostics.md`](specs/diagnostics.md#the-text-format)
    describes. After the message come ` --> ` with the file, line, and column of the span's start,
    the source line with carets, and `= hint:` with the hint, laid out as `rustc` lays out its
    notes. `render` and `render_runtime` share `excerpt`, which writes the source line and its
    carets, so both cut and escape a hostile line alike.
  - Note: The line and column come from a line map of the code that `run` loads, after a byte order
    mark and a `#` line, so a byte order mark takes no column, where `parse`, which maps the whole
    file, counts its three bytes. Only an error whose `Location::chunk` is the script's chunk name
    shows a source line; one in a chunk the script loaded with `load` shows its message and its hint
    alone, and one in a chunk loaded under the script's own name can't be told apart
    ([`specs/cli.md`](specs/cli.md#lunite-run)).
  - Note: `prints_a_runtime_error_after_the_output_and_exits_with_status_1` in
    `crates/cli/tests/run.rs` now expects the place and the source line after the same message, as
    this task asks. Six end-to-end tests there and seven unit tests in `crates/cli/src/text.rs` are
    new, among them `points_at_a_misspelled_name_with_carets_and_a_hint`, this task's `Accept`
    check.
  - Note: `cargo xtask coverage` reports 100% of lines and regions: 1,078 lines and 1,302 regions of
    `lunite-cli`, whose binary the end-to-end tests run, and 25,321 lines and 31,790 regions in
    all.
  - Note (from M2.15): `lunite::Error::Runtime` holds a `RuntimeError`, whose `location` gives
    the chunk's name as `Chunk::name` took it, such as `@main.lua`, the line, and the byte offsets
    `start` and `end` of the span in that chunk's source, and whose `hint` is the hint's text, such
    as ``did you mean `print`?``. `pirnt("hi")` points at `pirnt`. An error that `error` or a library
    function raised has neither, so `run` prints its message alone (ADR-0056).
  - Note (from M1.10): `text::render` in `crates/cli/src/text.rs` writes a `Diagnostic` in the text
    format, with the source line cut to 100 bytes and its control characters escaped. A runtime
    error isn't a `Diagnostic`, so it needs the part of `render` after the first line on its own.
  - Note (from M2.19): `run::run` in `crates/cli/src/run.rs` loads the code from where `code` says
    it starts, after a byte order mark and a `#` first line, so a `RuntimeError`'s `start` and
    `end` count from there: take the source line from that slice, whose line numbers are the
    file's. A script's error, or its syntax error, goes into the `Report` as `lunite: ` and the
    `Error`'s `Display`, from the `Err` arm of the `match` in `run::run`.
  - Depends: M2.15, M2.19
  - Do:
    - Print runtime errors from `lunite run` in the text format of
      [`specs/diagnostics.md`](specs/diagnostics.md#output-formats).
  - Accept:
    - A script that calls `pirnt` prints its line with carets under `pirnt` and
      "did you mean `print`?", and exits with 1.
  - Verify: `cargo test -p lunite-cli --locked`

- [x] **M2.21 — fuzz: the compiler target**
  - Note: 2026-12-03, the user's choice: the task is split, and its title, `Do`, `Accept`, and
    `Verify` lines now cover the `compiler` target alone. It was "fuzz: compiler and interpreter
    targets", which ran generated programs under memory and instruction limits, but the VM has
    neither limit until M3.5 (vm: limits), and `generate_program` writes `while`, `repeat`, and
    `goto` loops, so every program that loops forever would be reported as a hang. M3.6 builds
    the `interpreter` target once M3.5 has built the limits.
  - Note: built on 2026-12-03 in `fuzz/src/compiler.rs`, as the `compiler` entry of `TARGETS`,
    after `parser`. The checks live in the fuzzer because the crate map gives `lunite-testkit`
    no dependencies, and `lunite-fuzz` now depends on `lunite-bytecode` and `lunite-vm`
    too. The target loads each input with `Vm::with_seed(0)` and `Vm::load_text`, as the chunk
    `=fuzz`. Its rules are listed in [`04-quality.md`](04-quality.md#the-projects-own-test-tools).
  - Note: `fuzz/corpus/compiler/` holds six sources. Four sit at the compiler's limits: 200
    locals, 255 upvalues, 255 registers, and a return of 254 values. One item more in each gives
    PUC-Rio's limit error. The other two hold constructors and an f-string long enough that
    `SETLIST`, `APPEND`, and `JOIN` take their parts in more than one batch, and the statements
    that control flow. The 37 unit tests in `fuzz/src/compiler.rs`
    pass sources that compile to every opcode but `LOADKX`, 200 generated programs, and a
    prototype built by hand. They also fail 32 prototypes built by hand, one for each way to
    break a rule. Three tests changed because a target was added:
    `lists_the_lexer_the_parser_and_the_compiler` in `fuzz/src/target.rs` and
    `lists_the_lexer_parser_and_compiler_targets_and_leaves_out_the_fixtures` in
    `fuzz/tests/fuzzer.rs` now expect `compiler` after `parser`, and
    `prints_usage_and_exits_with_status_2_without_a_command` expects its line of the usage.
  - Note: one million runs from seed 0 took 8 to 12 minutes in a debug build on x86-64 Linux, on
    an Intel Core i7-11800H. Three campaigns on 2026-12-03 each stopped at one false hang, a run
    past the 1,000 ms limit (runs 389,359, 886,275, and 601,012). Each input replayed in under
    60 ms, its batch of 1,000 inputs in under 2 s, and the shrinker never shrank one. The first
    ran beside workspace-wide `cargo clippy` and `cargo doc`. The other two ran while 6 GB sat in
    swap on the same encrypted NVMe drive as `/tmp`, which is ext4. The likely cause: the runner
    times each input by the growth of a progress file in the system's temporary folder, and on
    ext4 a write that grows a file can wait for the journal's commit, which a busy disk can hold
    up for over a second. With `TMPDIR` set to `/run/user/1000`, a tmpfs folder in memory, the
    `Verify` command passed all million runs, though the disk stalled more than in the failed
    runs. The three saved inputs were false, and were deleted.
  - Note: `cargo xtask coverage` reports 100% of lines and regions: 2,389 lines and 2,932 regions
    of `lunite-fuzz`, and 25,902 lines and 32,521 regions in all.
  - Note (from M1.9): A target names its generator in `TARGETS` in `fuzz/src/target.rs`, as
    `generate: Some(generate_program)`, and `fuzz/src/generate.rs` then makes about a third of its
    inputs valid programs, a third edited programs, and a third mutated corpus inputs. The targets
    in `fuzz/src/syntax.rs` read each input under `Limits::default()` and fail it through one
    `check` function, so they hold no branch that only a bug could take, which keeps coverage at
    100%. `generate_program` writes only valid syntax: it calls and indexes its names `a`, `b`,
    `nonlocal`, and `c` whatever they hold, so a program it writes may raise an error when it runs.
  - Depends: M1.9, M2.18
  - Do:
    - Add the `compiler` target, which compiles generated programs and checks each prototype
      against the rules of the verifier in [`specs/bytecode.md`](specs/bytecode.md#verifier), each
      span against the input, and that `Vm::load_text` loads exactly the inputs that compile.
  - Accept:
    - One million runs of the `compiler` target from seed 0 find no crash.
  - Verify: `cargo xtask fuzz compiler --seed 0 --runs 1000000` (expect no new saved input)

**Exit criteria (M2):** A person ports a few real Lua 5.5 scripts that use only the base library
to Lunite, runs them with `lunite run`, and their output matches what `lua` prints for the
originals.

---

## M3 — Embed Lunite with the full standard library and a sandbox

**Goal:** A Rust program embeds Lunite, registers its own functions and types, runs untrusted
scripts within limits, and gets every standard library it grants.

- [x] **M3.1 — lunite: the full embedding API**
  - Note: 2026-12-04, the owner's choices (ADR-0058: a state stays on one thread, limits move to
    M3.5, and userdata gets a task of its own): `Lua` and its handles aren't `Send`; `Limits`,
    `Options`' limits, and `Lua::set_limits` moved to M3.5, and `UserData` to M3.2.
  - Note: Built on 2026-12-04. `crates/lunite/src/` holds `state.rs` (`State`, `Context`, and
    the queue of dropped handles), `handle.rs` (the handles, `Table::raw_get`, `Table::raw_set`,
    and `Function::call`), `value.rs`, `collections.rs`, `multi.rs`, `function.rs` (Rust
    functions), `error.rs`, and `lua.rs`. Every operation of a handle takes the state it runs in,
    `&mut Lua` or a Rust function's `&mut Context`, because a running script has the VM borrowed;
    a dropped handle's object is released at the state's next operation, or as a Rust function
    returns. [`specs/lunite.md`](specs/lunite.md#the-api-as-m31-built-it) lists the names
    the code settled.
  - Note: `Heap::create_native_closure` in `crates/vm/src/function.rs` keeps a Rust closure in a
    native function's slot through an `Rc`, so the slot's 24-byte charge and the stored collection
    logs don't change. `lunite_stdlib::argument_error` is public, for Rust functions' argument
    errors. Strings still cross as copies of their bytes, so no `LuaString` handle exists, which
    the spec's open questions ask about. `Error::Runtime` boxes its `RuntimeError`, whose variant
    takes at least 176 bytes, past the 128 that Clippy's `result_large_err` allows.
  - Note: `crates/lunite/tests/api.rs`'s `a_result_the_minimal_value_can_t_hold_fails_to_convert`,
    which expected a table result to fail with `to: "Value"`, became
    `a_result_of_each_object_type_gives_its_handle_and_no_number`, as this task's change in
    behavior asks. `tests/handles.rs` (17 tests), `tests/conversions.rs` (15), and
    `tests/functions.rs` (12) are new, and `crates/vm/tests/interpreter.rs` checks native closures.
    Coverage stays at 100% of lines and regions; `lunite` counts 958 lines and 1,092 regions.
  - Note: The loop collector's schedule still starts before the base library opens, so every
    state's first chunk runs a collection that frees nothing at its first instruction, as M2.15's
    note says. Restarting the schedule after the libraries open would change every stored
    collection log, so `Options::gc` sets only the pause and `automatic`.
  - Note (from M2.18): The minimal API owns its `Vm` in `Lua` and takes `&mut self`, and its
    `Value` holds a copy of a string's bytes, so it has no handles: ADR-0034's handles start here.
    `FromLua::from_lua` takes a `Value` alone; `Chunk::eval` fails with `to: "Value"` for a table, a
    function, a collection, or a thread. `Error` has `Syntax`, `Runtime`, and `FromLua`, each
    `Runtime` holding only the text of the VM's error, so an internal error or `not enough memory`
    reaches the host as a runtime error until this task gives errors their kinds (ADR-0055).
  - Note (from M2.15): `Error::Runtime` now holds a `lunite::RuntimeError`, a
    `#[non_exhaustive]` struct of the `message`, the `location`, and the `hint`, so the kind and
    the Lua value can join it as fields (ADR-0056). The VM gathers a hint only when no protected
    call, coroutine, or finalizer runs, in `describe` in `crates/vm/src/vm/names.rs`.
    `Lua::new` opens the base library after `Vm::new` starts the loop collector's schedule, so the
    first instruction of every state's first chunk runs a collection that frees nothing;
    `Options::gc` could restart the schedule after the libraries open.
  - Note (from M2.14): `lunite::Error` carries the VM's `Error::kind` and, for a runtime error,
    its `Position` and `Variable`; an `Error::Value` holds a counted Lua value, which the API turns
    into a handle the host owns. `Heap::error_text` gives any error's text as `lua` writes it
    (ADR-0051).
  - Note (from M2.12): `Lua::collect` is `Vm::collect`, which runs the finalizers that wait, a
    collection, and the finalizers it queued. `Options`' `pause` is
    `Heap::set_collector_param(CollectorParam::Pause, ..)` and its `automatic`
    `Heap::set_automatic`. A userdata joins the loop collector as a variant of `Collectable`.
  - Note (from M2.11): `Vm::set_warning_sink` takes the host's warning sink (ADR-0048), which
    `lunite` gives hosts. A userdata takes `__gc` and `__bool` as a table does, so
    `Heap::set_metatable` marks one and `Heap::decide` tests one.
  - Depends: M2.18
  - Decide first: whether `Lua` implements `Send`, as [`specs/lunite.md`](specs/lunite.md#open-questions)
    describes.
  - Do:
    - Build values tied to their state, `IntoLua` and `FromLua`, with `Vec` and `HashSet`
      converting to lists and sets (ADR-0026), Rust functions, the registry, `Lua::collect`, the
      collector's options and `hash_seed`, and `Error`, then update the spec with the names the
      code settled.
  - Accept:
    - `Lua::collect` frees a loop the host dropped, and never a value the host still holds.
    - Using a value after its state is dropped returns `Error::StateDropped` (ADR-0034).
    - Using a value with another state returns an error.
  - Verify: `cargo test -p lunite --locked`

- [x] **M3.2 — lunite: userdata**
  - Note: added on 2026-12-04, the owner's choice, when M3.1 was split (ADR-0058: a state stays on
    one thread, limits move to M3.5, and userdata gets a task of its own). It is listed where it is
    to be done, after M3.1 and before M3.3, whose `Api` registers userdata types.
  - Note (from M3.1): A handle type is one line of the `handle!` macro in
    `crates/lunite/src/handle.rs`, with a variant of `lunite::Value` and arms in
    `Value::from_owned` and `Value::to_counted` in `crates/lunite/src/value.rs`. A userdata's
    methods can be native closures, as Rust functions are: `Heap::create_native_closure` in
    `crates/vm/src/function.rs` keeps a closure in a native function's 24-byte slot through an `Rc`,
    and `run` in `crates/lunite/src/function.rs` converts a call's arguments and results.
  - Note (from M2.12): A userdata joins the loop collector as a variant of `Collectable`, and
    `lunite_vm::Value` stays `#[non_exhaustive]` until its variant joins.
  - Note (from M2.11): A userdata takes `__gc` and `__bool` as a table does, so
    `Heap::set_metatable` marks one and `Heap::decide` tests one.
  - Note: Built on 2026-12-04. `crates/vm/src/userdata.rs` holds the VM's side:
    `Heap::create_userdata`, which takes the Rust value as an `Rc<dyn Any>` and a number of user
    values fixed for the userdata's life, as in Lua 5.5, and `Heap::userdata`, `Heap::user_value`,
    and `Heap::set_user_value`. A userdata counts 64 bytes and 16 for each user value, and the Rust
    value isn't counted. `lunite_vm::Value::Userdata` and `Collectable::Userdata` joined, and
    the heap's list of marks for finalization names a table or a userdata (`Marked` in
    `crates/vm/src/meta.rs`). `lunite_vm::Value` stays `#[non_exhaustive]`, because classes and
    instances join it once ADR-0007 settles how `type` reports them. The heap and the collector
    free userdata after cells and before threads; weak tables hold userdata weakly; and `__eq` runs
    for two userdata, never for a userdata and a table.
  - Note: `crates/lunite/src/userdata.rs` holds `UserData`, `UserDataMethods`, `UserDataRef`,
    and `MetaMethod`, which is `lunite_vm::Event`. Each state builds a type's metatable the first
    time it makes a value of the type, and keeps it by `TypeId` beside the queue of dropped handles;
    its `__index` and `__newindex` are Rust functions that try the fields, then the methods, then
    the type's own `__index` or `__newindex`. `Error::Borrowed` is new, for a Rust value borrowed
    while a method holds it. `crates/lunite/src/function.rs` makes a Rust function in two steps,
    `raw` and `create_raw`, so a type's methods exist before a state does.
    [`specs/lunite.md`](specs/lunite.md#userdata-as-m32-built-it) lists what the code
    settled.
  - Note: `crates/vm/tests/userdata.rs` (17 tests) and `crates/lunite/tests/userdata.rs` (16) are
    new, and no existing test changed. Coverage stays at 100% of lines and regions: `lunite`
    counts 1,301 lines and 1,504 regions, and `lunite-vm` 9,627 lines and 12,711 regions.
  - Depends: M3.1
  - Do:
    - Add userdata to the VM, as [`specs/memory.md`](specs/memory.md#objects-and-arenas) lists it:
      its value, arena, and charge, its user values and metatable, its place in the loop collector,
      weak tables, and finalizers, and `type` and `tostring` as for a table (ADR-0019).
    - Build `UserData`, which makes a Rust type a userdata with methods, fields, and metamethods,
      and `UserDataRef`, as [`specs/lunite.md`](specs/lunite.md#the-api) describes.
  - Accept:
    - A script calls a userdata's methods, reads and writes its fields, and uses its metamethods,
      and `type` gives `userdata`.
    - `Lua::collect` frees a loop through a userdata's user values that the host dropped, and runs
      its `__gc` once.
  - Verify: `cargo test -p lunite-vm --locked`; `cargo test -p lunite --locked`

- [x] **M3.3 — lunite: the host's API described once**
  - Note: added on 2026-11-24, when the owner asked for four embedding improvements to draft
    (ADR-0035). It is listed where it is to be done, after M3.1.
  - Note: 2026-11-24, the owner accepted ADR-0035 (the host's API described once).
  - Note: 2026-12-04, the owner's choice (ADR-0058): userdata moved from M3.1 to M3.2, so this
    task depends on M3.2 too.
  - Note (from M3.1): A Rust function's argument error names the Rust type, as
    `Error::FromLua`'s `to` does, such as `bad argument #1 to 'greet' (String expected, got
    number)`; `TypeInfo` could name the Lunite type instead. `FromLua` and `IntoLua` are
    implemented in `crates/lunite/src/value.rs`, `collections.rs`, and `handle.rs`.
  - Note (from M3.2): `UserDataMethods` in `crates/lunite/src/userdata.rs` keeps a userdata
    type's methods, getters, setters, and metamethods by name, so an `Api` can keep each one's doc
    comment and parameter names beside it. A method called on another value names the type's
    `UserData::NAME`, and a userdata of another type as `userdata`, not its `__name`, because
    `Error::FromLua` names types with a `&'static str`; `TypeInfo` could name both.
  - Note: 2026-12-04, the owner's choices, asked before the work began: `TypeInfo` is a
    supertrait of `FromLua` and `IntoLua`, and `TypeInfoMulti` of `FromLuaMulti` and
    `IntoLuaMulti`, so every conversion has its Lunite type; installing a userdata type builds
    its metatable in the state and sets no global, so a constructor such as `Point.new` goes in a
    module; and the doc comments and parameter names of a userdata type's methods and fields are
    left to M12.7.
  - Note: Built on 2026-12-04. `crates/lunite/src/type_info.rs` holds `Type`, whose `Display`
    writes a type annotation, `Types`, `TypeInfo`, and `TypeInfoMulti`;
    `crates/lunite/src/api.rs` holds `Api`, `Item`, `ItemKind`, and `Signature`; and
    `Lua::install` is in `lua.rs`. A handle
    to a list or a set is `list<any>` or `set<any>`, a tuple is `tuple`, and `Option<T>` is `T`
    when `T` already holds `nil`. `Api` has `constant` too, as ADR-0035 lists constants, and an item
    with the name of an earlier one replaces it. One `Api` installs in any number of states, whose
    functions share each Rust closure through an `Rc`.
    [`specs/lunite.md`](specs/lunite.md#the-hosts-api-as-m33-built-it) lists what the code
    settled.
  - Note: A Rust function's argument error still names the Rust type, as in
    `bad argument #1 to 'greet' (String expected, got number)`. `TypeInfo` could name the
    Lunite type instead, as PUC-Rio's `luaL_checklstring` writes `string expected`, but that
    changes the messages scripts see, so no task does it yet.
  - Note: `crates/lunite/tests/install.rs` (12 tests) and `tests/type_info.rs` (7) are new, and a
    unit test in `crates/lunite/src/userdata.rs` checks a method's types. The `Even` type in
    `tests/functions.rs` gained the `TypeInfo` impl that the supertrait requires, and no assertion
    changed. Coverage stays at 100% of lines and regions: `lunite` counts 1,522 lines and 1,744
    regions, from 1,301 and 1,504.
  - Depends: M3.1, M3.2
  - Do:
    - Build `Api`, the `TypeInfo` trait for every `FromLua` and `IntoLua` type, and
      `lua.install(&api)`, as [`specs/lunite.md`](specs/lunite.md#the-api) describes.
  - Accept:
    - An `Api` with a function, a module, and a userdata type installs bindings that scripts call,
      and `TypeInfo` gives the Lunite type of every type `FromLua` and `IntoLua` support.
  - Verify: `cargo test -p lunite --locked`

- [x] **M3.4 — syntax: charge the memory of reading a source to a budget**
  - Note (from M2.18): `Lua::load` compiles through `Vm::load_text`, as base `load` does, so the
    budget goes to that function with the source limit, and `Lua::load` needs nothing of its own
    (ADR-0055).
  - Note (from M2.17): base `load` with a reader function joins the pieces in a buffer of its own,
    in `read` of `crates/stdlib/src/base.rs`, before `Vm::load_text` reads them, so neither the
    meter nor the source limit sees them until the reader returns `nil`; this task's budget should
    count that buffer, or stop it at the state's source limit (ADR-0054).
  - Note: added on 2026-11-29, the owner's choice, when M1.11 set the budget for reading a source
    and the owner chose fixed charges to count it (ADR-0042). It is listed where it is to be done,
    before M3.5, which counts the charges in the memory limit.
  - Note (from M1.11): Reading a source fills the lexer's lists of tokens, trivia, errors, and line
    starts; the parser's own events, nodes, and errors, and the events it returns; and the compact
    tree's lists, with its builder's items and statements.
    [`specs/syntax.md`](specs/syntax.md#the-memory-of-reading-a-source) gives the size of each
    entry. The builder already counts its largest lists from the events before it builds.
  - Note (from M2.2): The heap's growth rule is in
    [`specs/memory.md`](specs/memory.md#charges-and-growth): twice the capacity, at least 4,
    reserved exactly. `lunite-syntax` can't depend on `lunite-vm`, so it writes its own.
  - Note: 2026-12-04, the owner's choices: `parse` returns `Result<Vec<Event>, Error>`, so a
    refusal is an `Err` from each of the three steps, rather than an error event; and
    `Limits::default()` gives a budget of 176 bytes for each byte of its 16 MB source limit,
    2,952,790,016 bytes, while `Limits::trusted()` gives none, `u64::MAX`. Version 0.1.x only
    reserves the crate's name, so the new signature breaks no published API (ADR-0052).
  - Note: Built on 2026-12-04 in `crates/syntax/src/budget.rs`, as
    [`specs/syntax.md`](specs/syntax.md#the-budget-for-the-memory-of-reading-a-source) describes.
    The lexer's and the parser's lists double, as the heap's buffers do; the compact tree's lists
    and the builder's items and statements grow by a quarter, as M1.11 made them; and the lists a
    step reserves from what it counts grow exactly. A refusal sticks, so each step stops adding to
    its lists at once and checks the meter at one point: the lexer before it returns, the parser
    when it turns its events into `Event`s, and the builder after each event. The lexer makes room
    for an escape's 6 bytes before it reads one, so `escape::push_utf8` writes a code point's bytes
    into an array, not a temporary `Vec`.
  - Note: Measuring 16 MB of each input by bisection found a bug: under some budgets, a charge
    refused in one of the builder's steps left a list of expressions empty, and the step reported
    `Error::MalformedNode` before the budget's check. The builder now checks the budget before a
    step's own error, and `crates/syntax/tests/budget.rs` reads 26 short sources under every budget
    below their peaks, which fails without the fix.
  - Note: Measured on 2026-12-04 by bisecting the budget in a release build, 16 MB of each input
    of [`specs/syntax.md`](specs/syntax.md#the-budget-for-the-memory-of-reading-a-source) peaks at
    25.45 to 164.89 bytes per byte, `f{}` the highest, each within one byte per byte of the heap's
    peak that M1.11 measured.
  - Note: `crates/syntax/tests/hostile_syntax.rs`'s timing test now reads each input under a
    budget of 176 bytes for each of its bytes, and builds the compact tree of each kind with no
    error, so it takes about 80 s in a debug build, where it took 50 s; 16 MB of each kind took
    16–19 times as long as 1 MB.
  - Note: The reader buffer of base `load`, which M2.17's note names, is left for M3.5, as its
    note says: the budget starts when `lex` reads the joined source, and no state has a source
    limit to stop the buffer at until M3.5 gives each state one.
  - Depends: M1.11, M2.2
  - Do:
    - Add a budget of bytes to `Limits`, charge a fixed amount for each element of each list that
      lexing, parsing, and building the compact tree fill, with each list sized by its own growth
      rule as [`specs/memory.md`](specs/memory.md#memory-accounting) sizes the heap's buffers, and
      refuse a source with an error of its own when a charge would pass the budget, as ADR-0042
      decides.
    - Record the charges in [`specs/syntax.md`](specs/syntax.md#limits).
  - Accept:
    - Each charge is no smaller than `size_of` of what it stands for, and reading a fixed source
      charges exactly the bytes its charges add up to.
    - A budget one byte below a source's peak charge refuses it, with the new error, and a budget
      equal to it reads it.
    - 16 MB of each kind of input that `crates/syntax/tests/hostile_syntax.rs` times reads within a
      budget of 176 bytes for each byte of source.
  - Verify: `cargo test -p lunite-syntax --locked`

- [x] **M3.5 — vm: limits**
  - Note: 2026-12-04, the owner accepted ADR-0014 (the VM is the sandbox), and chose the agent's
    recommendation on each open question (ADR-0059): no Lua code runs in a call after a limit stops
    it, neither `__close` nor `xpcall`'s message handler; the finalizers waiting then are held for
    the next collection; a dropped state's finalizers run as one call under its limits, and a
    limit's error there becomes a warning; and call depth keeps PUC-Rio's fixed limits.
  - Note: `Limits` lives in `crates/vm/src/limits.rs`, holding the memory limit, the instruction
    limit, and the source length, and `lunite` re-exports it. `Heap::set_limits` sets them, and
    the VM's errors are `Error::MemoryLimit` and `Error::InstructionLimit`, which
    `lunite::Error::Limit` with a `Limit` gives hosts. `Error::is_limit` names them, and
    `Error::is_uncatchable` is what `Vm::catch` asks now.
  - Note: The instruction budget starts at what the heap has counted, instructions plus work units,
    in `Vm::call`, `Vm::collect`, and `Drop` for `Vm`; `Heap::count_instruction` refuses an
    instruction once the budget is spent. Work that an operator knows before it starts goes through
    `Heap::spend`, which refuses all of it at once: the list and set operators use it. A table's
    probe steps are counted as before, and the next instruction stops the script.
  - Note: Every allocation admits its charge with `Meter::admit` before it allocates.
    `Heap::with_room` runs an allocation that leaves the heap as it was when it fails, and runs one
    collection and tries again when memory refused it; `Heap::make_room` makes room first for an
    allocation that hands over counted references, such as a closure taking its cells. A release
    whose candidate the full list has no room for records nothing and sets a flag, and the next
    collection takes every live object that can be in a loop as a candidate.
  - Note: Held finalizers are a count of entries at the front of the queue, `Heap::held`;
    `Heap::collect` and `Vm::collect` release them. `load`'s reader stops once its pieces pass the
    source length. A failure partway through `Heap::load` still leaves the constants and child
    prototypes it made until the state is dropped, as before this task.
  - Note: `crates/lunite/tests/hostile_sandbox.rs` holds the tests of invariants 2, 3, and 8 of
    the sandbox spec, apart from what later tasks build: patterns (M3.7), a coroutine in a script
    (M3.13; `crates/vm/tests/coroutines.rs` covers coroutines the host resumes until then), and the
    default limits (M3.22).
  - Note: 2026-12-04, the owner's choice (ADR-0058): `Limits`, the limits in `Options`, and
    `Lua::set_limits`, which changes a state's limits between calls (ADR-0021), moved here from
    M3.1, so that they land with the checks that enforce them.
  - Note (from M3.1): Every operation of the embedding API starts in `enter` in
    `crates/lunite/src/state.rs`, which releases the dropped handles' queue first, so a call's
    instruction budget can start there; `Lua::collect` goes through it too. `Options` is
    `#[non_exhaustive]` with builder methods, `Options::hash_seed` and `Options::gc`, so its limits
    can join the same way. A limit error needs a variant of `lunite::Error`, which `bare` in
    `crates/lunite/src/error.rs` makes from the VM's error.
  - Note (from M2.18): `Lua::load` compiles through `Vm::load_text`, which reads every source with
    `Limits::default()`, so the state's own source limit goes there, and `Options` gains its limits
    (ADR-0055).
  - Note (from M2.12): `Heap::collect` runs a collection anywhere but inside a finalizer, and
    every value a running instruction holds is counted, so the collection before a memory error
    can call it from inside an allocation. Recording a candidate can grow its list, so a release
    returns `not enough memory` when that growth fails; the limit's check has to cover that growth
    too. A collection's own table of trial counts isn't counted, since it lives only while the
    collection runs.
  - Note (from M2.14): A limit error must pass through every protected call, as `StaleHandle` and
    `InvalidCode` do: `Error::is_internal` is what `Vm::catch` asks. After an overflow the stack may
    hold `ERROR_SLOTS`, 200, more slots until `Stack::recover` (PUC-Rio's `ERRORSTACKSIZE`), and
    protected calls and message handlers count toward `Vm::nested`, whose limits are 200 and 220
    (ADR-0051).
  - Note (from M2.9): The register stack stops at PUC-Rio's `LUAI_MAXSTACK` of 1,000,000 slots,
    `MAX_SLOTS` in `crates/vm/src/stack.rs`, with `stack overflow`. A Lua call doesn't recurse in
    Rust, and a native function can't call Lua, so no limit on nested native calls exists yet.
  - Note (from M2.4): `Heap::work_units` gives the work units that tables and the intern table
    have counted since the heap was made, so the limit counts its difference across each call.
    `Heap::create_table` and a rehash allocate their parts before they charge the meter, as a
    string does, so the memory limit has to refuse a charge before the allocation.
  - Note (from M1.11): The memory limit counts the memory of reading a source by the charges M3.4
    builds: `Lua::load` and `load` pass the bytes the state has left as the budget, and report a
    refusal as the memory limit's error (ADR-0042).
  - Note (from M3.2): A userdata counts 64 bytes and 16 for each user value. The host's Rust value
    isn't counted, as a Rust function's closure isn't, so a memory limit doesn't see it.
  - Note (from M3.4): The budget is `Limits::memory` in `lunite-syntax`, and a refusal is
    `lunite_syntax::Error::OverBudget { budget }`, from `lex`, `parse`, or `CompactTree::build`.
    `compile_text` in `crates/vm/src/vm/load.rs` still reads with `Limits::default()`, a budget of
    2,952,790,016 bytes, and reports a refusal as `Error::Syntax` with the syntax crate's message.
    The reader buffer that base `load` joins in `read` of `crates/stdlib/src/base.rs` isn't counted
    yet, as M2.17 noted: this task's source limit should stop it, or its memory limit count it.
  - Depends: M3.1, M3.4
  - Decide first: the owner accepts ADR-0014 (the VM is the sandbox), and decides whether pending
    finalizers and `<close>` variables run with a reserve after a limit stops a script, and under
    what limit the finalizers that run when a state is dropped run.
  - Do:
    - Build `Limits`, the limits in `Options`, and `Lua::set_limits`, which changes them between
      calls (ADR-0021), as [`specs/lunite.md`](specs/lunite.md#the-api) sketches.
    - Enforce every limit of [`specs/sandbox.md`](specs/sandbox.md#limits), including work units
      inside library calls, with hostile-input tests in `crates/lunite/tests/hostile_sandbox.rs`.
    - Count the instruction limit for each call from the host, finalizers included, and keep the
      finalizers a stopped collection didn't run for the next collection (ADR-0021).
    - Run the loop collector once before the memory limit stops a script.
  - Accept:
    - A script whose only garbage is loops runs within a memory limit it would pass without the
      collector.
    - Each limit stops a script one unit past it, inside `pcall`, `xpcall`, metamethods, and
      coroutines alike.
    - A set of keys crafted to collide under a known seed stops at the instruction limit
      (ADR-0020).
    - A script that runs just under the instruction limit runs in each of several calls in a row.
    - A `Lua::collect` whose finalizers pass its limit stops at the limit; the host's next call
      runs none of the rest, and the next `Lua::collect` runs them first, in order.
  - Verify: `cargo test -p lunite --test hostile_sandbox --locked`

- [x] **M3.6 — fuzz: the interpreter target**
  - Note: built on 2026-12-05 in `fuzz/src/interpreter.rs`, as the `interpreter` entry of
    `TARGETS`, after `compiler`. For each input it makes a state with `Vm::with_seed(0)`, opens the
    base library with `open_base`, so `lunite-fuzz` now depends on `lunite-stdlib` too, and
    sets a memory limit of 1 MiB and an instruction limit of 10,000. It loads the input as the
    chunk `=fuzz`, calls it twice, releases what each call returns, releases the function, and
    runs `Vm::collect`. It fails an input when loading gives anything but a function, a syntax
    error, or `Error::MemoryLimit`, when any step gives an internal error, and when the heap counts
    more bytes than the limit after a call or the collection. Its rules are listed in
    [`04-quality.md`](04-quality.md#lunite-fuzz).
  - Note: joining strings with `+`, in `join_strings` in `crates/vm/src/vm/operators.rs`, and an
    f-string's `JOIN`, in `join` in `crates/vm/src/vm/text.rs`, copy every byte without counting a
    work unit. Both build the result in a buffer that the memory limit doesn't count, before
    `Heap::create_string` counts and copies it. So one instruction can copy up to the memory
    limit's bytes, and a `JOIN` can hold several times the limit until the string is refused: an
    f-string of 200 fields of a string of 512 KiB took the fuzzer's process to a peak of
    19,032 KiB, against 5,532 KiB without it, under a limit of 1 MiB. In a debug build on an Intel
    Core i7-11800H, a loop of joins of strings of 256 KiB took 1.47 s under 100,000 instructions,
    past the fuzzer's time limit of 1,000 ms, and 0.14 s under 10,000, which is why the target's
    limit is 10,000. No task counts this work yet.
  - Note: 2026-12-26, M6.4 will count the work of these joins, and M6.5 will check their buffers
    against the memory limit.
  - Note: 2026-12-27, M6.4 counts their work, so the target's limit is 40,000 instructions now.
  - Note: a function can count more work units in a later call than in its first, because the
    probe steps of the intern table depend on the strings made and freed before:
    `fuzz/corpus/interpreter/errors.lua` needs 3,692 instructions and work units in its first call
    and 4,794 in each later one.
  - Note: `fuzz/corpus/interpreter/` holds five programs that call the base library, which
    generated programs never do. Four run to their end under the target's limits, `errors.lua`,
    `metamethods.lua`, `collector.lua`, and `values.lua`, and `limits.lua` runs to the memory
    limit. The 12 unit tests in `fuzz/src/interpreter.rs` run programs that return values, raise
    an error value, call `nil`, loop forever, keep what they make, fill the memory limit while
    reading, loop forever in a finalizer during the collection, catch errors, and collect loops of
    garbage, and 200 generated programs, and check that the target's helpers tell each outcome
    apart. Three tests changed because a target was added:
    `lists_the_lexer_the_parser_the_compiler_and_the_interpreter` in `fuzz/src/target.rs`, which
    was `lists_the_lexer_the_parser_and_the_compiler`, and
    `lists_the_lexer_parser_compiler_and_interpreter_targets_and_leaves_out_the_fixtures` in
    `fuzz/tests/fuzzer.rs`, which was
    `lists_the_lexer_parser_and_compiler_targets_and_leaves_out_the_fixtures`, now expect
    `interpreter` after `compiler`, and `prints_usage_and_exits_with_status_2_without_a_command`
    expects its line of the usage.
  - Note: the `Verify` command ran one million runs from seed 0 in 18 min 52 s in a debug build on
    an Intel Core i7-11800H, with other projects' builds and tests loading the machine, and no run
    failed or saved an input.
  - Note: `cargo xtask coverage` reports 100% of lines and regions: 2,662 lines and 3,278 regions
    of `lunite-fuzz`, and 28,622 lines and 35,964 regions in all.
  - Note (from M3.5): `Heap::set_limits` with `Limits::default().memory(..).instructions(..)` sets
    both limits on a `Vm`, and each call from the host, `Vm::call`, starts its instruction count at
    0. A limit's error is `Error::MemoryLimit` or `Error::InstructionLimit`, which no protected call
    in the program catches, so the target can treat both as a normal end of a run.
  - Note: added on 2026-12-03, the user's choice, when M2.21 (fuzz: the compiler target) was split:
    an `interpreter` target needs the memory and instruction limits that M3.5 builds, because
    `generate_program` writes loops that never end. It is listed where it is to be done, after
    M3.5.
  - Note (from M2.21): `compiler` in `fuzz/src/compiler.rs` reads each input as `load` does and
    loads it with `Vm::load_text`, so this target can start from there and call the function it
    loads. Programs from `generate_program` name only `a`, `b`, `nonlocal`, and `c`, so they call
    no library function unless an edit or a corpus input names one.
  - Depends: M2.21, M3.5
  - Do:
    - Add the `interpreter` target, which runs generated programs under memory and instruction
      limits.
  - Accept:
    - One million runs of the `interpreter` target from seed 0 find no crash.
  - Verify: `cargo xtask fuzz interpreter --seed 0 --runs 1000000` (expect no new saved input)

- [x] **M3.7 — stdlib: strings and patterns**
  - Note: built on 2026-12-05 as `open_string` in `crates/stdlib/src/string.rs`, with the matcher
    in `crates/stdlib/src/pattern.rs`, which `Lua::new` and the `interpreter` fuzz target open
    after the base library. The owner's four choices of 2026-12-05 are ADR-0060: native functions
    hold Lua values, through `Heap::create_native_with_upvalues`, `NativeCall::upvalue`, and
    `NativeCall::set_upvalue`, and `gmatch`'s iteration function keeps its state in them; every
    string function counts its work, with `Heap::spend`, `Heap::work_left`, and `Heap::make_room`,
    now public; the fuzz target runs the string library, with `fuzz/corpus/interpreter/strings.lua`;
    and `gsub` refuses numbers. [`specs/stdlib.md`](specs/stdlib.md#libraries) lists what the code
    settled, such as `byte`'s end for a start of -1 and what a matcher step is.
  - Note: the library and the strings' metatable take 2,914 bytes of a new state, so the base and
    string libraries take 8,189. Every stored collection log was recorded again, and each
    difference read: each first collection's bytes grew by 2,914, or by 87 or 170 less where the
    script already interns `__index`, or `__index` and `len`; the list of candidates after it
    doubled to 1,024 bytes; `gc.lua`'s tables moved up two slots, after the library's two tables;
    and the later collections of `base.lua`, `errors.lua`, `gc.lua`, and `tostring.lua` moved,
    because the schedule starts from the bytes counted when the table of globals is made, before
    the libraries. The conformance runner now expects 12 conformance scripts.
  - Note: `crates/stdlib/tests/sub.rs` checks `string.sub` against Python's slices for 2,000
    generated strings from seed 0, and `crates/stdlib/tests/string.rs` finds each function's
    units for a byte by bisection on the instruction limit. The example of `sub` in
    [`specs/language.md`](specs/language.md#indexes-and-ranges-adr-0023) gave `Ferro` and `lua`
    for `Lunaf` and `rra`, and now gives what the code returns. A campaign of the `interpreter`
    fuzz target, `cargo xtask fuzz interpreter --seed 0 --runs 1000000`, ran 1,000,000 inputs
    from seed 0 with no failed run.
  - Note (from M3.6): The `interpreter` fuzz target opens only the base library, with `open_base`
    in `fuzz/src/interpreter.rs`, under an instruction limit of 10,000, so the fuzzer reaches this
    task's functions, and a pattern that backtracks past the limit, only once that target opens
    the `string` library too.
  - Note (from M3.5): `Heap::spend`, which counts work units for work about to be done and refuses
    them when they would pass the instruction limit, is `pub(crate)` in `crates/vm/src/heap.rs`, so
    a native function can't call it yet: `string.rep` and the pattern matcher need a public way to
    spend their units, such as a `NativeCall` method.
  - Note (from M2.11): The string metatable is the one `Heap::set_metatable` gives the string type,
    with any string as the value, and the interpreter follows its `__index` for `s:upper()`.
  - Depends: M2.17, M3.5
  - Do:
    - Build `string.byte` through `string.upper`, with the positions of
      [`specs/stdlib.md`](specs/stdlib.md#positions-and-ranges), and the pattern functions of
      §6.4.1, counting matcher steps.
    - Add `tests/conformance/string.lua` and `tests/conformance/patterns.lua`, extend
      `tests/extensions/positions.lua`, and add the `string.sub` property test of
      [`specs/language.md`](specs/language.md#tests).
  - Accept:
    - Both scripts print their recorded output, and a backtracking pattern stops at the
      instruction limit.
    - `string.sub` returns what Python's slices return in the property test.
  - Verify: `cargo test -p lunite --test conformance --locked`

- [x] **M3.8 — stdlib: `string.format` and number formatting**
  - Note: 2026-12-05, the owner's choices (ADR-0061): widths, precisions, and fills of the
    mini-language count UTF-8 characters, and `string.format` counts bytes, as C does; a spec's
    errors use CPython 3.12's messages, lowercased, with no final period and Lunite's type names;
    a spec on a value that isn't a number or a string and has no `__format` raises
    `attempt to format a <type> value`; and each f-string field is written when it is evaluated,
    left to right, by a `JOIN r 1` the compiler adds after each plain field that another field
    follows. A `JOIN` of one string keeps it, so the extra instruction copies nothing.
  - Note: built in `crates/vm/src/float.rs` (`format_float`, C's `%e`, `%f`, and `%g` with every
    digit exact), `crates/vm/src/format.rs` (the mini-language, rule by rule from CPython 3.12's
    `formatter_unicode.c`), `FORMAT` and `NativeCall::format` in `crates/vm/src/vm/text.rs`, and
    `crates/stdlib/src/format.rs` (`string.format`, a port of PUC-Rio's `str_format` with glibc's
    `printf` for each conversion). `Error::NotRunYet` now names only the text of collections, which
    M3.11 builds.
  - Note: `format(value)` with no spec, or with `nil`, gives `tostring`'s text, what a field with no
    spec writes, so the f-string invariant holds for every field; `format(value, spec)` with any
    string spec, even an empty one, calls `__format` as `{value:spec}` does. ADR-0026 says only
    that `format` gives what a field gives, so this reading is for the owner to confirm.
  - Note: `%p` gives `(null)` for `nil`, booleans, and numbers, as PUC-Rio does, and an object ID
    for each object, strings, lists, tuples, and sets included; two short strings with the same
    bytes are one string with one ID. `tests/extensions/object_ids.lua` checks both.
  - Note: `%q` writes NaN as PUC-Rio's `(0/0)`, which raises `attempt to divide by zero` when
    Lunite reads it back, because `/` by zero is an error under Python's operators (ADR-0023:
    Python's operators and indexes from 0). The spec keeps PUC-Rio's text; changing it needs a
    decision.
  - Note: NaN is checked in `tests/extensions/format.lua`, not in `string_format.lua`, because
    PUC-Rio, through glibc's `printf`, writes `-nan` for a NaN with its sign bit set, where
    Lunite writes `nan` (ADR-0028). `string_format.lua` writes 105 lines, recorded from
    PUC-Rio Lua 5.5.1, and its stored log is one collection,
    `instruction 1: 39579 -> 38555 bytes, freed nothing`.
  - Note: the two new `format` functions, base and string, add 134 bytes to every state, so each
    stored collection log under `tests/conformance/logs/` was recorded again, with
    `LUNITE_RECORD_LOGS=1` set for the conformance runner: each baseline rose by 134 bytes, so in
    `gc.log`, `string.log`, and `tostring.log` some collections run at other instructions, and
    `patterns.log` has one fewer, with nothing else changed.
  - Note: `crates/stdlib/tests/format.rs` checks that `%.17g` reads back 20,000 floats made from
    random bits, from the property runner's default seed 0, and each end of each class of float.
    `crates/lunite/tests/fstrings.rs` checks language invariant 7 on 2,000 generated f-strings
    from seed 0, of which 918 give a string and the rest an error that `format` raises too, plus
    nested specs, as in `f"{x:>{w}.{p}f}"`.
  - Note: `FORMAT` and `string.format` count each byte they write as a work unit, but a plain
    field's `JOIN` and `+` still copy without counting, as M3.6's note says.
  - Note (from M3.7): `open_string` in `crates/stdlib/src/string.rs` fills the table `string` from
    `FUNCTIONS`, in the order of PUC-Rio's `strlib`, where `format` takes its place. ADR-0060 has
    every string function count the bytes it makes as work units, before it makes them wherever it
    knows their number first: `buffer` there counts them and makes room for them under the memory
    limit, and `crates/stdlib/tests/string.rs` checks each function's count by bisection on the
    instruction limit.
  - Note (from M2.17): `Heap::object_id` gives IDs to tables, Lua and native functions, and threads;
    `%p` needs them for strings, lists, tuples, and sets too, whose slots take the flag in the top
    bit of `collector` as the others do, and whose freeing paths in `free_dying` and the loop
    collector's `free_object` must forget the entry, as those of tables do (ADR-0054).
    `Error::NotRunYet` now names its work as a string, `FORMAT instructions` for this task, and
    stays for M3.11's text of collections. `REPR` writes a `!r` field when the field is evaluated
    and `JOIN` the others when it joins them, so a later field's `!r` asks for its ID and calls its
    `__tostring` before an earlier plain field: this task's `FORMAT`, or the compiler, may settle
    the order Python gives, left to right.
  - Note (from M2.11): `__format` stays here (ADR-0048). `Event` in `crates/vm/src/meta.rs` lists
    the events the heap looks up, and takes a new one for it.
  - Note (from M2.10): 2026-12-02, the owner's choice (ADR-0047): `FORMAT` raises
    `Error::NotRunYet` until this task, which runs it and then removes the kind, its message, and its
    tests, in place of M2.13. `REPR` already quotes a string as `%q` does, in
    `crates/vm/src/vm/text.rs`, so `%q` can share that code.
  - Depends: M3.7
  - Do:
    - Build float formatting and every `string.format` conversion, as
      [`specs/stdlib.md`](specs/stdlib.md#number-formatting) describes.
    - Make `%p` print object IDs (ADR-0019), and record what it prints for values with no
      address. Print every NaN as `nan` (ADR-0028).
    - Build f-string formatting, `format`, and `__format` with Python's mini-language, as
      [`specs/stdlib.md`](specs/stdlib.md#formatted-strings) describes (ADR-0025), and add
      `tests/extensions/format.lua` and the f-string property test of
      [`specs/language.md`](specs/language.md#tests).
    - Add `tests/conformance/string_format.lua`, with subnormal numbers, the largest and smallest
      floats, `inf`, and `nan`.
  - Accept:
    - The script prints its recorded output, and `%.17g` reads back every generated float.
    - `format.lua` prints its written output, and `f"{x:>{w}.{p}f}"` gives what `format` gives for
      the same spec.
  - Verify: `cargo test -p lunite --test conformance --locked`

- [x] **M3.9 — stdlib: `string.pack`, `string.packsize`, and `string.unpack`**
  - Note: built in `crates/stdlib/src/pack.rs`, a port of the packing code of PUC-Rio's
    `lstrlib.c`. The native sizes are fixed at those PUC-Rio has on x86-64 Linux: `h` takes 2
    bytes, `i` and `I` 4, `l`, `L`, `j`, `J`, `T`, `n`, `d`, and `s` 8, and `!` with no size
    aligns to 16, with `=` little-endian, so `string.pack` writes the same bytes on every target
    apart from a NaN's bits (ADR-0028: the same results on every target).
  - Note: each item of a format counts one work unit, an `X` and the option it reads counting
    once; `pack` adds one for each byte it writes, padding included, and `unpack` one for each
    byte of each string it returns, each counted before the bytes are made (ADR-0060).
    `crates/stdlib/tests/string.rs` checks each count by bisection on the instruction limit.
  - Note: kept from PUC-Rio: a format ends at its first zero byte; a size stops before a digit
    that could take it past the largest integer, and the next option starts at that digit;
    `integral size (%d) out of limits [1,16]` shows the low 32 bits of the size as a C `int`; and
    `pack` marks the end of its arguments with a nil, so a missing argument gives `got nil`, not
    `got no value`.
  - Note: `pack.lua` writes 93 lines, recorded from PUC-Rio Lua 5.5.1 for its twin, and packs no
    NaN. Its stored log is two collections. The three new functions add 330 bytes to every state,
    so each stored collection log under `tests/conformance/logs/` was recorded again, with
    `LUNITE_RECORD_LOGS=1` set for the conformance runner: each baseline rose by 330 bytes, and
    in `base.log`, `gc.log`, `patterns.log`, `string.log`, and `tostring.log` some collections run
    at other instructions, with nothing else changed.
  - Note: `crates/stdlib/tests/pack.rs` checks the round trip of
    [`specs/stdlib.md`](specs/stdlib.md#invariants), invariant 8, on 2,000 generated formats from
    seed 0, and `fuzz/corpus/interpreter/pack.lua` gives the interpreter target each option and
    each error to start from.
  - Note (from M3.7): the three functions go in `FUNCTIONS` in `crates/stdlib/src/string.rs`, which
    `open_string` puts in the table `string`, and count the bytes they make, as ADR-0060 has every
    string function do.
  - Depends: M3.7
  - Do:
    - Build every format option of §6.4.2, with `string.unpack`'s positions counted from 0, and add
      `tests/conformance/pack.lua`.
  - Accept:
    - The script prints its recorded output, including each error for a malformed format.
  - Verify: `cargo test -p lunite --test conformance --locked`

- [x] **M3.10 — stdlib: the `table` library**
  - Note: built in `crates/stdlib/src/table.rs`, a port of PUC-Rio Lua 5.5.1's `ltablib.c`, and
    `Lua::new` opens it after the base and string libraries. On 2026-12-06 the owner chose four
    answers, recorded in ADR-0062: each position is PUC-Rio's minus 1, with no counting back from
    the end, so a negative position names a negative key; `sort` draws its random pivots from the
    state's seed, through `Heap::pivot_bits`, not from the clock; each function counts a work unit
    for each element it reads or writes, `concat` one for each byte it makes, and `create` one for
    each slot; and a length from `__len` must be an integer, so `2.0` is refused.
  - Note: the VM gained what the library needs to call metamethods by plain calls (ADR-0053):
    `NativeCall::set_index`, `length`, `less_than`, `equal`, and `can_push`, which store, measure,
    and compare as the instructions do, the comparisons through a `Site::Native` mode of
    `crates/vm/src/vm/compare.rs`, and `Heap::pivot_bits`, the outputs of the heap's SplitMix64
    stream that follow the SipHash key and the border bits of `#`. `crates/vm/tests/library.rs`
    checks each method.
  - Note: `table.lua` writes 112 lines, recorded from PUC-Rio Lua 5.5.1 for its twin, whose `show`
    turns each `at index N` in an error back into the position from 0, and sorts no array of 128
    elements or more, where PUC-Rio may draw a pivot from the clock. Its stored log is two
    collections. The library adds 1,293 bytes to every state, so each stored collection log under
    `tests/conformance/logs/` was recorded again, with `LUNITE_RECORD_LOGS=1` set for the
    conformance runner: each baseline rose by 1,293 bytes and each table slot in `gc.log` by one;
    in `base.log`, `gc.log`, `pack.log`, `patterns.log`, and `string.log` a collection runs at
    another instruction, and `tostring.log` has one fewer, with nothing else changed.
  - Note: `crates/stdlib/tests/table.rs` checks invariants 1, 2, and 6 of
    [`specs/stdlib.md`](specs/stdlib.md#invariants) for the table functions: each function's work
    units, `sort` stopping at the instruction limit at every step of a 24-element sort, an order
    function that makes partitions uneven (McIlroy's adversary) drawing random pivots on 600
    elements and none on 127, and the stack and memory limits of `pack`, `unpack`, and `concat`.
    `tests/extensions/positions.lua` adds the table functions' positions and integer arguments.
  - Note: left for later: the `interpreter` fuzz target still opens only the base and string
    libraries.
  - Note (2026-12-06): the `interpreter` fuzz target now opens the table library after the base and
    string libraries, with `open_table` in `fuzz/src/interpreter.rs`. A new state with the three
    takes 9,946 bytes of the target's 1 MiB limit, so every source of up to 5,901 bytes can be read;
    the doc of the limit had said 8,189 bytes and 5,911 since M3.7 (the string library), though the
    `format` functions of M3.8 and the `string.pack` functions of M3.9 brought the base and string
    libraries to 8,653. All but two of the programs `generate_program` writes from seeds 0 to
    199,999 still fit. `fuzz/corpus/interpreter/table.lua` calls each table function and raises
    each of its errors, and runs to its end in both calls, with 4,450 and 4,459 instructions and
    work units of the 10,000 allowed. Two tests in `fuzz/src/interpreter.rs`,
    `opens_the_base_string_and_table_libraries_in_9946_bytes` and
    `passes_programs_whose_table_functions_stop_at_the_instruction_limit`, check the state and four
    table calls that stop at the instruction limit; both fail without `open_table`.
    `cargo xtask fuzz interpreter --seed 0 --seconds 60`, as CI runs it, ran 32,000 inputs with no
    failed run, in a debug build on an Intel Core i7-11800H with other builds and tests loading the
    machine.
  - Note (from M2.16): `table.sort` calls its comparator with `NativeCall::call`, where a yield
    raises PUC-Rio's `attempt to yield across a C-call boundary`, as `crates/vm/tests/coroutines.rs`
    checks with a test-written `sort` (ADR-0053).
  - Depends: M2.17
  - Do:
    - Build `table.create` and the rest of §6.6, with the positions of
      [`specs/stdlib.md`](specs/stdlib.md#positions-and-ranges) and `table.sort` following PUC-Rio's
      algorithm, and add `tests/conformance/table.lua`.
  - Accept:
    - The script prints its recorded output, including the order of equal elements after `sort`.
  - Verify: `cargo test -p lunite --test conformance --locked`

- [x] **M3.11 — stdlib: the `list`, `tuple`, and `set` libraries**
  - Note: built in `crates/stdlib/src/list.rs`, `set.rs`, `sequence.rs`, which holds what lists and
    tuples share and the tuple library, and `collection.rs`, which holds the opener, the
    constructors, and the reader of another collection's values; `string.join` is in `string.rs`.
    `Lua::new` and the `interpreter` fuzz target open the three libraries after the table library.
    On 2026-12-06 the owner chose four answers, recorded in ADR-0063: `list`, `tuple`, and `set`
    are library tables whose metatable's `__call` builds a collection, so `type(set)` is now
    `"table"` and `set` left `open_base`; `list.sort` is Python's stable merge sort, with `key` and
    `reverse`; a missing value's error doesn't write the value, as in
    `list.remove(x): x not in list`; and `ipairs` and `pairs` walk a list or a tuple to its length,
    `nil` included. Each settled signature is in
    [`specs/stdlib.md`](specs/stdlib.md#lists-tuples-and-sets).
  - Note: the VM writes the text of a list, a tuple, or a set in `crates/vm/src/vm/text.rs`, with
    `[...]`, `(...)`, or `set(...)` where a collection holds itself, so `Error::NotRunYet` is gone.
    The heap gained `list_insert`, `list_pop`, `list_clear`, `list_reverse`, `list_take` and
    `list_restore`, which empty a list while it sorts, `set_remove`, `set_clear`, `set_is_subset`,
    and `set_operation` with the public `SetOp`. `crates/vm/tests/library.rs` checks the text and
    `crates/vm/tests/collections.rs` the heap functions; the three tests that expected
    `Error::NotRunYet` for a collection's text, in `crates/vm/tests/library.rs`,
    `crates/vm/tests/interpreter.rs`, and `crates/stdlib/tests/base.rs`, now expect its text.
  - Note: `crates/stdlib/tests/collections.rs` tests each function's outcomes, errors, and work
    units, and holds the six tests of `set(c)` that were in `crates/stdlib/tests/base.rs`,
    unchanged. A state's first `__call` interns the name `__call`, whose probe of the table of short
    strings can count a work unit, so the units test calls `list()` before it measures a
    constructor. `collections.lua` gained 37 lines of written output.
  - Note: 2026-12-06, the owner's choice: adding `join` to the string library put one more short
    string in the seeded intern table, so interning `c1100` took two probe steps more than `c1000`,
    and `each_string_function_counts_its_work_as_work_units` in `crates/stdlib/tests/string.rs`
    measured 102 units for 100 bytes of `string.pack`. The test now pads the `c%d` formats of
    `pack` and `unpack` past 40 bytes, which the VM doesn't intern; its expected units didn't
    change, and it passes with `join` and without it.
  - Note: the three libraries add 7,225 bytes to every state, so each stored collection log under
    `tests/conformance/logs/` was recorded again, with `LUNITE_RECORD_LOGS=1` set for the
    conformance runner: each baseline rose by 6,969 to 7,225 bytes, the first collection of each
    gives back 2,048 bytes where it gave back 1,024, with no object freed, the second of
    `table.log` 4,096 where it gave back 2,048, and each table slot in `gc.log` rose by nine, three
    tables for each library. Since a collection runs once the bytes allocated pass those in use,
    `base.log`, `pack.log`, `patterns.log`, `table.log`, and `tostring.log` have collections at
    later instructions, and `gc.log`, `string.log`, and `tostring.log` have one fewer, with nothing
    else changed.
  - Note: a new state of the `interpreter` fuzz target, with six libraries, takes 17,171 bytes, so
    every source of up to 5,860 bytes can be read. `fuzz/corpus/interpreter/collections.lua`, of
    2,808 bytes, calls each function and raises each kind of error, and runs to its end in both
    calls, with 6,359 and 6,400 instructions and work units of the 10,000 allowed.
    `fuzz/corpus/interpreter/table.lua` now takes 5,376 in its first call, where it takes 4,422 in
    a state of the base, string, and table libraries: the same 1,781 instructions, and 954 more
    work units, which count the probe steps past the first in the state's hash tables, now holding
    more keys (ADR-0020). `cargo xtask fuzz interpreter --seed 0 --seconds 60`, as CI runs it, ran
    55,000 inputs with no failed run, in a debug build on an Intel Core i7-11800H. The target's
    tests, renamed `opens_the_six_libraries_in_17171_bytes` and
    `passes_programs_whose_table_and_list_functions_stop_at_the_instruction_limit`, also check a
    call of each library and a `list.sort` whose key loops forever.
  - Note: left for later: M3.21's allowlist grants `list`, `tuple`, and `set` apart from the base
    library, as the sandbox spec lists them.
  - Note (from M3.10): `NativeCall::equal` and `NativeCall::less_than` now let a native function
    compare as `==` and `<` do, calling `__eq` and `__lt` by plain calls, so `index`, `count`, and
    `remove` can compare elements with `NativeCall::equal`; `NativeCall::set_index` and `length`
    store and measure through `__newindex` and `__len`.
  - Note (from M2.18): 2026-12-03, the owner's choice (ADR-0055): the base function `set` moved
    to M2.18, which built it as `set_of` in `crates/stdlib/src/base.rs`, with its tests in
    `crates/stdlib/tests/base.rs`. It reads a table's values without metamethods, as `rawlen` and
    `rawget` do, which this task settles for `list`, `tuple`, and `set` alike, and its argument
    error is `list, tuple, set, or table expected`. The conformance runner, not
    `crates/vm/tests/scripts.rs`, runs `tests/extensions/collections.lua`, with the base library's
    `set`.
  - Note (from M2.17): `pairs`, `ipairs`, `rawlen`, and `tostring` of a list, a tuple, or a set
    stay with this task (ADR-0054): `tostring`, `print`, and f-strings raise
    `Error::NotRunYet("tostring of a list")` and the like until it writes their elements, in
    `default_text` of `crates/vm/src/vm/text.rs`, and then the kind can go. `rawlen` takes a table
    or a string, `ipairs` reads a list's elements through `NativeCall::index`, which raises
    `list index out of range` past the last, and `pairs` gives `next`, which takes tables only.
  - Note (from M2.13): A library goes in its type's shared metatable, through
    `Heap::set_metatable(Value::List(_), ..)` and the like, whose `__index` the interpreter follows
    for any key that isn't a number. A list grows only through `Heap::list_append`, a set through
    `Heap::set_add`, and `Heap::set_next` walks a set's members. `index`, `count`, and `remove`
    compare elements as `==` does, calling `__eq`, which a native function can't call yet
    (ADR-0046); `crates/vm/src/vm/compare.rs` runs such comparisons for the instructions
    (ADR-0050). `tests/extensions/collections.lua` exists, run by `crates/vm/tests/scripts.rs`.
  - Note: added on 2026-11-24, when the owner chose lists, tuples, and sets beside tables
    (ADR-0025). It is listed where it is to be done, after M3.10.
  - Depends: M2.13, M3.10
  - Do:
    - Build the libraries, the base functions `list`, `tuple`, and `set`, `string.join`, and
      `tostring` of a collection, as [`specs/stdlib.md`](specs/stdlib.md#lists-tuples-and-sets)
      describes, and record each settled signature there.
    - Extend `tests/extensions/collections.lua`.
  - Accept:
    - Each function has a test for each outcome and error, and `collections.lua` prints its written
      output.
    - `tostring` of a list that holds itself writes `...` at the repeat and stops.
  - Verify: `cargo test -p lunite --test conformance --locked`

- [x] **M3.12 — stdlib: `math` and `utf8`**
  - Note: 2026-11-24, the owner's choice (ADR-0027): the math functions come from `lunite-math`.
  - Note (from M2.6): `math.log(x, base)` is `lunite_math::log_base(x, base)`, which already
    gives `log2` for base 2 and `log10` for base 10, as Lua 5.5 does, and `math.atan(y, x)` is
    `atan2(y, x)`, with `x` 1 when it is left out.
  - Note: built in `crates/stdlib/src/math.rs`, a port of PUC-Rio Lua 5.5.1's `lmathlib.c` with its
    xoshiro256** generator, and `crates/stdlib/src/utf8.rs`, a port of `lutf8lib.c`. `Lua::new`
    opens both after the `set` library. On 2026-12-06 the owner chose four answers, recorded in
    ADR-0064: the generator's seeds come from `Heap::make_seed`, SipHash-1-3 of a count under a
    second key made from the state's seed, so a fixed seed replays `math.random` and a seed that
    `randomseed` returns says nothing of the hash key; `utf8.offset` counts characters from 0, so
    `utf8.offset(s, 1)` names the second; the `utf8` functions count a work unit for each byte they
    read or make, and `math.min` and `math.max` one for each argument after the first; and four
    smaller rules: `lax` by Python's truth, `math.tointeger("8")` gives `fail`, `codepoint`'s j
    defaults to the position after i, and `ldexp` keeps the low 32 bits of its exponent.
  - Note: `math.lua` writes 108 lines and `utf8.lua` 110, recorded from PUC-Rio Lua 5.5.1 for
    their twins. `math.lua` prints each float with `%.12g` through its `num` helper, and its seeded
    loop prints the ten numbers of `math.random(1, 101)` that the twin's `math.random(1, 100)`
    prints. Their stored logs are two collections and one. The two libraries add 5,588 bytes to
    every state, so each stored log was recorded again, with `LUNITE_RECORD_LOGS=1` set for the
    conformance runner: each baseline rose by 5,588 bytes and each table slot in `gc.log` by two; in
    `base.log`, `errors.log`, `pack.log`, `patterns.log`, and `table.log` a collection runs at
    another instruction, and `tostring.log` has one fewer, with nothing else changed. The two
    runners that count the scripts, in `crates/lunite/tests/conformance.rs` and
    `crates/cli/tests/run.rs`, now expect 17.
  - Note: `crates/stdlib/tests/math.rs` and `crates/stdlib/tests/utf8.rs` check invariants 1, 2, and
    6 of [`specs/stdlib.md`](specs/stdlib.md#invariants) for the two libraries: no numeric string
    and no float stands in for a number or an integer, the generator's first seed and
    `randomseed()`'s seeds come from `Heap::make_seed`, `random` draws before it checks its
    arguments, each function's work units, `codepoint`'s stack limit, and a `lax` whose `__bool`
    raises an error. `tests/extensions/positions.lua` adds the `utf8` positions and `math.random`'s
    ranges, and `tests/extensions/truth.lua` adds `lax`.
  - Note: the `interpreter` fuzz target opens the two libraries after the other six. A new state
    with the eight takes 22,759 bytes of the target's 1 MiB limit, so every source of up to 5,828
    bytes can be read, and all but three of the programs `generate_program` writes from seeds 0 to
    199,999 still fit. `fuzz/corpus/interpreter/math.lua` and `utf8.lua` call each function and
    raise each of its errors, and run to their end in both calls: `math.lua` with 3,301 and 3,309
    instructions and work units of the 10,000 allowed, and `utf8.lua` with 5,741 and 5,754. The test
    `opens_the_eight_libraries_in_22759_bytes` fails without `open_math` and `open_utf8`.
    `cargo xtask fuzz interpreter --seed 0 --seconds 60`, as CI runs it, ran 45,000 inputs with no
    failed run, in a debug build on an Intel Core i7-11800H with another project's build loading
    the machine.
  - Depends: M2.6, M2.17
  - Do:
    - Build §6.7 on `lunite-math`, with xoshiro256** seeded as PUC-Rio seeds it, and §6.5 with Lua
      5.5's `lax` argument, both with the ranges of
      [`specs/stdlib.md`](specs/stdlib.md#positions-and-ranges), and add
      `tests/conformance/math.lua` and `tests/conformance/utf8.lua`.
  - Accept:
    - `math.randomseed(42)` followed by ten `math.random(1, 101)` calls prints the numbers that
      PUC-Rio's `math.random(1, 100)` gives, for the same range of 1 to 100.
    - `math.lua` and its twin print float results with `%.12g`, so a last-bit difference from the
      C library that PUC-Rio uses doesn't show, and `lunite-math`'s stored bits check the rest.
  - Verify: `cargo test -p lunite --test conformance --locked`

- [x] **M3.13 — stdlib: the `coroutine` library**
  - Note: built on 2026-12-07 as `lunite_stdlib::open_coroutine`, a port of PUC-Rio Lua 5.5.1's
    `lcorolib.c`, which every `Lua` state and the `interpreter` fuzz target open. ADR-0065 records
    the owner's choice of 2026-12-07, a thread object for the main thread, which the state makes
    the first time a script asks for it, and the rules the agent chose as PUC-Rio has them:
    `NativeCall::resume_wrapped`, a resume that raises its error as `coroutine.wrap`'s function
    does, after closing a coroutine that an error ended; memory errors raised without a position;
    `Vm::is_yieldable`; `close`'s refusals checked by the library, so they carry positions; and no
    work units of the library's own.
  - Note: `tests/conformance/coroutine.lua` prints 91 lines, recorded from PUC-Rio Lua 5.5.1 for its
    twin, whose `kinds` counts from 1 and whose generator's `for` runs to 3, where the script's
    stops before 4. The library adds 3,677 bytes to a new state, so every stored collection log was
    recorded again, and each difference was read: bytes moved, a collection a few instructions
    later, or, in `gc.log`, each table's ID one higher. The fuzz target's state takes 26,436 bytes,
    so a source of up to 5,807 bytes can be read, which is still every program but three that
    `generate_program` writes from seeds 0 to 199,999.
  - Note: a thread's object still fits its charge of 304 bytes: whether a memory error ended a
    coroutine lives in `Status::Dead`, and whether its close ended with one in the record of its
    resumer, where padding had room.
  - Note: `cargo xtask coverage` covered all 34,541 lines and 45,692 regions on 2026-12-07.
  - Note (from M3.7): `Heap::create_native_with_upvalues` makes a native function that holds Lua
    values, which `NativeCall::upvalue` and `NativeCall::set_upvalue` read and set (ADR-0060: native
    functions hold values), so `coroutine.wrap` can keep its coroutine in a value of its function,
    as `gmatch_step` in `crates/stdlib/src/string.rs` keeps `string.gmatch`'s state.
  - Note (from M3.5): A limit's error passes `resume` to the host, and the coroutine it stopped is
    dead, as `crates/vm/tests/coroutines.rs` checks with test-written natives. The sandbox spec's
    tests want a limit inside a coroutine in `crates/lunite/tests/hostile_sandbox.rs` too, which
    this library makes possible.
  - Note (from M3.1): `Lua::create_thread` gives hosts a coroutine of a function, which
    `crates/lunite/tests/handles.rs` checks only by its `type`, since no script can resume one
    yet.
  - Note (from M2.17): `tostring` already names a thread `thread: #1`. `pairs` calls `__pairs` by a
    plain call, so a yield inside it raises `attempt to yield across a C-call boundary`, an
    intended difference from PUC-Rio (ADR-0054), which `crates/stdlib/tests/base.rs` checks.
  - Note (from M2.16): the VM gives `Heap::create_thread`, `NativeCall::resume`, whose results are
    `coroutine.resume`'s, `NativeCall::yield_values`, `NativeCall::close_thread`, whose results are
    `coroutine.close`'s, and `NativeCall::thread_status` and `ThreadStatus::name` for
    `coroutine.status` (ADR-0053). The main thread has no `Value::Thread` yet, so this task decides
    how `coroutine.running` and `isyieldable` name it, and gives `close` of the main thread its
    `cannot close main thread`. `coroutine.wrap` raises the error instead of returning `false`,
    closing the coroutine first and adding `luaL_where(L, 1)` before a string, which needs a way to
    go on after the resume, such as a mode of the resume request. The VM raises
    `cannot close a normal coroutine` without a position, where PUC-Rio's `luaL_error` adds one, so
    `close` checks the status first. `crates/vm/tests/coroutines.rs` has test-written versions
    without argument checks.
  - Depends: M2.16, M2.17
  - Do:
    - Build §6.2 on the VM's threads, and add `tests/conformance/coroutine.lua`.
  - Accept:
    - The script prints its recorded output, including `close` with pending `<close>` variables.
  - Verify: `cargo test -p lunite --test conformance --locked`

- [x] **M3.14 — lunite: host functions that yield, and tasks**
  - Note: 2026-12-07, built as ADR-0037 (scripts that wait on the host) describes, with the
    choices of ADR-0066: tasks run only from the host, each resume converts yielded and returned
    values into one type, a dropped task closes at the state's next operation from the host, and a
    pause holds the task's whole chain of coroutines. The agent drafted ADR-0066 as proposed, and
    the owner accepted it on 2026-12-07.
  - Note: a Rust function yields when its result type is `Yield`, through the associated constant
    `IntoLuaMulti::YIELDS`, which only `Yield` sets. The VM's side is `Vm::resume_coroutine` and
    `Vm::close_coroutine` in `crates/vm/src/vm/task.rs`, which run a coroutine as a call from the
    host with a budget of its own, and `OnLimit`, which the resume request's `Purpose::Task`
    carries.
  - Note: measured: the pause test in `crates/lunite/tests/tasks.rs` runs in 21 resumes of at
    most 25 instructions each, and prints what a run with no limit prints. A pause is checked only
    when `Heap::count_instruction` refuses an instruction, so a native function's work units, such
    as `string.rep`'s, still stop the task with the limit's error.
  - Note: `cargo xtask coverage` reports 100% of lines (34,931) and regions (46,121) after M3.14.
  - Note (from M3.5): `Heap::count_instruction` returns `Error::InstructionLimit` when a call's
    budget runs out, and `Vm::call` then unwinds every frame and holds the finalizers that wait
    (ADR-0059), so `Poll::OutOfBudget` needs the instruction to stop without unwinding, for a task
    spawned with `pause_on_limit`.
  - Note (from M3.13): a resume request carries a `Purpose` (`crates/vm/src/vm/thread.rs`) that
    says what the end of the resume does for the native function that asked for it: `wrap`'s
    function raises the coroutine's error where `coroutine.resume` returns `false`. The main thread
    has an object since M3.13, which `Vm::main_thread` gives (ADR-0065).
  - Note: added on 2026-11-24, when the owner asked for four embedding improvements to draft
    (ADR-0037). It is listed where it is to be done, after M3.13.
  - Note: 2026-11-24, the owner accepted ADR-0037 (scripts that wait on the host).
  - Note (from M3.1): A Rust function runs inside `run` in `crates/lunite/src/function.rs`,
    which holds the native function's `NativeCall`, so a `Yield` result can end the call with
    `NativeCall::yield_values`. `Lua::create_thread` makes a coroutine, and
    `using_a_handle_after_its_state_is_dropped_returns_state_dropped` in
    `crates/lunite/tests/handles.rs` is where a task joins invariant 1 of
    [`specs/lunite.md`](specs/lunite.md#invariants).
  - Depends: M3.1, M3.5, M3.13
  - Do:
    - Build `Yield` for Rust functions, `Lua::spawn`, `Task::resume`, and `pause_on_limit`, as
      [`specs/vm.md`](specs/vm.md#coroutines) describes.
  - Accept:
    - A script that calls a host `wait()` three times yields three times, and the host resumes it
      to its end.
    - A task with `pause_on_limit` that loops past one call's budget pauses, goes on in the next
      call from the same instruction, and gives the same output as a run with no limit.
    - A `string.rep` that runs out partway stops the task with the limit error.
  - Verify: `cargo test -p lunite --locked`

- [x] **M3.15 — lunite: a clock and a hash seed from the host**
  - Note: built on 2026-12-07 as ADR-0067 decided, with the owner's four choices of that day: the
    host's clock is a `Clock` trait, `lunite_vm::Clock`, which `lunite` re-exports, with
    `time()`, the whole seconds since the Unix epoch, and `processor_time()`, a `Duration`.
    `Options::clock` holds an `Rc<dyn Clock>`, and its default, `None`, gives each state a
    `SystemClock` made as the state is, whose processor clock counts the wall time since then, from
    `Instant`. `Options` is still `Clone` and `Debug`, but no longer `Copy` or `Eq`, and its
    builders are no longer `const fn`. `Vm::set_clock`, `Vm::clock`, `NativeCall::clock`, and
    `Lua::clock` hand the clock to the VM, to native functions, and to the host. On
    `wasm32-unknown-unknown`, `SystemClock` doesn't exist, a state given no clock has none, and
    `Heap::new` takes the fixed seed 0.
  - Note: 2026-12-07, the owner's choice (ADR-0067): the check that `os.time` is absent on the web
    without a clock and gives the host's time with one moved to M3.16, which builds `os.time`, so
    the acceptance below names the state's clock instead.
  - Note: checked by hand on 2026-12-07, as the owner chose, since Rust's test harness can't run in
    a browser until M3.25: a WebAssembly module built for the check, kept outside the repository,
    ran in headless Google Chrome 158.0.8127.107. There, a state made with `Options::default()`
    drew 6054889791037555630 from `math.random(0)` both times it ran, as a state given
    `hash_seed(0)` drew in the browser and natively; given seed 1, both targets drew
    787095673524714960. The default state had no clock, and a state given a clock that reads
    `Date.now()` read the browser's time.
  - Note: `cargo xtask coverage` reports 100% of lines (35,015) and regions (46,231) after M3.15.
  - Note: added on 2026-11-24, when the owner chose the web as a platform (ADR-0027). It is listed
    where it is to be done, before M3.16, whose time functions use it.
  - Note (from M3.12): `math.random`'s seeds come from `Heap::make_seed`, which draws from the
    state's seed, so they follow the host's seed once this task passes it, with no change of their
    own (ADR-0064: seeds from a keyed hash of the state's seed).
  - Depends: M3.1
  - Do:
    - Add `Options::clock`, and use it and `Options::hash_seed` where the standard library has no
      clock or source of randomness, as [`specs/lunite.md`](specs/lunite.md) describes
      (ADR-0028).
  - Accept:
    - On `wasm32-unknown-unknown`, a state given no clock has none and one given a clock reads the
      host's, and a state given no seed uses the fixed seed.
  - Verify: `cargo test -p lunite --locked`;
    `cargo build -p lunite --target wasm32-unknown-unknown --locked`

- [x] **M3.16 — stdlib: `io` and `os`, under the file access policy**
  - Note: built on 2026-12-08 as ADR-0068 decided, with the owner's four choices of that day:
    `Options::file_access(FileAccess)` and `Options::os(Os)` grant `io`, `dofile`, `loadfile`, and
    the rest of `os` until M3.21 moves both into `Libraries`; the standard files go through the
    host's output sink, error sink (`Lua::set_error_sink`), and input source
    (`Lua::set_input_source`); `Clock::zone` gives the local time zone, UTC by default; and
    `lunite run` grants every file, the whole `os` library, and the process's standard streams,
    and exits with the status of `os.exit`. `os.exit` writes what each open file's buffer holds and
    raises `Error::Exit`, which no protected call catches and which ends no process.
  - Note: `tests/conformance/io.lua` prints 157 lines and `tests/conformance/os.lua` 80, recorded
    from PUC-Rio Lua 5.5.1 for their twins under `TZ=UTC`, and `tests/extensions/files.lua` prints
    52 lines written from the specs. The conformance runner gives each script
    `FileAccess::ReadWrite` of a folder of its own, and its binary pass copies each script to a
    folder of its own. The libraries add 7,984 bytes to the runner's states, so every stored
    collection log was recorded again, and each difference was read: bytes moved, collections a few
    instructions later, one collection fewer in `tostring.log`, and in `gc.log` each table's ID four
    higher. The fuzz target's state takes 33,516 bytes, so a source of up to 5,767 bytes can be
    read, which is still every program but four that `generate_program` writes from seeds 0 to
    199,999.
  - Note: PUC-Rio's `pcall` calls a function with its arguments where they lie on the stack, but
    Lunite's copies them, so `pcall(f.read, f, ...)` with 333,330 formats overflows the stack
    where PUC-Rio reads, and with 499,999 the copy's own overflow passes every `pcall`. The
    difference comes from the protected calls that M2.14 built in the VM, not from `io`, and is
    left for a task of its own; `crates/stdlib/tests/io.rs` calls `read` from a Lua function
    instead.
  - Note: 2026-12-09, ADR-0069 makes `pcall` and `xpcall` call their arguments where they lie, as
    M2.14's note of that day says, so `pcall(f.read, f, ...)` now reads 499,985 formats, and with
    499,986 returns `false` and `stack overflow (too many arguments)`, as a call from a Lua
    function does. The note above overstated the old overflow: it passed only the `pcall` whose
    copy overflowed, and a protected call around that one caught it. The numeric `for` stops before
    its end, so the test in `crates/stdlib/tests/io.rs` stored one format fewer than its comment
    said; it now stores the 499,986 and 499,985 formats its comment names.
  - Note: checked by hand on 2026-12-08, as M3.15's check was, since Rust's test harness can't run
    in a browser until M3.25: a WebAssembly module built for the check with Rust 1.100.0, kept
    outside the repository, ran in headless Google Chrome 158.0.8127.107. There, a state made with
    `Options::default()` had neither `os.time` nor `os.clock`, `os.date('!%Y', 0)` gave `1970`, and
    `os.date()`, with no time to write, raised an error; a state given a clock that reads
    `Date.now()` gave the browser's time, 1796721176, from `os.time()`, and the year 2026 from
    `os.date('*t')`.
  - Note: `cargo xtask coverage` covered all 37,281 lines and 49,634 regions on 2026-12-08, and
    `cargo xtask fuzz interpreter --seed 0 --seconds 60` made 45,000 runs with none failing.
  - Note: 2026-12-03, the owner's choice (ADR-0054): `dofile` and `loadfile` moved here from M2.17,
    to be built under the file access policy, as the sandbox spec gives them only to a state
    granted file access.
  - Note: 2026-12-04, the owner's choice (ADR-0058): userdata moved from M3.1 to M3.2, and file
    handles are userdata, so this task depends on M3.2.
  - Note (from M3.15): 2026-12-07, the owner's choice (ADR-0067): this task takes M3.15's check
    that `os.time` is absent on `wasm32-unknown-unknown` without a clock and gives the host's time
    with one. The time functions read the state's clock with `NativeCall::clock`, which gives `None`
    on the web without the host's clock: `Clock::time` gives whole seconds since the Unix epoch,
    and `Clock::processor_time` a `Duration`, which `os.clock` returns in seconds. The standard
    clock counts the wall time since the state was made as its processor time, an intended
    difference from PUC-Rio's `os.clock`, which the stdlib spec lists. This task decides how
    `os.date` and `os.time` with a table find the local time zone, which the standard library
    doesn't give, for example by a method of `Clock` with a default body. Until M3.25's web runner,
    the web check runs by hand in a headless browser, as M3.15's did.
  - Note (from M3.2): `lunite-stdlib` reaches userdata through the VM, not through `lunite`:
    `Heap::create_userdata` takes the Rust value as an `Rc<dyn Any>` and a number of user values,
    `Heap::userdata` gives the `Rc` back to downcast, and `Heap::set_metatable` gives a userdata its
    own metatable and marks it for finalization when the metatable has `__gc`.
  - Depends: M3.2, M3.5, M3.15
  - Do:
    - Build §6.8 and §6.9, the file access policies of [`specs/sandbox.md`](specs/sandbox.md#file-access),
      and `os.exit` returning an exit error.
    - Build the base functions `dofile` and `loadfile` under the file access policy, with the VM's
      load of text that M2.17's `load` uses (ADR-0054).
    - Show file handles by their IDs in `tostring` (ADR-0019).
  - Accept:
    - Every escape path in the sandbox spec's tests is refused under a directory policy.
    - On `wasm32-unknown-unknown`, `os.time` is absent without a clock and gives the host's time
      with one (moved from M3.15, ADR-0067).
  - Verify: `cargo test -p lunite --test hostile_sandbox --locked`;
    `cargo build -p lunite --target wasm32-unknown-unknown --locked`

- [x] **M3.17 — stdlib: `package` and `require`**
  - Note (from M2.17): the registry's `_LOADED`, which `open_base` makes with `_G` naming the
    table of globals, is `package.loaded`; argument errors already search its tables for a
    function's name, as PUC-Rio's `pushglobalfuncname` does, so `string.rep` will be named
    `string.rep` once `_LOADED.string` holds it (ADR-0054). The searchers can compile a module's
    text with `NativeCall::load_text`.
  - Note (from M3.16): `read_chunk` in `crates/stdlib/src/io.rs` reads a chunk as `luaL_loadfilex`
    does, past a byte order mark and a first line that starts with `#`, at most the state's source
    length, and `FileAccess::resolve` in `crates/stdlib/src/files.rs` keeps a path inside a
    directory policy's directory, should a searcher read files. `_LOADED.io` and `_LOADED.os` hold
    those libraries, so an argument error raised through `pcall` names `io.open` or `os.date`.
  - Note: built on 2026-12-09 as ADR-0070 decided, with the owner's two choices of that day: a
    `Loader` trait, which `FileAccess` implements and `Options::package(loader)` takes until M3.21
    moves it into `Libraries`, and the default path `./?.lua;./?/init.lua` on every target.
    `lunite run` grants `FileAccess::Unrestricted` as the loader, and the conformance runner a
    read-only policy on the script's folder, so `tests/conformance/require.lua` finds its modules
    in `tests/conformance/require/` and its twin finds copies of them in
    `tests/conformance/reference/require/`; the binary pass copies the folder beside the script.
  - Note: `tests/conformance/require.lua` prints 75 lines, recorded from PUC-Rio Lua 5.5.1 for its
    twin, which removes PUC-Rio's two C searchers and sets the same path, and
    `tests/extensions/package.lua` prints 23 lines written from the specs. Circular `require`
    behaves as in PUC-Rio: a module that requires itself while it runs, directly or through
    others, runs again, since `package.loaded` doesn't hold it yet. Modules that require each other
    with no end raise `C stack overflow` at 200 nested plain calls, where PUC-Rio's parser reaches
    the same limit first and raises it as an error loading the module, an intended difference
    that ADR-0070 records and `crates/stdlib/tests/package.rs` checks. `package.searchpath` checks
    its arguments from the last, as PUC-Rio built by GCC does.
  - Note: the library adds 2,194 bytes to the runner's states, or 2,114 to those whose script
    holds the empty string, which `package.cpath` already is, so every stored collection log was recorded again,
    and each difference was read: bytes moved, collections a few instructions later, one
    collection fewer in `math.log` and `pack.log`, and in `gc.log` each table's ID three higher,
    for the tables `package`, `package.searchers`, and `_PRELOAD`. The fuzz target's state takes
    35,710 bytes, so a source of up to 5,754 bytes can be read, which is still every program but
    four that `generate_program` writes from seeds 0 to 199,999.
  - Note: `cargo xtask coverage` covered all 37,705 lines and 50,233 regions on 2026-12-09, and
    `cargo xtask fuzz interpreter --seed 0 --seconds 60` made 30,000 runs with none failing, with a
    corpus input of its own for `package`, `fuzz/corpus/interpreter/package.lua`, which runs to its
    end under the target's limits.
  - Depends: M3.16
  - Do:
    - Build `require` with the preload and Lua searchers through the host's loader, and
      `package.loadlib` returning an error (ADR-0017), and add `tests/conformance/require/`.
  - Accept:
    - Modules load once, circular `require` behaves as in PUC-Rio Lua 5.5.1, and `package.loadlib`
      returns `nil` and a message.
  - Verify: `cargo test -p lunite --test conformance --locked`

- [x] **M3.18 — lunite: modules a host adds for `require`**
  - Note: added on 2026-11-24, when the owner asked for four embedding improvements to draft
    (ADR-0036). It is listed where it is to be done, after M3.17.
  - Note: 2026-11-24, the owner accepted ADR-0036 (modules a host adds for `require`).
  - Note: 2026-12-09, the owner chose that the host's modules load into a cache of their own, not
    the registry's `_LOADED`, so `require("string")` is found only with `package`, and that
    `module 'x' not found` carry its hint as a new VM error kind, `Error::ModuleNotFound`
    (ADR-0071: the host's modules' cache, and the error of a module not found).
  - Note: built as `lunite_stdlib::open_require`, `add_module`, and `add_source_module` in
    `crates/stdlib/src/package.rs`, which `Lua::new` and `Lua::add_module` and
    `Lua::add_source_module` call. The first module the host adds makes the registry's
    `_HOST_MODULES`, so no state without host modules holds more bytes, and no stored collection
    log changed. A source module's chunk is named `=name` and gets the name and `:host:`.
    `NativeCall::error_leaves_script` and `NativeCall::did_you_mean` let `require` raise the error
    kind with its hint only when the error leaves the script. The tests are in
    `crates/lunite/tests/modules.rs`.
  - Note (from M3.17): `open_package` in `crates/stdlib/src/package.rs` sets `require` only in a
    state whose host grants `package` with `Options::package(loader)` (ADR-0070: the host's loader,
    the default path, and two searchers). `require` reads `package.searchers` from the `package`
    table at each call and tries each from 0 to the first `nil`, as `find_loader` does, then calls
    the loader and stores its value in the registry's `_LOADED`, which `base::loaded` returns, as
    `store` does; a state without `package` needs a `require` of its own that finds the host's
    modules, and one with `package` must try them before `package.searchers[0]`. A source module
    can be compiled as the Lua searcher compiles a file, by `load_module`, whose syntax errors
    `require` raises after `error loading module`.
  - Depends: M3.17
  - Do:
    - Build `Lua::add_module`, `Lua::add_source_module`, and `require` in every state, as
      [`specs/sandbox.md`](specs/sandbox.md#libraries) describes.
  - Accept:
    - In a state without `package`, `require("game")` returns the host's module, loads a source
      module once, and raises `module 'x' not found` with a hint for an unknown name.
    - With `package` granted, host modules are found before its searchers.
  - Verify: `cargo test -p lunite --locked`

- [x] **M3.19 — stdlib: the `debug` library**
  - Note (from M2.17): `Vm::registry` is the table `debug.getregistry` returns; it holds
    `_LOADED` and the base library's `_NEXT` and `_IPAIRS`, the functions `pairs` and `ipairs`
    return (ADR-0054). `Vm::load_text` copies the chunk's name into each prototype, so
    `debug.getinfo(f).source` has the whole name, even a long source that `load` names itself.
  - Note (from M2.11): `debug.setmetatable` is `Heap::set_metatable`, which takes any value, and
    `debug.getmetatable` is `Heap::metatable`, without `__metatable`.
  - Note (from M3.2): `Heap::user_value` and `Heap::set_user_value` in `crates/vm/src/userdata.rs`
    count user values from 0; past the last, the first gives `None` and the second returns `false`
    and changes nothing, as `lua_getiuservalue` and `lua_setiuservalue` report one a userdata lacks,
    which `debug.getuservalue` and `debug.setuservalue` need.
  - Note (from M3.18): once the host adds a module, the registry also holds `_HOST_MODULES`, which
    maps each name to its module or, for a source module not yet loaded, to a userdata with no
    metatable that holds the source (ADR-0071). `debug.getregistry` gives scripts this table, so
    a script with `debug` can replace a host's module.
  - Note: 2026-12-10, the owner chose three things, each the recommended option: all 16 functions
    of §6.10 in this task, hooks included; `Options::debug()` to grant the library until M3.21; and
    the host as the main thread's last level, shown as `[C]: in ?` (ADR-0072: `debug` built on a
    list of native calls in progress, hooks run as plain calls, `Options::debug`, and the host as
    the main thread's last level). The record also lists what the agent chose the same day.
  - Note: built as `lunite_stdlib::open_debug` in `crates/stdlib/src/debug.rs`, a port of
    PUC-Rio's `ldblib.c` and `luaL_traceback`, on the VM's levels and hooks in
    `crates/vm/src/vm/debug.rs`: each thread's list of native calls in progress, which
    `NativeCall::stack_levels` reads with the frames, and hooks run by the interpreter's loop as
    plain calls. The task reached the bytecode crate, for the `DebugInfo` fields
    `line_defined`, `last_line_defined`, and `running_name`, the compiler, which sets them, and the
    `lunite` and cli crates, for `Options::debug()`, as ADR-0072's context foresaw. An error in a
    local function that calls itself now names it `upvalue 'f'`, as PUC-Rio's does, which
    `tests/conformance/errors.lua` prints.
  - Note: `tests/conformance/debug.lua` prints 242 lines, recorded from PUC-Rio Lua 5.5.1 for its
    twin, which keeps each statement on its line and adds 1 to each number of a local, an upvalue,
    and a user value. `tests/extensions/debug.lua` prints 11 lines written from the specs, for the
    intended differences that ADR-0072 and `docs/specs/stdlib.md` list, among them `activelines`,
    which has a function's first line when a function-wide local's `UNASSIGN` runs there.
  - Note: each thread's object grew from 304 bytes to 392 and each prototype's from 232 to 256, and
    the runner's states hold the `debug` table, so every stored collection log was recorded again,
    and each difference was read: bytes moved; in `gc.log` each table's ID one higher, for the
    table `debug`; and in seven logs collections a few to a few hundred instructions earlier or
    later, as the allocations the schedule counts changed, `errors.log` also for the cases
    `errors.lua` gained. `crates/vm/tests/coroutines.rs` checks the new thread charge, 392 and
    391 where it checked 304 and 303. The fuzz target's state takes 38,084 bytes, so a source of
    up to 5,741 bytes can be read, which is still every program but four that `generate_program`
    writes from seeds 0 to 199,999.
  - Note: left for later: `Heap::active_lines` copies a prototype's lines into a vector that no
    charge counts, at most 4 bytes for each word of the function's code, which the prototype's
    charge already counts once, before `getinfo` makes room for the table it fills.
  - Note: `cargo xtask coverage` covered all 39,232 lines and 52,183 regions on 2026-12-10, and
    `cargo xtask fuzz interpreter --seed 0 --seconds 60` made 36,000 runs with none failing, with a
    corpus input of its own for `debug`, `fuzz/corpus/interpreter/debug.lua`, which runs to its
    end under the target's limits.
  - Depends: M2.16
  - Do:
    - Build §6.10 on Lunite's frames, with locals and upvalues numbered from 0 (ADR-0024), and
      add `tests/conformance/debug.lua`.
    - Make `debug.upvalueid` return the upvalue's ID as an integer (ADR-0019).
  - Accept:
    - `debug.traceback` and `debug.getinfo` print PUC-Rio's output for the script's twin.
  - Verify: `cargo test -p lunite --test conformance --locked`

- [x] **M3.20 — bytecode: precompiled chunks and the verifier**
  - Note: 2026-12-10, the owner's choices (ADR-0073): `Options::binary_chunks()` grants scripts
    precompiled chunks until M3.21 moves the switch into `Libraries`, and without it `load` reads
    text only and `string` has no `dump`; `Chunk::mode(ChunkMode)` reads a host's chunk as text
    unless the host asks for binary, whatever the grant; a stripped chunk keeps what PUC-Rio's
    keeps, `line_defined` and `last_line_defined`, and a missing line shows as `-1`; and
    `DebugInfo::source` is an `Arc<[u8]>` that a chunk's prototypes share.
  - Note: the format is version 1, in `crates/bytecode/src/chunk.rs`, with numbers in LEB128 and
    the differences of lines and spans zigzag. The reader counts each buffer it allocates against
    64 bytes for each byte of the chunk, `MEMORY_PER_BYTE`, and against the caller's memory, and
    nests prototypes at most 200 levels, `MAX_NESTING`; a counting allocator would need `unsafe`.
    `Vm::dump` makes room for three times what a function's prototypes take before it writes,
    and drops type hints, which a state's prototypes don't keep.
  - Note: the `chunk` fuzz target found, at run 43,049 from seed 0, a verified chunk whose
    `APPEND` adds to a register that holds a string, which the VM refused with `InvalidCode`. The
    verifier checks the code's structure, not what a register holds when it runs, so the target
    fails a stale handle, a panic, a crash, or a hang, and not `InvalidCode` (ADR-0073). The input
    is saved in `fuzz/regressions/chunk/` and replays as passed. On 2026-12-11 the owner chose to
    keep `InvalidCode` a pass for the target. After that change, one million runs from seed 0
    failed none, on 2026-12-11, in about 30 minutes of a debug build. Two changes came after that
    run and change no behavior: the reader's upvalues read in one closure, and `VerifyError`'s
    text written at once, each for coverage of a path no input takes.
  - Note: the conformance runner grants binary chunks, which adds 108 bytes to its states, so
    every stored collection log was recorded again, and each difference was read: each line 108
    bytes higher, and six collections 1 to 10 instructions later. `tests/extensions/chunks.lua`
    prints 17 lines written from the specs.
  - Note: `check` in `crates/compiler/tests/generate.rs` and `verify` in `fuzz/src/compiler.rs`
    still check the verifier's rules themselves, beside calls to the verifier, as ADR-0073 leaves
    for a later change.
  - Note: ADR-0029's trigger fired: the full chunks of the 22 conformance scripts, each named
    `@<file>`, take 178,449 bytes, and 137,268 without their spans, so the spans make them 30%
    larger, past the quarter the record names; stripped, they take 106,184 bytes. Measured on
    2026-12-10; whether to store the spans more compactly is the owner's decision.
  - Note (from M2.21): `verify` in `fuzz/src/compiler.rs` checks the verifier's rules on every
    prototype the `compiler` fuzz target compiles, and more than `check` in
    `crates/compiler/tests/generate.rs` does: every constant an instruction names, a string where
    it names a field or a variable, a `JMP` after each test, no skip past the end, and each child's
    upvalues. The verifier can replace both, and both show where the compiler's code meets each
    rule. A test's `JMP` and a `FORLOOP`'s `back` of `skip + 1` are rules the compiler keeps that
    the spec's list doesn't name.
  - Note (from M2.15): `DebugInfo::spans` holds a `ByteRange` of byte offsets for each word of code,
    which a chunk must carry for an error to point inside a line; ADR-0029 says to revisit if the
    spans make the conformance scripts' chunks more than a quarter larger. A verifier that checks
    them has each span's `start` at most its `end`.
  - Note (from M2.17): base `load` reads text only, and gives
    `attempt to load a binary chunk (mode is 't')`, the mode without `b`, for a chunk that starts
    with the byte 27 (ADR-0054); this task reads such a chunk when the mode and the host allow it.
  - Note (from M2.8): Every `goto` and `break` leaves a `CLOSE 0` after its `JMP` that never runs,
    as PUC-Rio's does, so the verifier must accept code that no path reaches. `check` in
    `crates/compiler/tests/generate.rs` also checks that each `FORPREP` skips to its `FORLOOP`, each
    `TFORPREP` jumps to its `TFORCALL` and `TFORLOOP`, and each loop's jump back lands after its
    `FORPREP` or `TFORPREP`.
  - Note (from M2.7): `check` in `crates/compiler/tests/generate.rs` checks the compiler's
    prototypes against the structural rules the verifier will enforce; the verifier can replace it.
  - Note (from M2.1): `Instruction::decode` already refuses a byte that names no opcode, 128 to 255
    included, and an unused operand that isn't 0. A prototype holds its children, so cloning,
    comparing, and dropping one recurse once for each level, and the chunk reader must bound how
    deeply a chunk's prototypes nest.
  - Note (from M3.19): `DebugInfo` gained three fields that a chunk must carry for `debug.getinfo`
    and error messages to give what they give for a chunk loaded from text: `line_defined` and
    `last_line_defined`, the lines of `function` and its `end`, 0 in a main chunk, and
    `running_name`, the name of the local function whose running closure `LOADSELF` loads, which
    names it `upvalue 'f'` (ADR-0072). A chunk that `string.dump` strips may drop `running_name`,
    as PUC-Rio's stripped chunk drops the upvalue's name.
  - Depends: M2.18
  - Do:
    - Build the chunk format, `string.dump`, binary `load`, and the verifier of
      [`specs/bytecode.md`](specs/bytecode.md#verifier), plus the `chunk` fuzz target.
  - Accept:
    - Each verifier rule rejects a chunk that breaks only that rule, and one million mutated
      chunks from seed 0 crash nothing.
  - Verify: `cargo test -p lunite-bytecode --locked`;
    `cargo xtask fuzz chunk --seed 0 --runs 1000000`

- [x] **M3.21 — lunite: the library allowlist**
  - Note: 2026-12-11, the owner's choices (ADR-0074): `Libraries` is a set of flags that `|`
    combines and `-` takes apart, with `NONE`, `SAFE`, and `ALL` as constants, and the file access
    policy and the loader stay apart from it, as `Options::file_access`, `NoFiles` by default, and
    `Options::loader`, which `package` uses in place of the policy. Every library has a flag, the
    ones on by default included, and `require` stays in every state.
  - Note: the flags are `BASE`, `STRING`, `TABLE`, `LIST`, `TUPLE`, `SET`, `MATH`, `UTF8`,
    `COROUTINE`, `OS_TIME`, `OS_SYSTEM`, `IO`, `PACKAGE`, `DEBUG`, and `BINARY_CHUNKS`, in
    `crates/lunite/src/libraries.rs`, and no two grant the same function. `lunite_stdlib::Os`
    gained `System`, the rest of `os` without its time functions. `Options` lost `os`, `package`,
    `debug`, and `binary_chunks`, its `file_access` is a `FileAccess`, no longer an `Option`, and
    `lunite` no longer re-exports `Os`. The libraries open in the order they did, so no stored
    collection log changed.
  - Note: `hostile_sandbox.rs` lists a state's names through the host's API, which reads a table as
    a `HashMap`, so a state without the base library lists its names too. A `SAFE` state has 127
    names, `require` among them, an `ALL` state 175, and a script in a `SAFE` state finds each of
    the 48 others absent. The address test reads `/proc/self/maps`, so it runs on Linux and Android
    only.
  - Note (from M3.20): until this task, `Options::binary_chunks()` sets the public field
    `binary_chunks`, which lets scripts load precompiled chunks with `load`, `loadfile`, `dofile`,
    and `require`, and write them with `string.dump`, through `Vm::set_binary_chunks` (ADR-0073).
    This task moves the switch into `Libraries`, as the sandbox spec's row "Precompiled chunks"
    lists it, off in `SAFE`; `Chunk::mode` stays the host's own. `lunite run` and the
    conformance runner grant it, and `hostile_sandbox.rs` checks a state without it.
  - Note (from M3.11): `list`, `tuple`, and `set` are libraries of their own, which `open_list`,
    `open_tuple`, and `open_set` put in a state, and `open_base` no longer holds `set` (ADR-0063:
    callable collection libraries). Each library also gives its type a shared metatable, so a state
    without one has no methods on that type's values.
  - Note (from M3.16): until this task, `Options::file_access(FileAccess)` grants `io`, `dofile`,
    and `loadfile`, and `Options::os(Os::All)` the rest of `os`, whose time functions every state
    gets with the default `Os::Time` (ADR-0068). This task moves both switches into `Libraries` and
    keeps `FileAccess`. `hostile_sandbox.rs` already holds the tests of the sandbox spec's
    invariants 4 and 5: the paths that leave a directory, and `os.exit`.
  - Note (from M3.17): until this task, `Options::package(loader)` grants `package` and `require`
    with a `Loader`, which `FileAccess` implements (ADR-0070); this task moves that switch into
    `Libraries` too. `lunite run` and the conformance runner grant it, and `hostile_sandbox.rs`
    checks that a directory policy as the loader finds no module outside its directory.
  - Note (from M3.18): every state has `require`: `Lua::new` calls `open_package` when the host
    grants `package` and `open_require` when it doesn't, so `Libraries` keeps `require` on in
    every set, `SAFE` included, and turns only `package` on and off (ADR-0036, ADR-0071).
  - Note (from M3.19): until this task, `Options::debug()` sets the public field `debug`, which
    grants the `debug` library (ADR-0072); this task moves that switch into `Libraries`, with
    `debug` off in `SAFE` and on in `ALL`. `lunite run` and the conformance runner grant it,
    and the example of `Lua::new` checks that a default state has no `debug`.
  - Depends: M3.5, M3.17, M3.19, M3.20
  - Do:
    - Build library selection, `Libraries::SAFE`, and `Libraries::ALL`, and the escape-attempt
      tests of [`specs/sandbox.md`](specs/sandbox.md#tests).
  - Accept:
    - A `SAFE` state has exactly the functions the sandbox spec lists.
  - Verify: `cargo test -p lunite --test hostile_sandbox --locked`

- [x] **M3.22 — lunite: finite limits by default**
  - Note (from M3.5): `Limits::DEFAULT` in `crates/vm/src/limits.rs` is what a new heap and
    `Limits::default()` start from: no memory or instruction limit, and sources of 16 MB.
    `lunite::Limit`'s text, from the VM's `Error::MemoryLimit` and `Error::InstructionLimit`,
    names no setting yet.
  - Note: added on 2026-11-24, when the owner asked for five improvements to draft (ADR-0030). It
    is listed where it is to be done, after M3.21.
  - Note (from M1.8): `lunite_syntax::Limits` holds only `source_len`: its default is 16 MB, and
    its `trusted()` allows `MAX_SOURCE_LEN`, the most the lexer reads, so `Options::trusted()` maps
    to it. The nesting depth has no setting, so no limit error names one for it.
  - Note: 2026-11-24, the owner accepted ADR-0030 (finite limits by default).
  - Note (from M2.19): `execute` in `crates/cli/src/run.rs` makes the state of `lunite run` with
    `Options::default()`, which ADR-0030 replaces with `Options::trusted()`.
  - Note (from M3.21): libraries and the files they reach are two settings (ADR-0074), so
    `Options::trusted()` grants `Libraries::ALL`, and this task decides whether it also sets
    `FileAccess::Unrestricted`, as `execute` in `crates/cli/src/run.rs` does now.
  - Note: 2026-12-11, the owner's choice (ADR-0075: a trusted state reaches every file):
    `Options::trusted()` is `Options::default()` with `Libraries::ALL`, `Limits::none()`, and
    `FileAccess::Unrestricted`. The agent chose the rest the same day: `Limits::default()` holds the
    defaults of ADR-0030, 268,435,456 bytes, 1,000,000,000 instructions, and 16,777,216 bytes of
    source, and a new heap starts with them; `Limits::none()` reads sources of up to
    `lunite_syntax::MAX_SOURCE_LEN`; and each limit's message ends with the method of `Limits`
    that raises it, `(Limits::memory)`, `(Limits::instructions)`, or `(Limits::source_len)`.
  - Note: On the development machine, with other builds running, a test build ran about 2.7 million
    instructions a second and a release build about 35 million, so `while true do end` alone would
    take about 6 minutes to reach the default instruction limit under `cargo test`.
    `hostile_sandbox.rs` first counts 999,948,288 work units with `string.rep` of a 64 KB piece, in
    about 0.7 s, and the loop runs the rest.
  - Note: The tests that need no limit set `Limits::none()`: the conformance runner, as PUC-Rio's
    `lua` has none; the `State` of `crates/stdlib/tests/` `string.rs`, `table.rs`, `collections.rs`,
    `chunks.rs`, `io.rs`, `os.rs`, and `package.rs`, whose helpers say they run with no limits;
    `format_refuses_a_text_longer_than_memory_can_hold` in `crates/vm/tests/library.rs`; and
    `work_left_counts_down_from_the_instruction_limit_and_spend_stops_at_it` in
    `crates/vm/tests/natives.rs`, which now checks a new heap's budget of 1,000,000,000 first.
  - Depends: M3.5, M3.21
  - Do:
    - Set the default limits of ADR-0030, add `Options::trusted()` and `Limits::none()`, and name
      the setting that raises a limit in each limit error, as
      [`specs/sandbox.md`](specs/sandbox.md#limits) describes.
  - Accept:
    - A state made with `Options::default()` stops `while true do end` at the instruction limit,
      and a table that keeps growing at the memory limit, each with an error that names its
      setting.
    - A state made with `Options::trusted()` runs a script that needs more than the defaults to its
      end.
  - Verify: `cargo test -p lunite --test hostile_sandbox --locked`

- [x] **M3.23 — cli: options for `lunite run`**
  - Note: 2026-11-24, the owner accepted ADR-0030 (finite limits by default): `lunite run` uses
    `Options::trusted()`, and `--sandbox` the defaults.
  - Note (from M2.19): `run_command` in `crates/cli/src/args.rs` reads `run`'s options, `-W` so
    far, into a `Script`. `-e`, `-l`, and `LUNITE_INIT` run before the script and may change the
    global `arg`, so the script's `...` should then come from `arg` as `lua`'s `pushargs` reads it,
    not from `Script::args` (ADR-0057). The chunk that sets `arg` is `ARG` in
    `crates/cli/src/run.rs`.
  - Note (from M3.16): `execute` in `crates/cli/src/run.rs` gives the state
    `FileAccess::Unrestricted` and `Os::All`, connects `io.stderr` and `io.stdin` to the process's
    streams, and ends the binary with the status of `os.exit`, dropping the state first only for
    `os.exit(n, true)` (ADR-0068). `--sandbox` gives neither option, so `io` is absent.
  - Note (from M3.21): `execute` gives `Libraries::ALL` and `FileAccess::Unrestricted`, and
    `--sandbox` gives the default `Libraries::SAFE`, whose state has no `io` (ADR-0074).
  - Note (from M3.22): `execute` makes the state with `Options::trusted()`, which holds
    `Libraries::ALL`, `FileAccess::Unrestricted`, and `Limits::none()` (ADR-0075), so `--sandbox`
    gives `Options::default()`, whose limits are finite, and keeps the process's streams. `run`
    still reads the script's own file under `lunite_syntax::Limits::default()`, at most 16 MB,
    as `parse` reads one.
  - Note: 2026-12-11, built from the source of PUC-Rio Lua 5.5.1's `lua.c` on lua.org, in the order
    of its `pmain`: `run` sets `arg`, runs `LUNITE_INIT`, turns warnings off, takes `-e`, `-l`,
    and `-W` in the order given, and then reads and compiles the script before it reads the
    script's `...` back from `arg`, from `arg[1]` to `arg[#arg - 1]`, as `#` counts from 0. The
    code of `-e` and `LUNITE_INIT` loads as text only, as `lua`'s `dostring` loads it with mode
    `t`, and `-l mod-v1` stores `require("mod-v1")` in `mod`, as Lua 5.5's `dolibrary` leaves out
    what follows `LUA_IGMARK`, `-`.
  - Note: The agent chose the rest the same day. `run -e code` needs no script, as `lua -e` needs
    none, and `arg[0]` is then the program's name. `-l` calls `require` from the host, so its
    errors name no place, as in `lua`. `--sandbox` reads the script and the file of
    `LUNITE_INIT` as text only, since `Options::default()` grants no precompiled chunks, and
    still runs `LUNITE_INIT`, in the sandboxed state. More than 1,000,000 arguments,
    `LUAI_MAXSTACK`, give `stack overflow (too many arguments to script)`, and fewer that don't
    fit the VM's stack with the function and the chunk's registers give `stack overflow`: a chunk
    of three registers takes 999,996 arguments. `lua`'s `-i`, `-v`, and `-E` stay unknown options
    of `run`.
  - Depends: M3.21
  - Do:
    - Add `-e`, `-l`, and `--sandbox`, as PUC-Rio's `lua` handles them, and `LUNITE_INIT` where
      `lua` reads `LUA_INIT` (ADR-0024).
  - Accept:
    - `lunite run --sandbox` refuses `io.open`, and `-e` and `-l` behave as in `lua`.
  - Verify: `cargo test -p lunite-cli --locked`

- [x] **M3.24 — cli: an interactive prompt**
  - Note: 2026-12-11, the user chose a compiler option for the prompt's top level over `global *`
    in each chunk, which would also make the names that a chunk's functions assign global:
    `lunite-compiler`'s `TopLevel::Globals`, through `resolve_with` and `compile_with`, makes
    the names that the main function assigns globals and leaves nested functions as they are.
    `lunite-vm`'s `Vm::load_text_with` and the embedding API's `Chunk::top_level` pass it on,
    and `Chunk::env` gives each chunk the session's table as its `_ENV`.
  - Note: built in `crates/cli/src/prompt.rs`, with the state made by `execute` and `prepare` in
    `crates/cli/src/run.rs`, which `run` shares. The prompt writes its banner, `>>> `, `... `, and
    errors to standard error, as Python does, so piped output holds only the values; `lua` writes
    them to standard output. It shows the banner with `-i` too, as `lua -i` and `python -i` do. Each
    chunk is named `<stdin-N>`, and the prompt keeps the newest chunks' source, up to 16 MB in all,
    so an error in a function an earlier chunk defined shows that chunk's line.
  - Note: `io.stdin`'s buffer took every line waiting in a pipe, so a chunk that called `io.read`
    took the prompt's next lines. At the prompt, `io.stdin` reads standard input a line at a time,
    as from a terminal, and `lets_a_chunk_at_the_prompt_read_the_lines_after_it` in
    `crates/cli/tests/prompt.rs` checks it.
  - Note: moved here from the backlog on 2026-11-24, when the owner asked for five improvements to
    draft (ADR-0033). The backlog row becomes one for line editing at the prompt.
  - Note: 2026-11-24, the owner accepted ADR-0033 (an interactive prompt in M3).
  - Note (from M1.10): Until this task, `lunite` with no arguments is the usage error
    `no command given`, with status 2. `rejects_no_arguments` in `crates/cli/src/args.rs` and
    `prints_a_usage_error_and_the_help_without_a_command` in `crates/cli/tests/cli.rs` expect it, so
    this task changes both.
  - Note (from M3.23): `steps` in `crates/cli/src/run.rs` sets `arg`, runs `LUNITE_INIT`, and
    takes `run`'s options in `lua`'s order before the script; `lua -i` enters its prompt after
    them. `run -e code` without a script runs the code and ends, as `lua -e` does.
  - Note (from M2.20): `text::render_runtime(path, source, span, hint)` in `crates/cli/src/text.rs`
    writes what follows a runtime error's message: the place, the source line with carets, and the
    hint. `failure` in `crates/cli/src/run.rs` gives it a span only when the error's
    `Location::chunk` is the script's chunk name, because `run` holds no other chunk's source. The
    prompt needs the source of the chunk an error points into, such as the line just typed, to show
    its line.
  - Depends: M2.20, M3.23
  - Do:
    - Build the prompt of
      [`specs/cli.md`](specs/cli.md#the-interactive-prompt-adr-0033).
  - Accept:
    - Typing `x = 1` and then `x + 1` prints `2`, and a line that ends inside a function body
      continues after `...`.
    - Piping a script into `lunite` runs it without a prompt, and piping the same two lines into
      `lunite -i` prints `2`.
  - Verify: `cargo test -p lunite-cli --locked`

- [x] **M3.25 — xtask: test runners for Android, iOS, and the web**
  - Note: added on 2026-11-24, when the owner chose six platforms and a browser harness of
    Lunite's own (ADR-0027).
  - Note: on 2026-12-13, the owner's choice: the check of the iOS runner in a real simulator, which
    needs a Mac with Xcode, moved to M3.26, whose macOS job runs it. The development machine has
    no Mac, so this task was ticked with the iOS runner tested only with a stand-in for `xcrun`.
  - Note: built on 2026-12-13 as `cargo xtask test --target <triple>`, with the web harness's module
    in `lunite-webtest`, its page in `xtask/webtest/page.html`, and the server in
    `xtask/src/http.rs`. The owner chose on 2026-12-13 that the module reports through repeated
    calls of `main`, with no `unsafe`, and that the web run leaves out the three scripts that open
    files (ADR-0076). Every state of the harness has a fixed clock, because without one `os` lacks
    its time functions on the web, and each stored collection log differed by 217 counted bytes.
  - Note: in Chrome 159 on x86-64 Linux, the web run took 4.3 s with the module already built: 35
    cases passed, and the fuzzer's fixture and the three scripts were skipped. With one line of
    `tests/extensions/truth.out` changed on purpose, it reported that script as failed and exited
    with status 1. The time limit is 60 s without a word from the browser.
  - Note: 2026-12-29, the web run also uses the website's front page, which now runs its three web
    apps on Lunite (ADR-0108). That added 16 cases, eight at each of two widths. The whole run took
    about 6 s in Chrome 159 and 8 s in Firefox 162, with both modules already built.
  - Note: on the Android emulator (API 36, x86-64) on 2026-12-13, `cargo xtask test --target
    x86_64-linux-android` with NDK 28.2.13676358 built the test programs in 4 min 15 s, copied
    2.3 GB of debug programs to the emulator, and ran 99 programs in about 6.5 min: 82 passed and
    17 failed, the last because their tests find files through paths fixed when they compile (see
    M3.26's note). The iOS runner is tested only with a stand-in for `xcrun`.
  - Depends: M2.18
  - Do:
    - Build `cargo xtask test --target <triple>` for every target, as
      [`03-platforms.md`](03-platforms.md#how-tests-run-on-each-target) describes: native runs,
      Android through `adb`, iOS through `xcrun simctl spawn`, and the web harness, with its test
      module, its page, a local HTTP server written with the standard library, and the headless
      browser.
    - Describe each target's setup in `CONTRIBUTING.md`: the Android NDK and SDK, Xcode, and a
      browser.
  - Accept:
    - On each kind of target, a script that fails on purpose fails the run, and one that passes
      passes.
    - The web harness reports every script's result, and fails when the browser reports nothing
      within its time limit.
  - Verify: `cargo test -p xtask --locked`; `cargo xtask test --target wasm32-unknown-unknown`

- [x] **M3.26 — ci: the interpreter on every target**
  - Note: added on 2026-11-24, when the owner chose all six platforms by the first release
    (ADR-0027).
  - Note (from M3.25): on 2026-12-13, the owner's choice: the first run of the iOS runner in a real
    simulator moved here from M3.25, because it needs a Mac with Xcode, which the macOS job has.
    `xcrun simctl spawn` runs in the simulator that is booted, or the one that
    `LUNITE_IOS_SIMULATOR` names, so the job boots one first.
  - Note (from M3.25): on the Android emulator, 17 of the 99 test programs failed on 2026-12-13,
    because their tests name files with `env!("CARGO_MANIFEST_DIR")`, `CARGO_TARGET_TMPDIR`, or
    `CARGO_BIN_EXE_<name>`, which Cargo fixes when it compiles them, so they name folders on the
    host: `bytecode` `spec`; `syntax` `recovery`, `tree`, `lexer`, `parser`, and `compact`;
    `compiler` `generate`; `vm` `tables`; `stdlib` `chunks`, `io`, `os`, and `package`; `lunite`
    `conformance` and `hostile_sandbox`; and the fuzzer's unit tests and its `corpus` and `fuzzer`
    tests. `cargo xtask test` sets `CARGO_MANIFEST_DIR` when each program runs, so a test that
    reads it with `std::env::var_os` finds the copy on the device. Tests that start a binary of
    the workspace, or need a scratch folder, need another way on a device. `xtask` doesn't start
    the emulator, and a debug build copies 2.3 GB of programs to it.
  - Note (from M2.16): 200 levels of plain calls took 2,704 bytes of stack each in a release build
    and 13,600 in a debug build on x86-64 Linux on 2026-12-02, so a thread that runs a state needs
    about 600 KB (ADR-0053); `crates/vm/tests/coroutines.rs` runs them on a 16 MB thread. Each
    target's frames differ, so this task checks how much each takes there.
  - Note: 2026-12-26, this task recorded no measurement of the stack that those 200 levels take on
    each target. M6.6 will measure it.
  - Note (from M1.8): At 197 levels of nesting, a debug build of the parser needs at most 170 KB of
    stack on x86-64 Linux, for local functions, as measured on 2026-12-01, and
    `crates/syntax/tests/hostile_syntax.rs` parses each construct at the limit on threads with a
    256 KB and a 192 KB stack, the first as ADR-0028 asks, the second to keep a quarter of it free
    for callers. Each target's frames differ in size, so the tests show whether the margin holds
    there.
  - Note (from M0.3): `cargo xtask coverage` and its tests have run only on x86-64 Linux so far. It
    adds `EXE_SUFFIX` to the names of the LLVM tools, and `xtask/tests/coverage.rs` expects Windows to
    print Cargo's failure status as `exit code: 101`.
  - Note (from M0.5): `cargo xtask record` and `xtask/tests/record.rs` have run only on x86-64 Linux.
    On Windows, PUC-Rio Lua writes its standard output in text mode, so `print` ends each line with
    `\r\n`, and a `.out` file recorded there differs from one recorded on Linux. Git can also
    rewrite the line endings of a `.out` file on checkout when `core.autocrlf` is on. A
    `.gitattributes` line such as `*.out -text` keeps the bytes the conformance runner compares.
  - Note (from M2.6): `crates/math/tests/stored.rs` compiles `stored.txt` into the test with
    `include_str!`, so it needs no file on a device or in a simulator. The math tests have run only
    on x86-64 Linux so far.
  - Note (from M3.16): `crates/lunite/tests/hostile_sandbox.rs` checks the sandbox spec's
    invariant 4 with Unix paths, and its symbolic links only on Unix; the paths of Windows, drive
    letters, backslashes, `..\`, and `\\?\` prefixes, wait for the tests on Windows. On targets
    other than Unix, `crates/stdlib/src/files.rs` gives the system's errors glibc's numbers and
    messages, so the conformance scripts `io.lua` and `os.lua` read the same there; that, and
    `os.execute` and `io.popen` through `cmd /C`, have run only on x86-64 Linux.
  - Note: built on 2026-12-13. `.github/workflows/ci.yml` has a job for each target of
    `03-platforms.md` besides x86-64 Linux, which the Test job covers: "Test (<triple>)" for the
    native targets on `ubuntu-24.04-arm`, `windows-latest`, `windows-11-arm`, `macos-latest`, and
    `macos-15-intel`, for `x86_64-linux-android` in an emulator on `ubuntu-latest` with KVM, for
    `aarch64-apple-ios-sim` in an iPhone simulator that the job boots on `macos-latest`, after a
    build of `lunite` for `aarch64-apple-ios`, and for the web in Chrome on `ubuntu-latest`;
    "Build (aarch64-linux-android)"; and "Coverage (Windows)" and "Coverage (macOS)". The only
    action they use is `actions/checkout`, at the full commit hash the other jobs pin, and the
    Android SDK's `sdkmanager` installs NDK 28.2.13676358, the emulator, and the API 36 image.
  - Note: on 2026-12-13, the owner's choice (ADR-0077): CI builds the `aarch64-linux-android`
    test programs without running them, and the owner runs them on a device before each release.
    GitHub's AArch64 runners give no KVM, and Google's x86-64 API 36 image runs AArch64 programs
    through its ARM translation 3.5 times slower than x86-64 ones, where three of the fuzzer's
    tests hung in forked children and one ran past its 100 ms limit.
  - Note: the 17 programs of M3.25's note now pass on Android: on 2026-12-13 all 99 x86-64 test
    programs passed in the emulator, in 8 min 3 s with a build of 1 min 20 s. Each test reads
    `CARGO_MANIFEST_DIR`, `CARGO_TARGET_TMPDIR`, and `CARGO_BIN_EXE_<name>` when it runs, and the
    path Cargo fixed only when the variable isn't set; `cargo xtask test` sets the last two on
    Android and copies the binaries Cargo built for the tests, today the fuzzer's, to the device.
    The fuzzer finds its saved inputs through `CARGO_MANIFEST_DIR` at run time too, and its unit
    tests make exit statuses with `ExitStatusExt::from_raw` instead of running `rustc`, which a
    device lacks.
  - Note: writing the tests of Windows paths showed that a path outside the directory, whose
    folders don't exist, gave the system's `No such file or directory` instead of
    `path outside the allowed directory`, so a script could learn which folders exist outside.
    `crates/stdlib/src/files.rs` now refuses it as outside, and
    `crates/lunite/tests/hostile_sandbox.rs` tests it, with a test of Windows paths that runs
    only on Windows (M3.16's note).
  - Note: `.gitattributes` marks every file `-text`, so Git checks each one out with the bytes it
    was committed with on Windows too, where the runners turn `core.autocrlf` on (M0.5's note).
  - Note: the first CI run of these jobs, on the push of `76ebcea` to `main` on 2026-12-13 (run
    49158077917), passed Format, Clippy, Test, Documentation, Coverage, Dependencies, Fuzz, the
    web, and the `aarch64-linux-android` build, and failed the other nine jobs. The iOS job
    reported a line for each of the 99 test programs in a booted iPhone simulator, and its two
    failing programs failed the run. Each failure came from what its target alone does:
    - AArch64 Linux: `crates/cli/tests/prompt.rs` wrote standard input from a thread to a binary
      that quits before it reads it, so the write sometimes found the pipe closed. The test now
      puts the input in a pipe before the binary starts.
    - Windows, both jobs and coverage: `crates/lunite/tests/conformance.rs` built an expected
      path with `/`, and `io.lua` stopped at line 163, because Windows opens no folder as a file.
      `io` now opens a folder for reading there as glibc does, which `tests/extensions/files.lua`
      checks on every target.
    - macOS, both jobs and coverage: APFS refuses a file name that isn't UTF-8, so
      `crates/cli/tests/hostile_parse.rs` makes one only on other Unix systems, and a new test
      names a missing file of that name on every Unix system.
    - iOS: `crates/stdlib/tests/os.rs` expected Linux's number for `ENOTEMPTY`, 39, where Apple's
      is 66, and `fuzz/tests/fuzzer.rs` replayed inputs with a time limit of 100 ms, which a
      child's start in the simulator passes alone; that test now uses the default, 1,000 ms.
    - Android: the emulator didn't boot within the step's 10 minutes, and the job printed nothing
      of why. The job now prints whether the emulator can use KVM, stops when the emulator quits,
      and prints the emulator's log after a step that fails.

    The owner agreed to each of these test changes on 2026-12-13.
  - Note: on 2026-12-13, the owner's choice: `cargo xtask test` on Linux, Windows, and macOS, and
    `cargo xtask coverage`, pass `--no-fail-fast`. `cargo test` stopped at the first test program
    that failed, so the first run's Windows and macOS jobs ran only part of the tests, and each run
    would have shown one more failure.
  - Note: the second CI run, on the push of `fd6d1e4` to `main` on 2026-12-13 (run 49164723653),
    passed Format, Clippy, Test, Documentation, Coverage (Linux), Dependencies, Fuzz, iOS, the
    web, and the `aarch64-linux-android` build, and failed the other eight jobs:
    - Windows and AArch64 Linux, every job: `crates/syntax/tests/hostile_syntax.rs` overflowed its
      192 KB thread. A debug build's frames are larger on both, and on Windows a thread that Rust's
      standard library starts keeps 20 KB of its stack for the handler of a stack overflow. The
      parser's recursion now takes less stack: measured on x86-64 Linux, the most that any
      construct needs fell from 172 KB to 108 KB, and the estimate for Windows on x86-64 from about
      238 KB to about 135 KB ([`syntax.md`](specs/syntax.md#limits)).
    - Windows, every job: four tests expected Unix's rules. `crates/cli/tests/run.rs` ran
      commands that `cmd.exe` lacks, which now run in a test of their own on Unix only.
      `fuzz/tests/fuzzer.rs` put a file where the corpus goes, which Windows reads as a missing
      corpus, and now puts it where the target's folder goes. `xtask/tests/test.rs` joined the
      expected paths with `/`, and expected the error for a path where the task starts `xcrun` by
      its name. The unit test of `crates/stdlib/src/files.rs` expected Unix's results for
      `missing/..` and for a path through a file, and now expects each system's
      ([`stdlib.md`](specs/stdlib.md#libraries)).
    - Windows on AArch64: four tests of `xtask/tests/coverage.rs` got no report, and showed no
      error. They now print what `cargo xtask coverage` wrote to standard error when the report
      differs, so the next run shows the cause.
    - macOS, every job: `crates/cli/tests/run.rs` expected a command of 200,000 bytes to be too long
      to start, but macOS allows 1 MiB of arguments, so the shell started. The test now uses
      2,000,000 bytes.
    - Android: the emulator didn't find the virtual device that `avdmanager` made, because newer
      command-line tools put it in a folder the emulator doesn't search. The job now names one
      folder for both with `ANDROID_AVD_HOME`, and lists the devices the emulator finds.

    The owner agreed to each of these test changes on 2026-12-13.
  - Note: the third CI run, on the push of `b10924c` to `main` on 2026-12-14 (run 49362968692),
    passed 16 jobs and failed two:
    - Windows on AArch64: the four tests of `xtask/tests/coverage.rs` that measure a workspace got
      no report, because the toolchain's `llvm-profdata` merged none of the profiles and reported
      `malformed instrumentation profile data: symbol name is empty` for each one. For
      `aarch64-pc-windows-msvc`, `rustc` puts the names of the counted functions in a section
      aligned to 1 byte, as it does for `x86_64-pc-windows-msvc`, whose profiles merge. So the
      bytes that LLVM's reader refuses come from that target's profile runtime or its linker, most
      likely as zero bytes before the first name, which the reader skips only between names. On
      2026-12-14, the owner's choice: the four tests are left out on that target, which has no
      coverage job, until a toolchain merges its profiles, as the backlog records.
    - Coverage (Windows): no line that only the `lunite` binary runs counted, its `main`
      included, because on Windows `std::process::exit` calls `ExitProcess`, which skips the
      `atexit` function that writes a coverage build's profile. The binary now returns its status
      from `main`, as an `ExitCode` that holds the status's low 8 bits on every system, the owner's
      choice on 2026-12-14 (ADR-0078: the low 8 bits of `os.exit`'s status on every system), and
      `crates/cli/tests/run.rs` checks those bits on every system. The report also showed lines
      that the binary's exit doesn't account for, each now changed:
      - The end of the binary when standard output can't be written called `std::process::exit`
        from inside the output sink. Now the sink returns `ControlFlow::Break`, which stops the
        script with `Error::Stopped`, and the binary returns from `main`, the owner's choice on
        2026-12-14 (ADR-0079: an output sink may stop the script).
      - `exec_result` in `crates/stdlib/src/os.rs` read the signal of a command with no exit
        status, which Windows never has. Now a function for each system tells how a command
        ended, and Windows's has no signal.
      - `crates/stdlib/src/files.rs` refused a symbolic link that points nowhere, and a path the
        system refuses for another reason than a missing file, only in tests on Unix. A test on
        Windows now checks both, with a junction (Windows's link to a folder, which `mklink /J`
        makes without the right to make symbolic links) and a name with `*`.
      - The test of a missing folder for temporary files and a command too long to start, in
        `crates/cli/tests/run.rs`, ran on Unix only. It now runs on Windows too, with `TMP` and
        `TEMP` set to the missing folder, and Windows's error 206 for a command line over 32,767
        characters, which Rust reads as a name too long, `File name too long`.

    The owner agreed to each of these test changes on 2026-12-14.
  - Note: the fourth CI run, on the push of `951e616` to `main` on 2026-12-15 (run 49485860446),
    passed 17 jobs and failed Coverage (Windows), which missed two regions that only a test on
    Unix ran: the result of a command that ends with status 0, in `crates/stdlib/src/os.rs`, and
    the read from a command's output pipe, in `crates/stdlib/src/stream.rs`. The test on Unix
    needs `kill`, `cat`, and `true`, which `cmd.exe` lacks, so `fc395bb` made
    `reaches_every_file_and_runs_commands` in `crates/cli/tests/run.rs`, which runs on every
    system, also run `os.execute('exit 0')` and read the output of `echo piped` through
    `io.popen`.
  - Note: the fifth and sixth CI runs passed all 18 jobs: run 49639840242, on the push of
    `fc395bb` to `main` on 2026-12-15, and run 49667431436, on `6e79068`, the merge of pull
    request #4, which pins Rust 1.100.1. In the sixth, the iOS job ended with
    `aarch64-apple-ios-sim: 99 passed, 0 failed`. Both runs came from pushes to `main`, which run
    the same jobs as a pull request, because no job of `ci.yml` depends on the event.
  - Note: on 2026-12-15, pull request #5 changed `crates/stdlib/tests/os.rs` on purpose, so that
    iOS alone expected Linux's number for `ENOTEMPTY`, 39. Its CI run, 49719090782 on `24e258c`,
    passed 17 jobs and failed "Test (aarch64-apple-ios-sim)": in the booted simulator,
    `remove_removes_an_empty_folder_but_not_a_full_one` got Apple's 66, and `cargo xtask test`
    ended with `aarch64-apple-ios-sim: 98 passed, 1 failed` and status 1. Deleting its branch
    closed it without merging on 2026-12-19.
  - Note: on 2026-12-19, the owner made the 11 jobs that run on the other targets required checks
    from GitHub Actions in the `BestBranch` ruleset, beside the first seven of M0.6, and GitHub's
    rules API lists all 18 for `main`.
  - Depends: M0.6, M3.25
  - Do:
    - Add a CI job for each target in [`03-platforms.md`](03-platforms.md#targets) that runs
      `cargo xtask test --target` there, and `cargo xtask coverage` on Linux, Windows, and macOS,
      with every action pinned to a full commit hash.
    - Run the invariants of [`03-platforms.md`](03-platforms.md#invariants-tested-on-every-target)
      on each target, interpreted.
  - Accept:
    - Every job passes, and a pull request that breaks one target fails that target's job.
    - In the iOS job, `cargo xtask test --target aarch64-apple-ios-sim` reports a line for each test
      program in a booted simulator, and a test program changed to fail on purpose fails the run.
  - Verify: open a pull request and observe its checks on GitHub; the owner then makes each job
    required for `main`

**Exit criteria (M3):** A person embeds Lunite in a small Rust program, registers a function and
a userdata type, and sees a hostile script stopped by each limit; CI runs the interpreter's tests
on every target.

---

## M4 — Share Lunite code as Rust crates, through Cargo and crates.io

**Goal:** A user creates a script crate, a Rust crate that also holds Lunite modules, with
`lunite new`, adds dependencies with `cargo add`, runs it with `lunite run`, and publishes it with
`cargo publish`. A Rust host adds the same crate to its own `Cargo.toml` and runs the same modules
from its binary. A module can `require` only its own crate, the script crates its `Cargo.toml`
lists, and its host's modules, as [`specs/package.md`](specs/package.md) describes (ADR-0081: Lunite
packages are Rust crates, managed by Cargo and published on crates.io; ADR-0082: the generated file
of modules, the tool settings, and how `lunite` runs Cargo).

The milestone was added on 2026-11-25, when the owner asked for a module system based on Cargo. It
sits after M3, because a state's packages build on `require` (M3.17, M3.18) and `lunite run`
(M3.23), and before M12, whose analysis reads the module graph (M12.3). On 2026-12-21 the owner
chose crates managed by Cargo in place of a package manager of Lunite's own (ADR-0081), which
rescoped the milestone:

- Three tasks were dropped before any of them was started, because Cargo does that work: versions
  and requirements, the resolver and the lock file, and Git dependencies and the package cache.
- M4.2, M4.3, M4.4, M4.6, and M4.7 have new contents, which a note on each gives, and M4.5 is
  new.

- [x] **M4.1 — toml: values, parser, document, and writer**
  - Note: 2026-12-21, the owner chose crates managed by Cargo (ADR-0081), so Lunite has no package
    manifest and no lock file for this crate to read and write. Under ADR-0082, the crate reads the
    tools' settings in `Lunite.toml` (M12.3) and finds the spans of errors in a `Cargo.toml` (M4.6),
    and `Document` serves `lunite init` (M4.6). Nothing planned uses `write`.
  - Note: built on 2026-12-20 in `crates/toml/src/`, as [`specs/toml.md`](specs/toml.md)
    describes, with no dependencies but `lunite-testkit` for its tests. `Limits::default()` is
    1 MiB and `MAX_DEPTH`, 128 levels, which `Limits::depth` can only lower. Each table or array is
    one level below the one that holds it, whether an inline table, a header, or a dotted key made
    it, and each table of an array of tables is one level below its array. Lines and columns count
    from 1, and a column counts bytes.
  - Note: each table records how it was written (`Origin`: by a header, as a table of an array of
    tables, by dotted keys, as an inline table, or only by the headers of tables inside it), which
    gives the spec's rules on defining tables and tells `Document` where each edit goes. A later
    section's dotted keys can never reach an earlier section's dotted tables, since they would have
    to go through a table a header defined, so a dotted table needs no section number.
  - Note: `Document` splices its text and parses the result again, so its table always matches
    its text and a failed edit changes nothing. A path names keys only, so it can't reach a table
    inside an array of tables (`EditError::NotATable`).
  - Note: `generate_toml`, in `lunite-testkit`, writes valid documents for the property tests
    and the `toml` fuzz target, which joins CI's Fuzz job. One million runs from seed 0 took about
    12 minutes in a debug build on an Intel Core i7-11800H, and none failed.
  - Note: 2026-12-19, the owner accepted ADR-0038 (packages and modules), which answers the
    `Decide first` line.
  - Note: 2026-12-02, the owner's choice (ADR-0052): `lunite-toml` is in the workspace
    already, in the crate map's order, with only its crate docs, published at 0.1.0 to reserve
    its name. This task builds it there.
  - Note: added on 2026-11-25, when the owner chose TOML files used the way Cargo uses them
    (ADR-0038). It is listed where it is to be done, before M4.2, which reads the manifest with it.
  - Depends: M0.2
  - Decide first: the owner accepts ADR-0038 (packages and modules).
  - Do:
    - Add `lunite-toml` to the workspace, in the crate map's order, with no dependencies.
    - Build [`specs/toml.md`](specs/toml.md): values with their spans, the parser and its limits,
      the document that keeps comments and layout, the writer, and the `toml` fuzz target, with
      hostile-input tests in `crates/toml/tests/hostile_toml.rs`.
  - Accept:
    - Each valid and invalid test document, written for a rule of TOML 1.0.0, is accepted or
      rejected as that rule says, and each error gives its line and column.
    - Printing an unedited document gives back its bytes, and changing one value changes only its
      line.
    - Nesting one level past the limit is an error, and one million mutated documents from seed 0
      crash nothing.
  - Verify: `cargo test -p lunite-toml --locked`;
    `cargo xtask fuzz toml --seed 0 --runs 1000000`

- [x] **M4.2 — package: the `Package` type and module names**
  - Note: built on 2026-12-22 in `crates/package/src/`, as
    [`specs/package.md`](specs/package.md#the-api) describes. `Package::check_names` refuses a crate
    or a dependency with one of the 13 names that `package.loaded` holds in a state with every
    library, `_G` included, with a `NameError` whose `hint` says how to rename it. `Package::new`
    checks nothing, so that a `static` can call it.
  - Note: the spec left three names open, and this task settled them. `a/init.lua` is only ever
    `a`, so `a.init` names `a/init/init.lua`; a `main.lua` in a folder is a module, since only the
    one directly in `src/` is the program; and a reserved word such as `end` can be a part of a
    name.
  - Note: the tests stand modules in for crates. On 2026-12-22, three crates outside the workspace,
    with files shaped as `lunite sync` will write them, also compiled with Cargo and gave their
    modules' bytes, with one of them renamed by its dependent through the `package` key. M4.6 adds
    the end-to-end test that compiles generated files.
  - Note: 2026-12-21, the owner accepted ADR-0082 (the generated file of modules, the tool settings,
    and how `lunite` runs Cargo), which answers the `Decide first` line.
  - Note: 2026-12-21, the owner chose crates managed by Cargo (ADR-0081), so this task builds the
    type a script crate exposes in place of a manifest and config files of Lunite's own; it was
    "package: the manifest and config files". The name crater went away with that choice, so no name
    waits on it.
  - Note: 2026-12-19, the owner accepted ADR-0038 (packages and modules), whose rules for modules
    ADR-0081 keeps.
  - Note: 2026-12-02, the owner's choice (ADR-0052): `lunite-package` is in the workspace already,
    in the crate map's order, with only its crate docs and no dependencies, at 0.1.0. This task
    builds it there. A script crate on crates.io can depend on it only once a release publishes it
    (ADR-0080: the `lunite-*` names wait for the next release).
  - Depends: M4.1
  - Decide first: the owner accepts ADR-0082 (the generated file of modules, the tool settings, and
    how `lunite` runs Cargo).
  - Do:
    - Build `Package`, `Module`, and `Dependency`, whose constructors are `const`, and the rules for
      module names and reserved names, as
      [`specs/package.md`](specs/package.md#script-crates-and-modules) and
      [`specs/package.md`](specs/package.md#the-crates-rust-side) describe.
  - Accept:
    - A `static` `Package` that names a second crate's `static` `Package` compiles, and gives its
      modules' bytes.
    - `my-module.lua` is no module, `a/b.lua` is `a.b`, `a/init.lua` is `a`, and `init.lua` is the
      root module.
    - A crate or a dependency named `string` is refused, with the hint to rename it.
  - Verify: `cargo test -p lunite-package --locked`

- [x] **M4.3 — package: the module graph**
  - Note: built on 2026-12-22 in `crates/package/src/`, as
    [`specs/package.md`](specs/package.md#the-api) describes. `ModuleGraph::of_with` takes `Limits`,
    whose defaults are the spec's proposed ones: 10,000 crates, 10,000 modules in each, and 256
    bytes for a module's name, without its crate's name.
  - Note: the spec left these open, and this task settled them. Code outside every crate sees only
    the crates given to the graph, not the ones they depend on; `ModuleGraph::resolve_outside`
    looks names up for it. A crate can't give a dependency its own name, and two different crates of
    one name can't both be given to one graph. The root module is never private.
  - Note (from M4.2): a `Package` written by hand can hold what a generated file never does: a
    module name that breaks the rules, a crate name with a `.` or a `-`, two modules or two
    dependencies with one name, and, within one Rust crate, packages that depend on each other in a
    loop. `Package::check_names` checks only for reserved names, and only those of one package and
    its direct dependencies, so `ModuleGraph::of` calls it for each package and must handle the
    rest.
  - Note: 2026-12-21, the graph's crates come from `Package` values here, and from `cargo metadata`
    in M4.5, since Cargo resolves the dependencies (ADR-0081); it was "package: modules, exports,
    and the module graph", after a resolver of Lunite's own.
  - Depends: M4.2
  - Do:
    - Build `ModuleGraph::of` and `ModuleGraph::resolve`: each crate's namespaces and exports, as
      [`specs/package.md`](specs/package.md#names-in-require) describes, with the limits of
      [`specs/package.md`](specs/package.md#limits).
  - Accept:
    - From another crate, `json.lexer` is refused as private, and an exported `json.stream`
      resolves.
    - A name that isn't a namespace gives a hint naming the `Cargo.toml` to change.
    - Two incompatible versions of one crate are two crates in the graph, and each dependent gets
      its own.
  - Verify: `cargo test -p lunite-package --locked`

- [x] **M4.4 — lunite: script crates in a state**
  - Note: built on 2026-12-22 in `crates/lunite/src/packages.rs` and
    `crates/stdlib/src/resolver.rs`, as
    [`specs/package.md`](specs/package.md#how-a-state-uses-the-graph) describes. The method on a
    chunk is `Chunk::package`, like the chunk's other options, since no `ChunkOptions` type exists.
  - Note: the VM gained `Owner`, a number that a chunk's functions carry, and
    `NativeCall::caller_owner`, by which `require` tells whose code calls it. A `Proto` still takes
    256 bytes, so no charge changed, and the stored collection logs are the same.
  - Note: the spec left these open, and this task settled them. A state takes one graph. An
    installed crate owns every name that starts with its own, so a module it lacks never falls
    through to `package`'s modules. A crate's code never reaches `package`'s modules, or a library
    through `require`. A host's module that would hide a crate is refused in either order.
  - Note: `require("rules")` in the crate `game` still gets the hint to add a crate named `rules`,
    not "did you mean `game.rules`?", because no `Accept` line needs it.
  - Note (from M4.3): `ModuleRef::package` gives the `PackageId` to load a module's chunk with, and
    with `ModuleRef::name` it tells each module of a graph from every other, so the pair can be the
    cache's key. The graph knows nothing of the host's modules and lists no names yet, so this task
    adds what it needs to refuse a crate or a dependency named after one. `resolve_outside` returns
    `RequireError::UnknownCrate` where `package`'s searchers should be tried next.
  - Note (from M4.3): `require("rules")` in the crate `game`, which holds `game.rules`, gets the
    hint to add a crate named `rules` to `Cargo.toml`. "Did you mean `game.rules`?" would serve that
    slip better, if this task's hints cover it.
  - Note (from M4.2): `RESERVED` in `crates/package/src/names.rs` lists the names of the standard
    libraries, because `lunite-package` can't depend on `lunite-stdlib` to read them. `lunite`
    depends on both from this task on, so its tests should check that each name in `package.loaded`
    of a state with `Libraries::ALL` is refused, or a library added later could be missed.
  - Note: 2026-12-21, a host's modules come from the crates compiled into it (ADR-0081), so this
    task builds no loader trait for them; it was "lunite: packages in a state".
  - Note (from M3.17): `require` reads and writes `package.loaded` through its metamethods, as
    PUC-Rio does, so the crates' modules need a table of their own for writing `package.loaded` to
    change none of them.
  - Note (from M3.18): `require_from` in `crates/stdlib/src/package.rs` looks in the registry's
    `_HOST_MODULES` first, then, with `package`, in `package.loaded` and the searchers; the
    crates' modules go between the two. `not_found` raises `module 'x' not found`, and takes the
    host's modules for its hint, which may take the crate's names too. A host can add a module
    at any time, so a check at install time sees only the modules added before it (ADR-0071).
  - Depends: M3.18, M4.3
  - Do:
    - Build `Lua::add_packages` and `ChunkOptions::package`, and the resolver trait of
      `lunite-stdlib` that `require` asks, as
      [`specs/package.md`](specs/package.md#how-a-state-uses-the-graph) describes, with tests in
      `crates/lunite/tests/packages.rs`.
  - Accept:
    - Two incompatible versions of one crate load side by side, and each module loads once per
      state.
    - In a state with `Libraries::SAFE`, a module requires only its own crate, its dependencies,
      and the host's modules, and writing `package.loaded` changes no crate's module.
    - A dependency named after a host module is refused when the graph is installed.
  - Verify: `cargo test -p lunite --test packages --locked`

- [x] **M4.5 — package: the graph from `cargo metadata`**
  - Note: built on 2026-12-24 in `crates/package/src/metadata.rs` and the folder beside it, as
    [`specs/package.md`](specs/package.md#the-api) describes. Both ways to build a graph make each
    crate through the same code, so the names and the modules go through one set of checks.
  - Note: `lunite-package` depends only on `lunite-json` (ADR-0082), so it can't make a `Diagnostic`
    of `lunite-syntax`. Its `ManifestError` gives the number of the `M` code, the message, the hint,
    the `Cargo.toml`, and the path of keys, and M4.6 makes the diagnostic. The codes are `M0001` to
    `M0018` in the [registry](specs/diagnostics.md#registry).
  - Note: the spec left these open, and this task settled them. The first error stops the graph, in
    whichever crate it is. A crate's version of `lunite-package` is checked before its other rules.
    A dev-dependency can be limited to some platforms, and a build-dependency is ignored.
    `ModuleGraph::resolve_in_tests` looks up names for `tests/` and `examples/`.
  - Note: Cargo leaves out an optional dependency that no feature turns on, so the graph can't tell
    that it is a script crate, and refuses only the optional ones that Cargo lists.
  - Note: `crates/package/tests/metadata/workspace.json` is the output of Cargo 1.100.1 for a real
    workspace of three script crates, with its paths shortened. It and the corpus hold
    `LUNITE_VERSION` for the version of `lunite-package`, so a release changes neither.
  - Note: one million runs of the `metadata` target from seed 0 took about 8 minutes in a debug
    build on an Intel Core i7-11800H, with other tests running beside it, and none failed. The
    target joins CI's Fuzz job.
  - Note (from M4.3): `ModuleGraph` borrows its names and sources for `'static`, from `Package`
    values, so the graph from JSON needs nodes that own them. `ModuleRef` already borrows from the
    graph, so its users won't change. The dependencies that only `tests/` and `examples/` see need a
    lookup of their own, beside `resolve` and `resolve_outside`.
  - Note: added on 2026-12-21 with ADR-0081. It is listed where it is to be done, after M4.4 and
    before M4.6, which runs Cargo and hands this task's code the JSON. It needs the JSON crate, so
    M12.9 is done before it.
  - Note (from M12.9): `lunite_json::parse` gives a `Json` whose objects are lists of keys and
    values in order, with no lookup by key, so this task adds the accessors it needs to
    `lunite-json`. Its errors give a byte offset and no line. Reading takes up to 28 bytes of memory
    for each byte of JSON, so the default limit of 64 MB allows about 1.8 GB.
  - Depends: M4.3, M12.9
  - Do:
    - Add `lunite-json` to `lunite-package`'s dependencies, and build `ModuleGraph::from_metadata`
      over the `Files` trait, as [`specs/package.md`](specs/package.md#how-lunite-finds-the-crates)
      describes, with the errors as `M` diagnostics, the `metadata` fuzz target, and hostile-input
      tests in `crates/package/tests/hostile_metadata.rs`.
  - Accept:
    - The recorded JSON of a workspace of three script crates, one of them renamed by its dependent
      and one a dev-dependency, gives the graph that their `Package` values give.
    - `export` for `exports` gives its `M` diagnostic with a hint naming `exports`, and a crate that
      holds both `src/a.lit` and `src/a/init.lit` is rejected.
    - A crate whose `lunite-package` isn't compatible with the tool's version is refused, with both
      versions in the message, and so is an optional dependency on a script crate.
    - JSON one past each limit is rejected with its exact message, and one million mutated documents
      from seed 0 crash nothing.
  - Verify: `cargo test -p lunite-package --locked`;
    `cargo xtask fuzz metadata --seed 0 --runs 1000000`

- [x] **M4.6 — cli: `new`, `init`, `sync`, and `run` in a script crate**
  - Note: built on 2026-12-24 in `crates/cli/src/project.rs`, the folder beside it, and
    `crates/cli/src/create.rs`, as
    [`specs/cli.md`](specs/cli.md#script-crates-new-init-sync-and-run-adr-0082) describes. The text
    of `src/scripts.rs` comes from `lunite-package`, whose constructors it calls.
  - Note: the generated file differs from the sample that the spec held. `rustfmt` skips its
    `static`, because a crate whose author runs `cargo fmt` would otherwise have a stale file, and
    each dependency's path starts with `::`, so that a crate can't be taken for one of the types.
  - Note: the spec left these open, and this task settled them. `new` and `init` don't start Cargo,
    write `Cargo.toml` last, add no `.gitignore` or Git repository, and don't edit the `members` of
    a workspace. `init` never edits a Rust library: it prints the two lines to add. `sync` replaces
    only a file that it wrote. `lunite` doesn't pass `--all-features` to Cargo, which would fetch
    crates that the user didn't turn on.
  - Note: a crate's program can't take arguments, since the first argument of `run` that isn't an
    option is a script. An error in one of the crate's modules shows no source line, as an error in
    any chunk that `run` doesn't hold.
  - Note: the function that asks Cargo for a project the tools only read, `Start::Home` in
    `crates/cli/src/project/cargo.rs`, is tested here, and no command uses it until M12.10.
  - Note: a crate that `lunite new` creates depends on `lunite-package` 0.1.0, which isn't on
    crates.io under that name yet (ADR-0080), so Cargo can't resolve it without a `[patch]` until
    the next release. The tests patch it to this repository's folder.
  - Note: 2026-12-26, crates.io has held `lunite-package` 0.1.0 since 2026-12-22, from a commit
    before M4.2 built it. So `lunite run` works in a new crate with no patch, and compiling the
    crate's library fails until the next release.
  - Note: 2026-12-26, two of this task's tests failed on Windows. It drops `missing/..` from a path
    before it looks for the folder, so `new` said that such a path exists already, and the message
    about a folder it can't write showed a path with both `/` and `\`. `new` now refuses a path that
    ends in `..` for its name on every system, and that message has the system's separator only.
  - Note (from M4.5): `ModuleGraph::from_metadata` takes the JSON and a `Files`, which this task
    implements with the file system. Its `list` gives the paths under `src/` with `/` between their
    parts, and it can leave out what isn't a module. It is the place to refuse a symbolic link that
    leaves the crate, and a file too long to load, since the graph reads whatever `Files` gives. An
    error from it becomes `MetadataError::Files`, with the path.
  - Note (from M4.5): `ManifestError` gives the parts of an `M` diagnostic, and this task makes
    the `Diagnostic`. The file can lack the last part of its `key`: a dependency can take its table
    from the workspace's `Cargo.toml`, a missing one has no key, and an error about a crate's files
    has no keys at all. Point to the closest key that the file holds.
  - Note (from M4.5): plain `cargo metadata` leaves out an optional dependency that no feature
    turns on. With `--all-features` it would list those of the workspace's members, so `sync` and
    `check` could refuse one that is a script crate. That also fetches crates the user didn't turn
    on, so weigh the two here.
  - Note (from M4.5): the graph is given every script crate of the workspace, and an error in one
    member stops them all.
  - Note (from M4.4): `Chunk::package` makes `src/main.lit` a chunk of its crate, with the ID that
    `ModuleGraph::package` gives. Ask the graph for the ID before `Lua::add_packages` takes it. A
    crate's code never reaches `package`'s modules, so `main.lit` can't `require` a file that lies
    outside its crate, unlike a script that `lunite run` gets by its path.
  - Note: 2026-12-21, Cargo adds, removes, lists, updates, and fetches dependencies (ADR-0081), so
    this task builds no command for them; it was "cli: `new`, `init`, `add`, `remove`, `tree`, and
    `run` in a package".
  - Note (from M4.1): `lunite_toml::Document` sets, adds, and removes keys and keeps every
    byte it doesn't change, as [`specs/toml.md`](specs/toml.md#the-document) describes, for `init`.
    `lunite_toml::parse` gives each value's byte range in `Item::span`, and each key's in
    `Table::key_span`, for an `M` diagnostic's span. It refuses the syntax that Cargo accepts beyond
    TOML 1.0.0.
  - Depends: M3.23, M4.4, M4.5
  - Do:
    - Build `lunite new`, `init`, and `sync`, `run` with no script inside a script crate,
      `--locked`, and `--offline`, as [`specs/cli.md`](specs/cli.md#commands) lists, and run
      `cargo metadata` and read the crates' modules as
      [`specs/package.md`](specs/package.md#how-lunite-finds-the-crates) describes, with
      hostile-input tests in `crates/cli/tests/hostile_crate.rs`.
  - Accept:
    - `lunite new game`, then `lunite run` in `game/`, prints the template's greeting, and
      `cargo build` there compiles the crate.
    - A new module reaches `src/scripts.rs` at the next `lunite run`, and with `--locked` the same
      command fails and names the file.
    - `lunite init` in a folder with a `Cargo.toml` keeps the file's comments and layout.
    - `lunite run` runs no build script of a dependency, and refuses a module that a symbolic link
      takes outside its crate.
    - The function that asks Cargo for a project the tools only read starts no program that the
      project's `.cargo/config.toml` or `rust-toolchain.toml` names.
  - Verify: `cargo test -p lunite-cli --locked`

- [x] **M4.7 — lunite: script crates in a host on every platform**
  - Note: built on 2026-12-24. The fixture is `lunite-fixture`, in `xtask/webtest/fixture/`, a
    member of the workspace that `lunite-webtest` depends on. The module checks it after the
    embedded files, as the case `xtask/webtest/fixture`. In Chrome 159 on x86-64 Linux, the web run
    reported 36 passed and 4 skipped. With one word of a module of the fixture changed on purpose,
    it reported the case as failed and exited with status 1.
  - Note: `cargo vendor` copies crates from a registry or a Git repository, not from a folder, so
    the test makes a Git repository in a temporary folder, with `git`, and Cargo clones it by its
    `file://` URL. Without a lock file, Cargo asks crates.io's index for `lunite-package` even when
    a patch gives it, so until the lock file exists, the test's settings replace crates.io with an
    empty folder.
  - Note (from M4.6): `crates/cli/tests/workspace/mod.rs` makes script crates in a temporary
    folder, with an empty `CARGO_HOME` for each and a `[patch.crates-io]` that takes
    `lunite-package` from this repository. `cargo vendor` leaves out a crate that a patch takes from
    a folder, so a vendored project in a test still needs the patch for `lunite-package`.
  - Note (from M4.4): `crates/lunite/tests/packages.rs` runs on every target but the web, whose
    harness runs its own module. The `lunite` crate re-exports `ModuleGraph` but not `Package`,
    `Module`, and `Dependency`, so a fixture crate there depends on `lunite-package` itself, as a
    generated file does.
  - Note: 2026-12-21, Cargo vendors crates and compiles them into a host (ADR-0081), so this task
    checks that both work in place of building them; it was "cli: `lunite vendor`, and packages
    bundled in a host", after the task on Git dependencies.
  - Depends: M3.25, M4.6
  - Do:
    - Add a fixture script crate to the web harness's module and run it there, and test a project
      whose crates `cargo vendor` copied into it, as
      [`specs/package.md`](specs/package.md#how-a-state-uses-the-graph) describes.
  - Accept:
    - The web harness runs a script crate compiled into its test module, with no file system.
    - A project whose crates were vendored runs with `lunite run --offline` and an empty
      `CARGO_HOME`.
  - Verify: `cargo test -p lunite-cli --locked`;
    `cargo xtask test --target wasm32-unknown-unknown`

**Exit criteria (M4):** A person builds a script crate that depends on a second of their own by
path and on a third from crates.io, runs it, and commits `Cargo.lock`; a fresh clone runs the same
versions with `--locked`; a Rust program that adds the crate with `cargo add` prints the same; and a
module that requires a crate its `Cargo.toml` doesn't list fails with a message that names the file.

---

## M5 — Write and fix Lunite from the binary's output alone

**Goal:** A coding agent, or a person new to Lunite, learns the language from one page, sees the fix
beside each Lua or Python mistake, and replays a failure with the same seed and limits, offline.

The milestone was added on 2026-12-21, when the owner asked for seven improvements for coding agents
and approved this plan for them. It sits after M4, because `lunite test` runs a script crate's
tests (M4.6), and before M8, so that the help is there while the language grows. One of the seven,
lint rules for library positions, was a task of M13, because the linter's engine needs M12.3 and
M12.5, until the owner dropped it on 2026-12-25 (ADR-0096). Three records hold the decisions:
ADR-0083 (hints for Python's syntax and names, beside messages that don't change), ADR-0084 (the
errors of `run` as JSON with a traceback, and flags for its seed and limits), and ADR-0085 (a test
is one file in `tests/`, and the pages are part of the binary).

- [x] **M5.1 — syntax: hints and fixes for Python's syntax**
  - Note: 2026-12-21, the owner asked for it, and accepted ADR-0083, which keeps every message.
  - Note: built on 2026-12-23 in `crates/syntax/src/parser/habit.rs`. `ParseError::habit` holds what
    the parser found, a `Habit` with its `HabitKind`, and `ParseError::diagnostic` adds its note and
    fix. The table in the spec gained the `elif` after a `return`, which ends the block, so the
    error is at the `elif` itself.
  - Note: a `ParseError` grew from 64 to 72 bytes, so 16 MB of lines of `x = = 1` peak at 88 bytes
    of memory for each byte of source, not 87. A source with no error takes the memory it took, and
    reads in the same time, within 1% on two inputs of 1 MB, dense code and blocks.
  - Note: `x;` repeated, an error in every two bytes, peaks at 232.5 bytes per byte, and at 228.5
    before this task, past the 176 of ADR-0042 (reading a source takes at most 176 bytes per byte),
    whose measurements held no source that dense with errors. The count refuses it in time, with
    `Error::OverBudget` in place of its syntax error. That record says to revisit it when such a
    source is found, which is the owner's decision.
  - Note: `run` and the prompt read a chunk's text again after `Error::Syntax`, which holds only the
    message, in `describe_uncompiled` in `crates/cli/src/run.rs`. An error of the compiler's own, or
    in a file that `require` reads, shows its message alone.
  - Depends: M1.6, M2.20
  - Do:
    - On the parser's error path only, recognize `elif` in an `if` block, `def` before a name, and a
      `:` that ends a block's header, and add a note and a fix to the diagnostic, as
      [`specs/syntax.md`](specs/syntax.md#pythons-syntax-adr-0083) describes. Keep its code,
      message, and span.
    - Show notes as `= hint:` lines in `crates/cli/src/text.rs`, and have `run` and the prompt show
      a syntax error's source line, carets, and hint, as they do for runtime errors
      ([`specs/diagnostics.md`](specs/diagnostics.md#the-text-format)).
  - Accept:
    - `elif a then`, `elif (a) then`, and `elif not a then` each hint "did you mean `elseif`?".
    - `if x:` on line 2 with a call on line 3, which today reads as a method call and fails on a
      later line, gets a hint that names line 2.
    - `def = print`, `def("x")`, and `local elif = 1` still run, and every message is unchanged.
  - Verify: `cargo test -p lunite-syntax -p lunite-cli --locked`

- [x] **M5.2 — vm: hints for Python's names**
  - Note: 2026-12-21, the owner asked for `True`, `False`, `None`, and `len`, and accepted `str` and
    `range` too, because the closest-name hint misleads for them (ADR-0083).
  - Note: built on 2026-12-24. The table is `PythonName` in `crates/syntax/src/python_name.rs`, and
    `Hint::Python` holds one of its names. Only a global whose value is `nil` gets such a hint: a
    field or a method named `len` still gets the closest key of its table.
  - Depends: M2.15
  - Do:
    - In `crates/vm/src/vm/hints.rs`, look up an undefined global named `True`, `False`, `None`,
      `len`, `str`, or `range` in a fixed table before searching for the closest name, as
      [`specs/vm.md`](specs/vm.md#errors) describes.
    - Keep the table in `lunite-syntax`, because the compiler (M8.3) reads it too, and doesn't
      depend on `lunite-vm`.
  - Accept:
    - `len(xs)` hints `#x`, and no longer `set`; `1 + True` hints `true`; `None.x` hints `nil`.
    - A script that defines its own `len` runs it.
  - Verify: `cargo test -p lunite-syntax -p lunite-vm -p lunite --locked`

- [x] **M5.3 — cli: `--seed`, `--memory`, and `--instructions`**
  - Note: 2026-12-21, the owner asked for it, to replay a failure and to run code nobody has read
    (ADR-0084).
  - Note: built on 2026-12-24. The parser puts the flags in `StateOptions`, beside `--sandbox`, and
    `options` in `crates/cli/src/run.rs` makes the state's `Options` from it. They also work at the
    interactive prompt, as `--sandbox` does, because the same command line starts either the prompt
    or a script on standard input. The number is the next argument, and `--seed=7` is an unknown
    option, as `--tree=yes` is.
  - Depends: M3.22, M3.23
  - Do:
    - Set `Options::hash_seed` and `Limits` from the flags, with or without `--sandbox`, for `run`
      and for a script on standard input, as
      [`specs/cli.md`](specs/cli.md#runs-that-repeat-and-their-limits-adr-0084) describes.
  - Accept:
    - Two runs with `--seed 7` give the same table order and the same `math.random` values.
    - `--instructions 1000` stops an endless loop, and `--memory 1000000` a growing table, each with
      status 1. A missing or malformed number is a usage error, with status 2.
  - Verify: `cargo test -p lunite-cli --locked`

- [x] **M5.4 — vm: a traceback for errors that reach the host**
  - Note: 2026-12-21, the owner asked for the traceback in the JSON of `run`. `RuntimeError` has
    none today, so this task adds it (ADR-0084).
  - Note: built on 2026-12-24. `crates/vm/src/vm/traceback.rs` gathers each frame as a `TraceFrame`,
    which `lunite` exports. The list leaves out the host's level, `[C]: in ?`, which
    `debug.traceback` shows last, because the error reaches the host and doesn't leave it. That
    level still counts toward the 22, so past them the main thread keeps the first 10 frames and the
    last 10, and a task's coroutine, which has no such level, keeps the last 11.
  - Depends: M2.15, M3.19
  - Do:
    - Add `RuntimeError::traceback`, a list of frames with each one's chunk, line, and function
      name, as [`specs/vm.md`](specs/vm.md#errors) describes. Gather it before the stack unwinds,
      only for an error that leaves the script, including one from `error`, a library function, or a
      Rust function.
  - Accept:
    - A failed `assert` on line 2 gives line 2.
    - The frames match `debug.traceback` at the same point, and a stack overflow gives at most the
      first 10 and last 11.
    - An error that `pcall` catches gathers none.
  - Verify: `cargo test -p lunite-vm -p lunite --locked`

- [x] **M5.5 — cli: `--format json` for `run` and `parse`**
  - Note: built on 2026-12-24. `crates/cli/src/json.rs` writes the objects, whose fields
    [`specs/diagnostics.md`](specs/diagnostics.md#the-json-format) now settles. An error with no
    code, such as a `goto` with no label, is an `error` with no place and no frames. A place and the
    offsets of a fix count from the start of the file, so they include a byte order mark and a first
    line that starts with `#`, which the columns of `run`'s text leave out. `run` can't end a line
    that a program the script started left unfinished on standard error.
  - Note: 2026-12-21, the owner asked for it (ADR-0084). It needs the JSON crate of M12.9, listed
    later, which M4.5 needs first, so M12.9 is done before this task starts.
  - Note (from M5.1): `describe_uncompiled` in `crates/cli/src/run.rs` has the `Diagnostic` of the
    syntax error that keeps a chunk from compiling, with its notes and fixes, for the object of
    `run`. A habit's span can be on a line before the diagnostic's own.
  - Note (from M12.9): `lunite_json::write` puts a value on one line, so each object needs only a
    line feed after it. Its strings are Rust `String`s, so a message that isn't UTF-8 needs
    converting first.
  - Note (from M5.4): each `TraceFrame` of `RuntimeError::traceback` has a `chunk` and a `function`
    in bytes, which need converting too, and a `line` that is `None` for a native function, whose
    chunk is `[C]`. Nothing in the list marks where a long stack's middle was left out.
  - Depends: M5.1, M5.3, M5.4, M12.9
  - Do:
    - Write one JSON object per line on standard error for each syntax diagnostic, runtime error, or
      limit error, in the form of [`specs/diagnostics.md`](specs/diagnostics.md#the-json-format),
      and settle its field names there.
    - Draw the seed in `run` when `--seed` isn't given, and report it in the object.
  - Accept:
    - The script's standard output is the same bytes in both formats.
    - A runtime error's object has its message, file, line, column, hint, traceback, and seed, and a
      run with that seed gives the same object.
    - Each object is on a line of its own and parses, even when the message isn't valid UTF-8 or the
      script left a line unfinished on standard error.
  - Verify: `cargo test -p lunite-cli --locked`

- [x] **M5.6 — cli: `lunite explain` and a page for each code**
  - Note: 2026-12-24, the registry had 46 codes by now, `P0001` to `P0028` and `M0001` to `M0018`,
    which M4.5 added, so there are 46 pages, 36 KB in all.
    [`specs/cli.md`](specs/cli.md#the-shape-of-a-code-page) gives their shape, which the tests read.
    The `M` pages show parts of a script crate, and the tests run them too, through `lunite sync`,
    though this task asks that only of the `P` pages. The code's letter can be lowercase, as with
    `rustc --explain`.
  - Note: 2026-12-24, the pages of `M0005` and `M0006` name Lunite's version, so each release
    changes them, as [`05-release.md`](05-release.md#making-a-release) says.
  - Note: 2026-12-21, the owner asked for it. The pages are in `crates/cli/`, because Cargo
    publishes only the files in a crate's folder (ADR-0085).
  - Depends: M1.10
  - Do:
    - Write a page for each code in the [registry](specs/diagnostics.md#registry), 28 on 2026-12-21,
      in `crates/cli/pages/codes/`, with its meaning, code that gives it, and the fixed code, and
      build the pages into the binary, as
      [`specs/cli.md`](specs/cli.md#lunite-explain-and-lunite-primer-adr-0085) describes.
    - Add the pages to the update map in [`../CONTRIBUTING.md`](../CONTRIBUTING.md#documentation).
  - Accept:
    - Every registry row has a page, and every page a row.
    - For each `P` code, the page's example gives that code and its fixed example gives none.
    - `lunite explain P0026` works outside the repository, and an unknown code exits with 2.
  - Verify: `cargo test -p lunite-cli --locked`

- [x] **M5.7 — cli: a one-page primer, and `lunite primer`**
  - Note: built on 2026-12-25. The page has 11 examples and 11,856 bytes, of at most 12,000.
    [`specs/cli.md`](specs/cli.md#the-shape-of-the-primer) gives its shape, which
    `crates/cli/tests/primer.rs` reads. The test takes the Lua habits from the table of library
    positions in [`specs/lint.md`](specs/lint.md#library-positions), and Python's names from the one
    of M5.2 in [`specs/vm.md`](specs/vm.md#errors), so a row added to either fails until the page
    names it.
  - Note: the page describes the binary as it is, so it says that Lunite has no `+=` and no classes,
    and that an undefined name and a missing argument are `nil`. M7.2, M7.3, M8.3, and M8.5 change
    those, and M7.5, M8.3, and M8.5 each have a note.
  - Note: 2026-12-21, the owner asked for one page for coding agents, with every example run as a
    test so the page can't drift (ADR-0085).
  - Note (from M5.1): the habits are `elif`, `def`, and a `:` that ends the line of an `if`,
    `elseif`, `while`, or `for` header, of an `else`, or of a function's parameters.
  - Note (from M5.2): the names are `True`, `False`, `None`, `len`, `str`, and `range`. Until M8.3,
    a read of one that raises no error, such as `while True do`, gives no hint.
  - Note (from M5.6): `crates/cli/src/explain.rs` builds each page in with `include_str!`, and
    `crates/cli/tests/explain.rs` splits a page into its fenced blocks and runs them. Compound
    assignment, such as `+=`, doesn't exist until M7.2.
  - Depends: M5.1, M5.2
  - Do:
    - Write `crates/cli/pages/primer.md`: what differs from Lua, then what differs from Python, with
      each example followed by its exact output or error.
    - Print it with `lunite primer`, link it from `README.md` and
      [`specs/language.md`](specs/language.md), and add it to the update map in
      [`../CONTRIBUTING.md`](../CONTRIBUTING.md#documentation).
  - Accept:
    - Every example, run through the binary, gives exactly the text after it.
    - The page covers every Lua and Python habit named in the table of library positions, M5.1, and
      M5.2.
    - The page is at most 12 KB.
  - Verify: `cargo test -p lunite-cli --locked`

- [x] **M5.8 — docs: a skill that teaches coding agents Lunite**
  - Note: added and built on 2026-12-26, before M5.9, because the owner asked for a skill like
    those of other new languages (ADR-0105: an Agent Skill, kept in this repository).
    [`04-quality.md`](04-quality.md#the-agent-skill) says what each file holds and what is tested.
  - Note: 2026-12-26, a first trial: Claude Haiku, a small model, got only the skill and the
    `lunite` command, and three programs to write: counting words, an inventory with a caught error,
    and the shortest path through a maze. Each was correct on its first run. It read the primer and
    the library page too. One run of one model says little about other models or harder tasks.
  - Note: 2026-12-26, nothing has installed the skill in Claude Code yet, because its command wasn't
    there where the skill was written. Once the change is on GitHub, try both commands in
    [`../README.md`](../README.md#teach-your-coding-agent).
  - Depends: M5.7
  - Do:
    - Write `skills/lunite/SKILL.md`, its pages on the library and on embedding, and
      `.claude-plugin/marketplace.json`, as ADR-0105 describes.
    - Say how to install it in `README.md`, in the website's answers, and in `site/llms.txt`, and
      add it to the update map in [`../CONTRIBUTING.md`](../CONTRIBUTING.md#documentation).
  - Accept:
    - Every example gives exactly the text after it, and each habit in the skill's tables does what
      the table says.
    - The library page lists every function that a script can call, and no other.
    - `SKILL.md` is at most 8,000 bytes, and its front matter follows the format.
  - Verify: `cargo test -p lunite-cli --locked`; `cargo test -p lunite --doc --locked`

- [x] **M5.9 — cli: `lunite test`**
  - Note: 2026-12-26, built. A state asks for a test's view of the crates with
    `Lua::add_packages_for_tests`, which `lunite` gained for it. Every test sees the crate of the
    current folder, wherever the test's file is.
  - Note: `lunite run` still runs a script by its path as a loose script, in `tests/` and
    `examples/` too. To find the crate, it would start Cargo in the project's folder, whose settings
    can name a program to run, even with `--sandbox`. M6.11 settles that folder.
  - Note: a test that calls `os.exit` passes with status 0 and fails with any other. A report shows
    the last 16 KB of what a failed test wrote. Both are this task's choices.
  - Note (from M5.8): `skills/lunite/SKILL.md` says that there is no test command yet. Name
    `lunite test` there instead.
  - Note (from M4.6): `Project::find` in `crates/cli/src/project.rs` finds the crate of the current
    folder and makes its graph. `lunite run` treats a script in `tests/` or `examples/` that it gets
    by its path as a loose script, which can't require its crate, so decide here whether `run` finds
    the crate for one too.
  - Note (from M4.5): `ModuleGraph::resolve_in_tests` gives what a name means to a script in a
    crate's `tests/`, with its dev-dependencies, and refuses the crate's private modules. A state's
    `require` asks only `resolve` and `resolve_outside` (M4.4), so this task gives it a way to ask
    for a test.
  - Note: 2026-12-21, promoted from the backlog, where it waited for the author of a script crate to
    ask. The owner asked for it sooner, because coding agents work by running tests over and over
    (ADR-0085).
  - Note (from M5.5): `run::report` and `json::error` in `crates/cli/src/` make the text or the
    object of the error that stopped a run, as a line for standard error. What a script writes there
    goes through `run::Output`, which can keep a test's output until the test ends.
  - Note: 2026-12-25, `lunite run` will give a script no files and no shell without a flag
    (ADR-0099, M6.11). M6.11 asks whether tests get the same default, so this task gives them what
    `run` gives today, in one place that M6.11 can change.
  - Note: 2026-12-26, M6.11 also asks in which folder Cargo starts when `lunite run` runs a script
    crate. `lunite test` finds its crate the same way, so keep that in one place too.
  - Depends: M4.6, M5.3, M5.5
  - Do:
    - Run each `.lit` file directly in `tests/`, or each path given, in a state of its own, in order
      of path, as [`specs/cli.md`](specs/cli.md#lunite-test-adr-0085) describes. A test passes when
      it ends without an error. Take M5.3's flags and `--format json`, and show a test's output
      only when it fails.
  - Accept:
    - A failed `assert` shows its file and line, and the command exits with 1; it exits with 0 when
      all pass, and with 2 when it finds no tests.
    - A global that one test sets is gone in the next, and `--instructions` stops an endless test
      and goes on to the next.
  - Verify: `cargo test -p lunite-cli --locked`

**Exit criteria (M5):** A person gives an agent only the `lunite` binary, and it writes a small
program with tests, fixes a planted failure from the JSON output, and replays it with the reported
seed.

---

## M6 — Run an agent's code faster, and safely by default

**Goal:** The interpreter takes less time for the same scripts, and a script that nobody has read
yet can't reach a file, flood its host with output, run without end, or change the library for other
code.

The milestone was added on 2026-12-25, when the owner approved eight changes that the agent proposed
after testing the current build. It holds five of them (ADR-0097 through ADR-0100, and the nightly
fuzz run). M8.4, M9, and M17 hold the other three. M6.8 and M17.3 moved here from M11, and on
2027-01-01 M17.3 went on to M17 (ADR-0114: build specialized instructions only with the JIT).

On 2026-12-26 the owner approved a new order and three more tasks: M6.4, M6.5, and M6.6, which make
the limits cover the work, the memory, and the stack that they miss today. They come before the
tasks from M6.7 on, because the default that M6.11 builds is only as safe as those limits.

M6.1, M6.2, and M6.3 moved here from M7. They tested the dense syntax on real models, and come first
because their answer decided whether M7 goes on. On 2026-12-27 the owner decided that it does
(ADR-0106: Lunite keeps the dense syntax). M7's goal and exit criteria cover the three.

- [x] **M6.1 — docs: the grammar and the reference that the test uses**
  - Note: 2026-12-26, [`specs/dense.md`](specs/dense.md) holds the grammar, the library's design,
    the three variants, and 40 numbered choices for the owner, each with the other way it could go.
    M6.3's record settles them. The reference is `experiments/reference.md`: 1,483 tokens in both
    `o200k_base` and `cl100k_base`.
  - Note: 2026-12-26, the owner agreed to test the 40 choices as they stand. M6.2 translates them,
    and M6.3's record makes them final.
  - Note: 2026-12-26, a throwaway parser and interpreter, which aren't in the repository, read the
    grammar from the document. They ran its examples, those of the reference, and the 12 dense
    programs, which print what their versions in today's syntax print.
  - Note: 2026-12-26, the dense programs held more mistakes than their `README.md` listed.
    Corrected, they take 1,085 tokens with today's library and 847 with the denser one, where
    ADR-0094 counted 1,069 and 809. Python takes 1,060, so the syntax alone no longer matches it.
  - Note: 2026-12-26, moved with M6.2 and M6.3 from M7 to the start of M6, the owner's choice.
  - Note: 2026-12-26, the six programs of ADR-0094 are in `experiments/programs/`: in today's
    syntax, in the dense one with today's library, in the dense one with a denser library, and in
    Python. Nothing has parsed the dense forms. The folder's `README.md` lists the mistakes found so
    far.
  - Note: 2026-12-25, the standard library will be read-only from M6.9 on (ADR-0098), so the
    grammar needs no way to add a method to a type of the library's, and M6.2's library script adds
    none. A call such as `string.upper(s)` will always mean the library's function unless a local
    has the name.
  - Depends: M5.7
  - Do:
    - Write the whole grammar of ADR-0094 in `docs/specs/dense.md`, and a reference of at most 1,500
      tokens for a model to read. Add the document to the table in `CLAUDE.md`.
    - Design each function of the denser library that M7.4 will build: its name, arguments, result,
      and errors, and the work it counts. For JSON, also settle integers above 2^53, `null`, a key
      given twice, and how deep a value may nest.
    - Settle what ADR-0094 leaves open, and list each choice for the owner: whether `.` passes the
      value before it, and what a map does with a key named like a method; where a statement goes on
      to the next line; how `{` that opens a map differs from one that opens a block; what a body
      whose last statement isn't an expression returns; conditional expressions; how a function
      assigns an outer function's local; type annotations; format specs in strings; how a string
      escapes `{`, so that the text that `%q` and `!r` write still reads back as the same string,
      now that every string interpolates; what happens to metatables, `goto`, and `repeat`; and, for
      a type, inheritance, static functions, what `type(x)`, `in`, and the functions on metatables
      do with an instance, and how code checks that a value is an instance.
    - Settle in the same way the forms that the saved dense programs use and ADR-0094 doesn't list,
      such as `try e`, `e?`, a range `0..4`, a computed key `{[k]: v}`, a `for` over a map, and a
      map that keeps the order in which its keys were added.
    - Name the variants to test: indentation in place of braces, no optional spaces, and one
      language of symbols.
    - Correct the mistakes that `experiments/programs/README.md` lists in the dense programs, and
      bring that file up to date.
  - Accept:
    - The programs in `experiments/programs/dense/` and `experiments/programs/dense-library/` follow
      the grammar, and call only functions that today's library has or that the design names. Each
      rule has an example.
  - Verify: read the rendered document

- [x] **M6.2 — experiment: run the dense syntax by translating it**
  - Note: 2026-12-27, `experiments/dense/` holds the translator and `library.lit`, and its
    `README.md` says how to run a program, and where a translated one differs. Its tests run the six
    programs in both forms, in both without optional spaces, and in copies written with indentation
    and with symbols. They also run every example of [`specs/dense.md`](specs/dense.md) and of the
    reference.
  - Note: 2026-12-27, neither indentation nor symbols saves tokens on the six programs with the
    denser library: they take 855 and 851 tokens, and the syntax itself 847.
  - Note: 2026-12-27, a throwaway script changed a few tokens of the programs at random, 97,860
    times. The translator crashed on none, and today's compiler accepted each of the 15,505 that it
    translated. An earlier run found two mistakes, which now have tests.
  - Note: 2026-12-27, CI doesn't run the package's tests, because the package is outside the
    workspace and M7.5 deletes it.
  - Note (from M6.1): today's tables can't stand for the maps of
    [`specs/dense.md`](specs/dense.md#maps), which keep their order, count their keys with `#`, and
    print their contents. The library script needs a map of its own, and `type` must give `"map"`
    for it.
  - Note (from M6.1): whether `x.f(a)` passes `x` depends on the value, so its translation calls a
    helper as it runs. The spec's examples give the output of each line, and make a test for the
    translator.
  - Depends: M6.1
  - Do:
    - Write a translator from the dense syntax and its variants to today's Lunite in
      `experiments/dense/`, a Rust package outside the workspace with no dependencies, with the
      denser library as a Lunite script. It keeps each statement on its line, so that errors point
      at the right one. M7.5 deletes it.
  - Accept:
    - The six programs in `experiments/programs/`, in the dense syntax with today's library and with
      the denser one, print what their versions in today's syntax print, apart from the script's
      name and line in an error.
  - Verify: `cargo test --manifest-path experiments/dense/Cargo.toml --locked`

- [x] **M6.3 — experiment: test the syntax on real models, and settle it**
  - Note: 2026-12-26, M6 changes the interpreter while the models run, so every run uses one saved
    release build.
  - Note: 2026-12-27, the owner chose to run the models on the owner's own subscriptions, through
    their makers' command-line tools: `claude`, `codex`, and Google's `agy`. The models are Claude
    Opus 5.6, GPT-6.2 Sol, Gemini 4 Hydrogen, Claude Haiku 5.5, and GPT-6 Luna. DeepSeek V4.1 Flash,
    which the agent had also suggested, is in none of the subscriptions. The rest of the agent's
    proposal stands: at most $100, counted at the prices of the makers' APIs, with a pilot first;
    tasks from about 200 to 2,000 tokens long in Python; and a decision by the count for one session
    of all eight tasks.
  - Note: 2026-12-27, the owner then added a subscription to GitHub Copilot. Of the models that only
    it offers, Kimi K3.1 Pro and MAI Code 2 joined the test, in Python, the dense syntax, and the
    forms that the next note adds. Grok 4.7 was tried and left out: it thought for five minutes on
    an answer, for about $0.15, and then stopped to look for tools that the test doesn't give it.
  - Note: 2026-12-27, the agent added three forms after the pilot, which pointed to Python: Python
    without the parts that Lunite would lack, today's syntax, and Lua 5.5. They show what else
    Lunite could read, and at what price. The agent also added whole sessions, all eight tasks in
    one conversation, because the owner decides by the count for one session. A small run at a low
    effort checks that the result doesn't depend on how long a model thinks.
  - Note: 2026-12-27, [`experiments/tasks/`](../experiments/tasks/README.md) holds the results, with
    every answer. Every model cost less in Python than in the dense syntax, which cost 1.45 to
    2.60 times as much, and no variant changed that. Python without the missing parts came closest,
    at 0.87 to 1.29 times. The runs used a release build of commit `c382f2c`.
  - Note: 2026-12-27, the agent gave the owner four ways to go on: that limited Python, which it
    recommended, today's syntax, Lua 5.5, and the dense syntax. The owner chose the dense syntax, so
    every task goes on as planned. ADR-0106 records the choice, the changes to the syntax and its
    library, and the limit that stands for 1,500 tokens: 4,200 bytes. The owner also changed an
    assumption of the [overview](00-overview.md#assumptions), that models write the dense syntax
    about as reliably as Python, to what the test found.
  - Note: 2026-12-29, the owner asked for a benchmark of how accurately agents write Lunite, against
    the six other languages on the website. So the seven models did the eight tasks in JavaScript,
    Ruby, Perl, and LuaJIT too, and
    [the test's page](../experiments/tasks/README.md#how-often-the-models-were-right) compares how
    often they were right. On the first try, that was in 73% of the runs in today's syntax, the
    fewest of the seven languages, and in 70% in the dense one. Within five tries, they finished 93%
    and 96%, and 97% to 100% in the other languages. No decision and no task changes.
  - Note: 2027-01-01, because the website compares Lunite with Monty, Rhai, and mlua now (ADR-0113),
    the seven models did the eight tasks in Monty and in Rhai too, 128 runs in each. mlua runs Lua
    5.5, so its results are those of that language. On the first try, the models were right in 91%
    of the runs in Monty and 82% in Rhai, against 73% in today's syntax and 76% in Lua 5.5. Within
    five tries, they finished 99% and 95%, against 93% and 97%. A session of the tasks cost 0.57
    times as much in Monty as in today's syntax, and 1.06 times as much in Rhai. No decision and no
    task changes.
  - Note (from M6.1): each prompt in the dense syntax holds `experiments/reference.md` whole. A
    variant needs a copy of it with its examples in that variant's form.
  - Note (from M6.2): run each answer as `experiments/dense/README.md` says, with a release build
    of the translator. An error that `lunite run` shows holds the translated line, and its hint is
    for today's syntax. Give the model the message, and the line of its own program that the message
    names.
  - Note (from M6.2): the translator settled six details that the grammar left open, such as the
    type of a type. ADR-0106 keeps them, and [`specs/dense.md`](specs/dense.md) states them.
  - Note (from M6.2): a translated program is slower than the final syntax will be, so the time an
    answer takes says nothing about the design. Lunite code can drop the extra arguments that a
    library function passes only with the `debug` library, so run the answers without `--sandbox`.
  - Note (from M6.1): the grammar refuses forms that a model may write from habit, such as named
    arguments, `f"…"`, `{a, b}` as a map, and `def`. Count how often each appears, because each is a
    choice in [`specs/dense.md`](specs/dense.md#choices-for-the-owner) that can still change.
  - Depends: M6.2
  - Decide first:
    - Which models run it, and the most it may cost.
    - How large the tasks are. The agent recommends programs from about 200 to 2,000 tokens long in
      Python, because a reference of 1,500 tokens weighs more on a small task than on a large one.
    - How the reference counts: once for each task, or once for a session of several. By ADR-0095's
      figures, a reference of 1,500 tokens pays for itself only after about 6,300 tokens of Python.
      Few tasks of these sizes read and write that much, so counting it once for each task nearly
      settles the result before the test runs. The agent recommends deciding by the count for one
      session of all eight tasks, and reporting both counts.
  - Do:
    - Write eight tasks in `experiments/tasks/`, each with a hidden check: write a program, change
      one, and fix a bug in one. Give each to every model in Python, in the dense syntax, and in
      each variant, at least twice, with the output of a failed check as the next message, for at
      most five tries.
    - Write each prompt to a file and read each answer from one, so that Lunite calls no model's
      service and needs no key. Run every script with one release build, and record its commit.
    - Record the tokens each run spends, the reference included, and the tries it takes. Keep apart
      the tokens that the model reads, reads from a cache, writes, and spends on reasoning that it
      doesn't show, wherever its service reports them, and give each run's price beside them. Record
      the size of each task, in tokens of its Python answer, and keep every answer, with the mistake
      behind each failed try.
    - Propose the final syntax and library in a new decision record, with the limit in bytes that
      stands for 1,500 tokens.
    - If the owner stops the milestone because Python wins, propose how the tasks that depend on
      M7.1 to M7.5, in M8 and M10 among others, go on. Tick this box only once the owner has
      chosen, because M7.1 needs nothing but this tick to start.
  - Accept:
    - The record gives, for each model and form, the tokens for each finished task and how many
      tasks it finished.
    - The owner accepts the final syntax and library, or stops the milestone here because Python
      wins and chooses how the plan goes on.
  - Verify: the owner reads the results

- [x] **M6.4 — vm: count the work of every operation against the instruction limit**
  - Note: added on 2026-12-26, the owner's choice. A note on M3.6 describes one gap: joining
    strings with `+` copies their bytes and counts no work. The agent found on 2026-12-26 that other
    operations whose work grows with their data don't count it either.
  - Note (from M3.6): the `interpreter` fuzz target stops at 10,000 instructions because of those
    joins, so its limit can rise once they count.
  - Note: 2026-12-27, the owner chose one unit for each 64 bytes, from 64 bytes, 1 byte, and 256
    bytes. ADR-0107 records it, with what every other kind of work counts and what a task that may
    pause does when its budget runs out inside an instruction.
  - Note: 2026-12-27, no limit stopped a comparison of tuples whose levels each hold the level below
    twice, or a lookup with one as the key, although the pairs to compare double with each level.
    Both are fixed.
  - Note: 2026-12-27, the test is `crates/lunite/tests/work_units.rs`. The counts that are the same
    on every target are in `crates/testkit/src/units.rs`, and a change to a unit changes them. They
    hold for the scripts as they are written there: even an indentation is a byte that compiling
    counts.
  - Note: 2026-12-28, 268 scripts that each repeat one kind of work took at most about 350 ns for
    each unit in a release build, and a plain loop 12 ns. The `interpreter` fuzz target now stops at
    40,000 instructions, at which its slowest input takes about 0.28 s of its limit of 1 s.
  - Note: 2026-12-28, the 14 counted scripts took the same units in a debug and a release build on
    x86-64 Linux, and in Chrome 159, where the module is a 32-bit target. On the other targets, CI's
    platform jobs run the same test.
  - Note: 2026-12-28, a run that removed each of the 124 counts in turn found 24 that no test
    noticed. Each has a test now, and fails it when the count is gone.
  - Note: 2026-12-27, left as it was: a library function that counted before this task, such as
    `string.rep`, still ends a task made to pause when a slice has too few units left for it. A host
    that gives its tasks small slices will meet that first.
  - Depends: M3.6
  - Decide first: how many bytes one work unit stands for when an operator copies or compares them.
    The library's functions count one unit for each byte. The agent recommends one for each 64 bytes
    for operators, because until M8.1 a loop that appends to a string copies the whole string on
    each pass, and would reach the default limit early.
  - Do:
    - Find each instruction, operator, and library function whose work grows with its data and isn't
      counted. Look at operators on strings and collections, key lookups, calls, compiling a source,
      the loop collector and finalizers, and the base library.
    - Have each count its work, before it starts wherever it knows how much there is, and stop at
      the limit.
    - Describe the units in [`specs/sandbox.md`](specs/sandbox.md#limits), and record them in a
      decision record, because a script can then stop at a different point than today.
  - Accept:
    - A test runs every operator and library function whose work grows with its data on a large
      input under a small limit, and fails for each one that finishes. It also lists those whose
      work doesn't grow, and fails when a library function is in neither group.
    - The same test covers calls, compiling a source, and a loop collection with its finalizers.
    - A script counts the same units on every target.
  - Verify: `cargo test -p lunite -p lunite-vm -p lunite-stdlib --locked`

- [x] **M6.5 — vm: bound the memory that a state's process takes**
  - Note: added on 2026-12-26, the owner's choice. The memory limit applies to a count made from
    fixed charges (ADR-0021: bytes are counted alike on every target), not to the memory that the
    process takes. The count leaves out some of the buffers in which operators and library functions
    build a result, and the memory that the compiler takes once a source is read. It also leaves out
    the slots that an arena, the pool that holds a state's objects of one kind, keeps after its
    objects are freed.
  - Note: ADR-0021 asks to look at that decision again when a state's real memory is more than twice
    its counted bytes. The agent measured such a state on 2026-12-26.
  - Note (from M6.4): 2026-12-27, these buffers have a size that a script decides, and no
    `Heap::make_room` before them. In `crates/vm/src/`: the text of `+`, `JOIN`, and `REPR`; the
    table with which `in` searches a string; the bytes of a tuple that is hashed; the parts that a
    comparison of tuple keys remembers; the members that a set operator collects; and the characters
    of a format's spec. In `crates/stdlib/src/`: the copy of a string that `arguments::copied`
    makes, as `print` does; the pieces that `load` gets from its reader; the parts of `gsub`'s
    replacement string; and the message of `warn`.
  - Note: 2026-12-30, the owner chose to count the slots against the limit, a multiple of 3, and to
    document the gaps that the system's allocator leaves between blocks, which no check in Lunite
    can bound. ADR-0109 records the three choices, and what the agent settled for them.
  - Note: 2026-12-30, in a release build on x86-64 Linux, with limits of 4 to 28 MB, the worst
    script asks the system for 2.5 times its limit. Before, a script that joined 64 long strings in
    one f-string took 26.6 times a limit of 16 MB.
    [`specs/sandbox.md`](specs/sandbox.md#what-the-memory-limit-bounds) gives the bound and what it
    leaves out.
  - Note: 2026-12-30, the tests are in `crates/lunite/tests/`: `process_memory.rs` measures
    processes on Linux, and `memory_limits.rs` runs on every target. They run the same 364 operators
    and library functions as `work_units.rs`, from `operations/mod.rs`, so a new library function
    needs one entry there for all three.
  - Note: 2026-12-30, the tests found five faults of the code as it was, which are fixed. A memory
    limit could leave a coroutine that others could never resume, with the status `normal`; a resume
    that it stopped lost the values passed to it; a load that it stopped left its functions in the
    state; and `os.tmpname` left a file behind when its name had no room. When the system refused
    memory just before a finalizer, the finalizer never ran, and its object stayed in the state.
  - Note: 2026-12-30, a gap that M6.4 left is closed: the warning of a finalizer's error copied the
    error's message without counting work. It counts one unit for each 64 bytes now.
  - Note: 2026-12-30, the agent ran 1.2 million scripts, cut and joined at random from those of the
    tests, on this version and the one before. Their results, errors, output, and counted bytes were
    the same. Only work units differed: for the warnings above, by 2 for `debug.getlocal` of a
    function with 41 locals, and by at most 6 in scripts with weak tables.
  - Note: 2026-12-30, the agent also ran 190,000 such scripts, and the 364 operations under ten
    memory limits, on x86-64 and as WebAssembly in Node, the one 32-bit target. Results, errors,
    counted bytes, and work units were the same. In a module of at most 48 MB, each script of
    `process_memory.rs` that fills the memory got `not enough memory`, and the module went on.
  - Note: 2026-12-30, those runs also found three faults that only the web shows. They are older
    than this task, and none is fixed yet:
    - In a state with every file, `os.tmpname` and `io.tmpfile` end the module, because Rust's
      `env::temp_dir` panics where there are no files.
    - `utf8.codepoint('abc', 4294967296)` raises its `out of bounds` for argument 2, and on the
      other targets for argument 3.
    - An operation that asks for more than 2^32 work units counts 2^32 − 1, because `Heap::spend`
      takes a `usize`. So under an instruction limit above that, or none, it can count less than
      elsewhere, or give another error.
  - Note: 2026-12-31, the three faults are fixed. On the web, `os.tmpname` and `io.tmpfile` now fail
    as they do on a system that can make no file, and `utf8.codepoint` names argument 3. A number
    that a script chooses, such as the length of `string.rep`'s result, counts whole on every
    target, and is checked whole against the memory limit. `Heap::spend_units` and
    `NativeCall::spend_units`, which are new, take such a number as a `u64`. Each fault made the web
    harness fail before its fix: in `tests/conformance/utf8.lit`, in
    `crates/testkit/src/units.rs`, and in `xtask/webtest/unrestricted.lit`, which is new.
  - Depends: M3.6
  - Decide first: what happens with the slots that an arena keeps. The limit can count them, the
    arena can give them back to the system, or the documents can say how much more memory than its
    limit a state may need. The agent recommends counting them, because a host sets the limit to
    protect its process. The cost is that a script that once held many objects of one kind has less
    memory left for the other kinds.
  - Do:
    - Before filling a buffer whose size a script decides, and before the compiler takes memory for
      a source it has read, check the bytes against the memory limit, as `Heap::make_room` does for
      the string functions.
    - Build what the owner chose for the arenas' slots. Counting them changes ADR-0021, so that
      needs a new decision record.
    - Agree with the owner on the most memory that a state's process may take, as a multiple of its
      memory limit, and give that number in [`specs/sandbox.md`](specs/sandbox.md#limits).
    - Return an error wherever the system refuses memory whose size a script decides, as
      [`specs/memory.md`](specs/memory.md#memory-accounting) promises, instead of ending the
      process.
  - Accept:
    - On Linux, a test runs hostile scripts in a process of their own, and that process's peak
      memory stays within the multiple of the limit that
      [`specs/sandbox.md`](specs/sandbox.md#limits) gives.
    - In a process whose memory the system limits, a script in a state without a memory limit gets
      `not enough memory`, which `pcall` catches, and the process goes on.
  - Verify: `cargo test -p lunite -p lunite-vm -p lunite-stdlib --locked`

- [x] **M6.6 — vm: fit 200 nested calls into the stack that the documents promise**
  - Note: added on 2026-12-26, the owner's choice. A native function's plain calls nest in Rust, up
    to 200 levels (ADR-0053), and the documents say that a thread needs about 600 KB of stack for
    them in a release build. That figure was measured before the standard library existed. The agent
    found on 2026-12-26 that some of the library's functions need more. M3.26 was to check the
    figure on each target, and its notes record no measurement.
  - Note: 2026-12-31, the owner chose smaller frames (ADR-0110: 200 nested calls in 1 MB of stack).
    The limit stays at 200, and a thread that runs a state needs 1 MB of stack in a release build
    and 4 MB in a debug build. ADR-0110 gives the figures before and after, and the options.
  - Note: 2026-12-31, how the agent measured them: it gave a thread a stack of 64 MB, ran one script
    of `crates/testkit/src/nesting.rs` on it, and looked for the deepest byte of the stack that
    wasn't zero anymore. Reading the stack takes `unsafe` code, so that program isn't in the
    repository. In Node, it ran each script with smaller and smaller values of V8's option
    `--stack-size`, down to the least at which the script still nested 200 calls.
  - Note: 2026-12-31, one cause wasn't in the plain calls. `table.sort` called itself for a part of
    its table, and no limit counted those calls. A comparator that sorted again could run under
    several of them, so that kind took the most stack in a debug build, 6,617 KB. `sort` doesn't
    call itself anymore.
  - Note: 2026-12-31, the test passed on x86-64 Linux, and on Android on x86-64 and AArch64 in an
    emulator, in both builds, and the web harness passed in Chrome and Firefox.
  - Note: 2027-01-01, CI run 53181997170, on the push of `c53c1e9` to `main`, passed all 18 jobs.
    Its logs show the test of nested calls passing in a debug build on every target that runs the
    tests, in a release build in the Test job and the five native jobs, and in headless Chrome for
    the web. That commit holds M6.7 too, whose quick loop takes a little more stack for each level.
  - Depends: M3.26
  - Do:
    - Measure the stack that 200 levels take through each kind of native function, in a release and
      a debug build, on every target that CI runs. Show the owner the figures, and record what the
      owner chooses: smaller frames, a lower limit than 200, or a larger stack that hosts must give
      a thread. ADR-0053 asks this question when a target's threads can't hold 200 levels.
    - Build what the owner chose.
    - Correct the figure in [`01-architecture.md`](01-architecture.md#threads),
      [`03-platforms.md`](03-platforms.md), [`specs/vm.md`](specs/vm.md), and the crate docs of
      `lunite-vm`, and give it to hosts in the crate docs of `lunite`.
  - Accept:
    - On every target that CI runs, calls nested through each of those functions up to the limit
      succeed, one more ends with `C stack overflow`, and the process goes on. The tests run on a
      thread with the stack that the documents give for their build. On the web, which has no
      threads, a script that the web harness runs shows the same in the page.
  - Verify: `cargo test --workspace --locked`;
    `cargo test --release -p lunite -p lunite-stdlib --locked`; the platform jobs of a CI run pass

- [x] **M6.7 — vm: find where the interpreter's time goes**
  - Note: 2026-12-25, ADR-0097 lists the five programs and their times. Checks after each
    instruction aren't the main cost: running the ones for hooks, collections, and finalizers once
    in 256 instructions saved about 5%, and link-time optimization saved nothing.
  - Note: 2026-12-25, places to look first, from reading the code: `Error` is 56 bytes, and almost
    every function that an instruction calls returns it in a `Result`; `Vm::fetch` finds the running
    prototype in its arena again for each instruction; and each read of a constant does the same.
  - Note: 2026-12-26, the five programs are in `benches/lua/`, with their Lua 5.5 twins in
    `benches/lua/reference/` and the Python versions that ADR-0097 timed in `benches/python/`.
  - Note: 2026-12-26, the development machine now has Linux's profiler, `perf` 7.3.9. Without
    administrator rights it samples only a program's own code, not the kernel's.
    `perf record -e cycles:u` asks for exactly that.
  - Note: 2026-12-26, first shares of the time, from one run of each program: `fib` spent 23% in
    `Vm::execute`, 20% in `Stack::truncate`, and 5% in `Vm::fetch`; `loop` 55% in `Vm::execute`, 16%
    in `Vm::fetch`, and 14% in `binary_op`; `sieve` 23% each in `Vm::execute` and `Vm::for_loop`,
    11% in `Table::get`, and 9% in `Heap::table_set`; `objects` 10% in `Vm::execute` and 8% in
    `Heap::free_dying`; and `words` 13% in `Vm::execute`.
  - Note (from M6.6): 2026-12-31, the loop is now `Vm::run_loop`, and `Vm::execute` returns to it
    for each native function. Three of the five programs take fewer processor cycles than before:
    `loop` 15.0%, `fib` 10.7%, and `sieve` 9.0%. The other two changed by less than 1%. What the
    loop calls must stay out of its frame, with `#[inline(never)]`, or 200 nested calls don't fit in
    1 MB of stack anymore (ADR-0110), and `crates/lunite/tests/nested_calls.rs` fails.
  - Note: 2026-12-31, the owner chose the target for this task and M17.3: 2.5 times PUC-Rio's time,
    by geometric mean over the 15 programs in `benches/lua/`. They took 6.9 times as long before the
    first fix, and take 2.3 times as long now.
  - Note: 2026-12-31, the share of each program's processor cycles that each function took before
    the first fix, in percent, from `perf record -e cycles:u -F 4000`. A dash stands for less than
    half a percent, and a function that took less than 4% of every program is one of the others.
    Reading, counting, and checking each instruction took 66% of `loop` and 52% of `sieve`, mostly
    in `Vm::execute` and `Vm::fetch`, and calls and returns 57% of `fib`.

    | Function | `loop` | `fib` | `sieve` | `words` | `objects` |
    | :- | -: | -: | -: | -: | -: |
    | `Vm::execute` | 38 | 12 | 38 | 12 | 12 |
    | `Vm::fetch` | 27 | 9 | 8 | 6 | 5 |
    | `Stack::truncate` | — | 22 | — | 4 | 5 |
    | `Vm::binary_op` for arithmetic | 11 | 7 | — | 3 | 1 |
    | `Table::get` | — | — | 14 | 2 | 5 |
    | `Heap::table_set` | — | — | 11 | 2 | 2 |
    | `Heap::free_dying` | — | 1 | 3 | 2 | 7 |
    | `Heap::with_room` in `Vm::enter` and `Vm::invoke` | — | 9 | — | 1 | 1 |
    | `Vm::compare` | 6 | 3 | — | — | — |
    | `Vm::leave` | — | 7 | — | — | 1 |
    | `Vm::place_results` | — | 6 | — | 2 | 1 |
    | `Part::find` | — | — | — | 3 | 4 |
    | `Vm::store_loop` | — | — | 5 | 1 | — |
    | `Vm::order` | 4 | 2 | — | — | — |
    | `Table::set` | — | — | 4 | 1 | — |
    | `Interned::probe` | — | — | — | 5 | — |
    | `Vm::invoke` | — | 4 | — | 1 | 1 |
    | All others | 12 | 19 | 16 | 55 | 54 |

  - Note: 2027-01-01, the fixes, in the order of the next table's columns. ADR-0111 (a quick loop
    beside the general code) describes the design behind most of them.

    1. **Code at hand.** A running frame holds its function's code and constants, and no longer
       finds them in the arena for each instruction. The kind of a value fills a whole 8-byte word,
       and a handle is one word too, so the processor copies each in one step.
    2. **The quick loop,** for instructions that only use registers and constants. The limit is
       checked for all the code up to the end of a function at once.
    3. Tables, lists, upvalues, and the lookup of a method's function, in the quick loop.
    4. Calls and returns in the quick loop, and a register stack whose slots past its end always
       hold `nil`.
    5. Results of native functions without a check for each, one number that says when the next loop
       collection is due, tables that are made where they stay, and one walk over a table's
       references when it is freed.
    6. Plain loops in place of chains of iterators, where strings are looked up and where the loop
       collector follows references.
    7. Native functions called straight from `Vm::execute`.
    8. New tables, tail calls, and the steps of `for` loops, in the quick loop.

  - Note: 2027-01-01, each program's time after each fix, as a multiple of PUC-Rio's: the least
    processor cycles of five runs (`perf stat -e cycles:u`), with hash seed 1, on the development
    machine, an Intel Core i7-11800H with Linux. The second column gives PUC-Rio's own time.

    | Program | PUC-Rio | Before | 1 | 2 | 3 | 4 | 5 | 6 | 7 | 8 |
    | :- | -: | -: | -: | -: | -: | -: | -: | -: | -: | -: |
    | `loop` | 62 ms | 9.06 | 8.93 | 1.23 | 1.47 | 1.45 | 1.45 | 1.30 | 1.39 | 1.29 |
    | `fib` | 51 ms | 13.38 | 13.01 | 10.53 | 10.44 | 2.49 | 2.48 | 2.54 | 2.45 | 2.42 |
    | `sieve` | 75 ms | 17.12 | 12.50 | 9.46 | 2.87 | 2.69 | 2.33 | 2.29 | 2.28 | 2.27 |
    | `words` | 109 ms | 4.77 | 4.54 | 4.07 | 3.09 | 2.83 | 2.78 | 2.69 | 2.36 | 2.40 |
    | `objects` | 192 ms | 10.15 | 8.68 | 9.69 | 6.80 | 5.10 | 4.45 | 4.32 | 4.28 | 3.52 |
    | `closures` | 69 ms | 12.27 | 11.80 | 11.49 | 8.17 | 2.83 | 2.79 | 2.82 | 2.75 | 2.83 |
    | `matrix` | 25 ms | 12.58 | 10.16 | 8.18 | 2.27 | 2.22 | 2.16 | 2.14 | 1.99 | 2.03 |
    | `planets` | 83 ms | 12.31 | 11.53 | 9.21 | 3.07 | 2.58 | 2.48 | 2.44 | 2.39 | 2.05 |
    | `trees` | 100 ms | 7.67 | 6.82 | 6.55 | 5.45 | 4.08 | 3.49 | 3.36 | 3.27 | 2.32 |
    | `sort` | 268 ms | 1.84 | 1.57 | 1.57 | 1.38 | 1.32 | 1.13 | 1.11 | 1.08 | 0.98 |
    | `rows` | 173 ms | 3.44 | 3.33 | 3.30 | 3.03 | 2.97 | 2.92 | 2.82 | 2.79 | 2.84 |
    | `logs` | 193 ms | 3.44 | 3.37 | 2.96 | 2.80 | 2.41 | 2.39 | 2.32 | 2.21 | 2.25 |
    | `files` | 122 ms | 6.00 | 5.22 | 5.06 | 5.33 | 4.19 | 4.01 | 3.93 | 3.66 | 3.32 |
    | `errors` | 109 ms | 4.62 | 4.43 | 3.82 | 3.77 | 3.01 | 2.87 | 2.79 | 2.59 | 2.60 |
    | `compile` | 57 ms | 4.07 | 4.05 | 4.13 | 4.04 | 4.03 | 4.03 | 3.97 | 3.98 | 3.97 |
    | Geometric mean of the first five | | 10.01 | 8.94 | 5.46 | 3.92 | 2.69 | 2.53 | 2.45 | 2.39 | 2.27 |
    | Geometric mean of all 15 | | 6.87 | 6.26 | 5.03 | 3.65 | 2.77 | 2.63 | 2.57 | 2.48 | 2.34 |

  - Note: 2027-01-01, the agent also timed the 271 scripts with which M6.4 looked for work that no
    limit counted, most of them a loop of one kind of operation. They take 30% fewer processor
    cycles than before the first fix, by geometric mean. 222 of them take at least 3% fewer, and
    seven over 3% more: six of these take 4% to 6% more, most of which make closures or tuples, and
    one, which declares 190 local variables at once, 26% more. The quick loop leaves those
    instructions to the general code.
  - Note: 2027-01-01, no fix changed what a script does or counts. The agent ran 600,000 generated
    scripts on the code before the first fix and after the last, each in five ways: under three sets
    of limits, as a task that pauses after every 100 to 160 instructions, and with the loop
    collector's pause at 0, so that it runs as often as it can. It compared their output, errors,
    tracebacks, instructions, work units, and bytes. It also ran more than 1.6 million generated
    programs of bytecode in the quick loop and in the general code. This found one fault, in the
    quick step of a `for` loop, which has a test now.
  - Depends: M3.21
  - Do:
    - Profile each of the five programs, and record the functions that take the most time. Show the
      owner the profile before the first fix, and record the target the owner chooses: the time, as
      a multiple of PUC-Rio's, at which this task and M17.3 stop. The target isn't one of the
      budgets in [`00-overview.md`](00-overview.md#budgets).
    - Fix the largest causes in safe Rust, one at a time, and keep each fix that makes the programs
      faster.
  - Accept:
    - A note on this task gives the share of time by function, and each program's time before and
      after each fix, and the target.
    - Every conformance script prints its recorded output and its stored collection log.
  - Verify: `cargo test --workspace --locked`

- [x] **M6.8 — xtask: benchmarks and the benchmark machine**
  - Note: 2026-12-25, moved from M11 to M6, ahead of the dense syntax, the owner's choice
    (ADR-0097).
  - Note: 2026-12-22, moved from M17 to M11, after the first release, the owner's choice (ADR-0091).
  - Note (from M2.12): ADR-0018 asks to revisit the loop collector if counting and recording
    candidates together take more than a third of the interpreter's run time. A candidate is
    recorded at each decrement that leaves a count above 0 on an object not yet in the list, and the
    interpreter counts each instruction and checks the schedule after it.
  - Note (from M3.22): a release build of `lunite run` took 2.3 s for the 80 million instructions
    of `local n = 0 while n < 20000000 do n = n + 1 end`, 4 a pass by a count hook, on the
    development machine with other builds running: about 35 million instructions a second, so the
    default instruction limit of 1,000,000,000 is about 30 s of one call there. ADR-0030 asks this
    task to check that no benchmark script reaches a default limit.
  - Note (from M2.6): `lunite-math`'s functions take about 2–6 times as long as glibc's on the
    development machine. Its trigonometric functions reduce even small arguments with 192-bit
    integer products; a cheaper reduction for arguments below about 2^20, such as Cody and Waite's
    subtraction of π/2 in three parts, is the first place to look if a benchmark shows the cost.
  - Note: 2026-12-25, five small programs took 5.1 times as long as in Python 3.12.3 by geometric
    mean, on the development machine with other programs running. ADR-0097 gives each one's time.
  - Note: 2026-12-26, PUC-Rio Lua 5.5.1 is on the development machine, though ADR-0097 says that it
    isn't. `cargo xtask record` finds it through `LUNITE_PUC_LUA`, or as `lua` on the `PATH`.
  - Note: 2026-12-26, the five programs took 10.8 times as long as their twins on PUC-Rio by
    geometric mean, with other programs running: `loop` 11.4 times, `fib` 15.1, `sieve` 16.7,
    `words` 4.5, and `objects` 11.3. An earlier run gave 10. The proposed budget is 1.25 times.
  - Note: 2026-12-26, `benches/compare.py` times the five programs in seven languages for the
    website, each as a whole process. Lunite took 10.6 times as long as PUC-Rio by geometric mean,
    5.2 times as long as Python 3.12.3 and Ruby 3.2.3, and 3.0 times as long as Perl 5.38.2.
    The table on `site/index.html` holds every time.
  - Note: 2026-12-28, for the website's benchmarks, `benches/lua/` got ten more programs, each with
    its twin and a version in each of four other languages, so it holds 15. `benches/compare.py`
    now repeats each run that other programs disturbed. Lunite took 7.4 times as long as PUC-Rio by
    geometric mean, 4.0 times as long as Python, 3.3 times as long as Ruby, and 2.8 times as long as
    Perl. The five older programs alone took 10.5 times as long as on PUC-Rio.
    `cargo bench -p lunite --bench embed` times Lunite inside a Rust program. No program makes loop
    collections its work yet, and of the functions of `math`, only `math.sqrt` is in one.
  - Note: 2026-12-29, `benches/compare.py` repeats each program 15 times instead of 5, because two
    runs of the script gave times up to 12% apart. The ratios above stayed the same. It also measures
    what a host pays in other languages, with the C programs of `benches/embed/`. Lunite's calls
    cost the most: 418 ns from the host to a script's function, against 34 ns in PUC-Rio and 47 ns in
    Python, and 436 ns from a script to a function of the host's, against 18 ns and 14 ns. A state
    costs 53 µs and 48 KB, against 22 µs and 24 KB in PUC-Rio.
  - Note (from M6.7): 2027-01-01, the interpreter is faster now, so the rate in the note from M3.22
    is out of date. The same loop of 80 million instructions takes 0.17 s on the development
    machine, about 473 million instructions a second, so the default limit of 1,000,000,000 is about
    2.1 s of one call there. A hook that never runs, as `debug.sethook(function() end, '', 1 << 62)`
    sets it, makes the general code run every instruction (ADR-0111: a quick loop beside the general
    code), so a benchmark can time both ways to run one.
  - Note (from M6.7): 2027-01-01, `benches/compare.py` timed the seven languages again for the
    website. Lunite took 2.4 times as long as PUC-Rio by geometric mean, 1.3 times as long as
    Python, 1.1 times as long as Ruby, and 0.9 times as long as Perl. These are whole processes,
    timed by the clock. M6.7's own table counts the processor cycles of a program's own code, and
    gives 2.34 times PUC-Rio's. A call from the host to a script's function takes 354 ns now, and
    one from a script to a function of the host's 246 ns. A state still costs 53 µs and 48 KB.
  - Note: 2027-01-01, the benchmark machine is the development machine: a laptop with an Intel Core
    i7-11800H (8 cores, 16 threads, turbo on, the `performance` governor) and 15 GB of memory, with
    Linux 7.2.15 and `perf` 7.3.9. Any other machine with Linux, PUC-Rio Lua, and `perf` can run
    the task too, but the numbers below hold for this one.
  - Note: 2027-01-01, `benches/lua/` holds 18 programs now. The new ones are `links`, whose objects
    only loop collections can free, `fog`, which spends its time in the functions of `math`, and
    `yields`, which passes numbers through coroutines. The website still compares languages by the
    15 older programs, because the new ones have no versions in the other languages.
  - Note: 2027-01-01, the first measurements on that machine, with little else running. In two runs
    of the task, Lunite took 2.64 and 2.70 times as long as PUC-Rio by geometric mean, and 1.95
    times the memory in both. The 15 older programs alone took 2.41 and 2.47 times as long, and the
    three new ones 4.2 times. The proposed budgets are 1.25 times for the time and for the memory,
    and 2 ms for the longest loop collection. The table holds the second run.

    | Program | Lunite | PUC-Rio | Times as long | Memory | Times as much | Counting | Collecting | Longest collection |
    | :- | -: | -: | -: | -: | -: | -: | -: | -: |
    | `closures` | 187 ms | 61 ms | 3.05 | 4.4 MB | 2.00 | 5.4% | 0.0% | 0.0 ms |
    | `compile` | 261 ms | 55 ms | 4.72 | 92.5 MB | 4.47 | 0.6% | 0.0% | 0.0 ms |
    | `errors` | 272 ms | 91 ms | 2.98 | 4.5 MB | 2.00 | 2.1% | 1.4% | 0.4 ms |
    | `fib` | 116 ms | 44 ms | 2.64 | 4.4 MB | 1.98 | 6.4% | 0.0% | 0.0 ms |
    | `files` | 380 ms | 106 ms | 3.60 | 4.4 MB | 1.93 | 5.7% | 0.3% | 0.3 ms |
    | `fog` | 224 ms | 52 ms | 4.35 | 4.4 MB | 1.71 | 3.5% | 0.0% | 0.0 ms |
    | `links` | 163 ms | 52 ms | 3.12 | 6.3 MB | 1.55 | 5.4% | 37.9% | 1.3 ms |
    | `logs` | 410 ms | 172 ms | 2.39 | 4.4 MB | 1.92 | 4.3% | 0.2% | 0.3 ms |
    | `loop` | 84 ms | 57 ms | 1.46 | 4.4 MB | 1.95 | 0.3% | 0.0% | 0.0 ms |
    | `matrix` | 44 ms | 22 ms | 1.98 | 5.0 MB | 1.96 | 7.9% | 0.0% | 0.0 ms |
    | `objects` | 630 ms | 165 ms | 3.82 | 4.4 MB | 1.98 | 10.0% | 6.5% | 0.7 ms |
    | `planets` | 152 ms | 75 ms | 2.03 | 4.6 MB | 1.91 | 4.7% | 0.0% | 0.0 ms |
    | `rows` | 445 ms | 153 ms | 2.91 | 43.2 MB | 1.80 | 3.1% | 0.3% | 0.5 ms |
    | `sieve` | 133 ms | 63 ms | 2.11 | 52.5 MB | 2.63 | 0.2% | 0.0% | 0.0 ms |
    | `sort` | 254 ms | 236 ms | 1.08 | 55.9 MB | 1.97 | 8.2% | 11.4% | 12.8 ms |
    | `trees` | 218 ms | 92 ms | 2.35 | 10.9 MB | 0.93 | 11.9% | 23.8% | 3.2 ms |
    | `words` | 217 ms | 96 ms | 2.27 | 4.7 MB | 1.98 | 4.1% | 0.0% | 0.0 ms |
    | `yields` | 532 ms | 97 ms | 5.50 | 4.5 MB | 2.02 | 4.9% | 2.9% | 0.4 ms |
    | All | | | 2.70 | | 1.95 | 4.9% | 4.7% | 12.8 ms |

  - Note: 2027-01-01, what the decision records asked this task to measure:
    - ADR-0003 and ADR-0018 (reference counting and the loop collector) ask for another look when
      counting and recording candidates take more than a third of the time. They take 5% on average,
      and 12.4% at most, in `trees`.
    - ADR-0030 (finite limits by default) asks whether a benchmark reaches a default limit. Only
      `compile` does, as the next note says. Counting instructions costs 3.5% of the processor
      cycles on average, and 9% at most, in `loop`. The agent measured it with a build whose quick
      loop doesn't count.
    - ADR-0043 (SipHash-1-3 for strings) asks for another look when hashing is among the costs that
      keep a budget out of reach. It takes 2.9% of the time at most, in `compile`.
    - ADR-0053 (coroutines in the one loop) asks the same of the exchange of fields on `resume` and
      `yield`. It takes 1.9% of `yields`.
    - Not measured on their own: ADR-0020 (a bound on probe steps), ADR-0034 (the check of a host's
      handle), ADR-0045 (joins of long constants), ADR-0058 (a state for each thread), and ADR-0086
      (strict checks, which M8 builds).
  - Note: 2027-01-01, `compile` stops at the default limit of 256 MB, though its process never holds
    more than 92.5 MB. It passes a text of 1.5 MB with 30,001 functions to `load` without a name, so
    the text itself is the chunk's name. The state counts the bytes of that name for each function,
    about 45 GB in all, although the functions share one copy (ADR-0073 kept the count when it made
    them share it). So `load` stops at the default limit for a text of 145 KB with 3,000 functions,
    unless the script gives it a name, and a file of 243 KB with 5,000 functions runs. The agent
    recommends counting the name once for each chunk. That needs a new decision record, because it
    changes what `collectgarbage("count")` gives.
  - Note: 2027-01-01, the name counts once for each chunk now, as the owner chose (ADR-0112: count a
    chunk's name once). The state counts 15 MB for the text of `compile`, so no benchmark reaches a
    default limit any more. 18 of the 22 stored collection logs in `tests/conformance/logs/`
    changed, because they hold the counted bytes.
  - Note: 2027-01-01, a state with every library, made with `Options::trusted()`, took 74 µs to
    create and free, and one with the default libraries 50 µs. The proposed budget is 100 µs. The
    agent timed them in a program outside the repository.
  - Note: 2027-01-01, the website compares Lunite with Monty, Rhai, and mlua now, three languages
    that run scripts inside Rust programs as it does, and no longer with the six others, the owner's
    choice (ADR-0113). `benches/compare.py` runs each one in a Rust program of `benches/hosts/`, on
    the machine above. By geometric mean over the 15 older programs, Lunite took 2.5 times as long
    as mlua, which runs Lua 5.5.1. Monty took 1.9 times as long as Lunite, and Rhai 4.3 times. A
    call from the host to a script's function took 329 ns in Lunite, 54 ns in mlua, 263 ns in Rhai,
    and 2,204 ns in Monty. A build with Lunite holds 9 crates, all its own. One with mlua holds 23,
    one with Rhai 25, and one with Monty 165. `cargo xtask bench` still measures against PUC-Rio, as
    M11.1's budgets do.
  - Depends: M3.21
  - Do:
    - Add benchmark scripts to `benches/lua/` for what its five programs don't measure, such as loop
      collections, which have a budget, and the functions of `math`, each with a Lua 5.5 twin in
      `benches/lua/reference/`. Build `cargo xtask bench`, as [`04-quality.md`](04-quality.md#xtask)
      describes.
    - Record the benchmark machine and the first measurements in a note on this task and in
      [`00-overview.md`](00-overview.md#budgets).
  - Accept:
    - The runner prints the median time and peak memory of each script on Lunite and on
      PUC-Rio, the share of time spent updating counts and recording candidates, and the longest
      loop collection, for ADR-0018's thresholds.
  - Verify: `cargo xtask bench`

- [x] **M6.9 — vm: a standard library that no script can change**
  - Note: 2026-12-25, a search of `tests/` found writes only to fields of `package`, which stay
    writable, and none to a library function. `crates/lunite/tests/hostile_sandbox.rs` replaces
    `string.upper`, `math.pi`, and `table.insert` to show that states share nothing.
  - Note: 2027-01-02, the library is more than the list under `Do`. A script can't change the
    metatables that make `list`, `tuple`, and `set` functions, or a file handle's metatable and
    methods. It also can't give the table of globals or `package.loaded` weak values, with which a
    loop collection could free a library.
    [`specs/stdlib.md`](specs/stdlib.md#a-library-that-no-script-changes-adr-0098) lists each write
    and its error.
  - Note: 2027-01-02, the host's own writes aren't checked. So a Rust function that stores with
    `Table::raw_set` into a table that a script passes to it changes the library if the script
    passes `string`. The docs of `raw_set` say so.
  - Note: 2027-01-02, the search above missed the tests in Rust that changed the library from a
    script. They now do it as the host, or with the `debug` library, which ADR-0098 leaves able to.
    `experiments/dense/library.lit` changed it too. It now keeps its names in a table of its own,
    and each translated program takes that table as its globals. Each of the 951 distinct answers
    that are saved in the dense forms ends as it did before.
  - Note: 2027-01-02, scripts run as fast as before. By geometric mean over the 18 programs of
    `benches/lua/`, the processor's cycles rose by 0.2%, and its instructions fell by 0.02%. A state
    with every library takes 82 µs to create and free, 3 µs more than before, and one with the
    default libraries 56 µs, 2 µs more. The agent measured both on the benchmark machine, with
    programs outside the repository.
  - Depends: M3.18
  - Do:
    - Build ADR-0098: refuse a write to a library's table, to the metatable of a type, and to a
      global that names the library, from an assignment, `rawset`, `setmetatable`, or a chunk of
      `load`. Let the host change them from Rust.
    - Change the test that states share nothing so that it uses the globals and tables a script may
      still write, and checks the new errors, as the behavior that the owner approved asks.
  - Accept:
    - Each of those writes raises an error that names the function or field, in a state with each
      library, and the library's function still runs afterward.
    - `package.path`, `package.preload`, `package.searchers`, and an entry of `package.loaded` can
      be set, but not the entry of a library, such as `package.loaded.string`.
    - One script crate can't change what another one's call of `string.upper` does.
  - Verify: `cargo test -p lunite -p lunite-vm -p lunite-stdlib --locked`

- [ ] **M6.10 — vm: a limit on output, and a host's check on a running script**
  - Note (from M5.9): `lunite test` takes the seed and the limits of `lunite run`, so give it
    `--output` and `--timeout` too. It holds only the end of what a test writes, whatever the limit.
  - Note: 2026-12-26, ADR-0100 counts every byte that leaves the state through a library, and lists
    the output sink, the error sink, and files. It names neither warnings, which go to a sink of
    their own, and which the VM also writes for an error in a finalizer, nor the message of an error
    that ends the script, which `lunite run` writes after the call. Ask the owner about both along
    with the default. The agent recommends counting warnings, and having `lunite run` cut a message
    past a fixed length.
  - Depends: M3.22, M6.4
  - Decide first: the default limit on output. The agent recommends 16 MB for each call from the
    host, the default source length: a host's log can hold it, and few scripts print more.
  - Do:
    - Add the output limit of ADR-0100 to `Limits`, counting what goes to the output and error sinks
      and to files, with an error that names its setting.
    - Add the closure that the VM calls while a script runs, to `lunite-vm` and `lunite`, and
      `--output` and `--timeout` to the command line, without starting a thread.
  - Accept:
    - A default state stops a script that prints in a loop at the first byte past the limit, and so
      does a script that writes to a file or to `io.stderr`. No `pcall` catches it.
    - A closure that breaks stops `while true do end`, and one that never breaks changes no output
      and no collection log.
    - `lunite run --timeout 1` ends an endless loop with an error that names the flag.
  - Verify: `cargo test -p lunite -p lunite-cli --locked`

- [ ] **M6.11 — cli: `lunite run` without files or a shell by default**
  - Note (from M5.9): a test gets the state that `test_command` in `crates/cli/src/args.rs` asks
    for, today `StateOptions::default()`, which grants everything. `project::synced` finds the crate
    for `run` and `test`, and `Project::find` picks the folder that Cargo starts in. Once that is
    settled, decide whether `lunite run examples/a.lit` finds its crate, which it doesn't today.
  - Note (from M5.8): `skills/lunite/SKILL.md` tells agents to pass `--sandbox`, and says what a
    script goes without. Change both here.
  - Note: 2026-12-25, with `--sandbox` as M3.23 built it, `require("util")` doesn't find `util.lit`
    beside the script, `io.read` and `os.exit` don't exist, and no flag adds them.
  - Depends: M5.5, M6.5, M6.6, M6.10
  - Decide first:
    - Whether `require` finds modules in the script's own folder without a flag. The agent
      recommends yes, for modules only, because otherwise most programs of two files need a flag.
    - Whether the standard streams and `os.exit` work without a flag. The agent recommends yes: they
      reach nothing that the command's user didn't connect.
    - Whether the same default holds for the interactive prompt, `-e`, a script on standard input,
      and `lunite test`. The agent recommends yes, so that there is one rule.
    - The name of the flag that grants everything. The agent recommends `--trust`.
    - In which folder Cargo starts when `lunite run` runs a script crate. Today it is the crate's
      folder, so the project's Cargo settings apply, and they can name a program for Cargo to run
      (ADR-0081, ADR-0082). The agent recommends Cargo's home folder, which M12.10 will also use for
      `lunite check`, because a run that grants nothing shouldn't start a program that the project
      names. With the flag that grants everything, Cargo would still start in the crate's folder.
      The cost is that settings such as a vendored source apply only with that flag. The change
      needs a new decision record.
  - Do:
    - Build ADR-0099, with `--read` and `--write`, each given any number of times, which
      `FileAccess` can't express today: it holds one folder.
    - Change the tests and documents that rely on full access to pass the flag they need.
  - Accept:
    - Without a flag, a script can't read a file outside its modules, write one, start a program, or
      read an environment variable, and each error names the flag that would allow it.
    - With `--read a --write b`, it reads files in both folders, writes only in `b`, and can't leave
      either through `..` or a symbolic link.
    - With the flag that grants everything, every script runs as it does today.
    - A script crate whose Cargo settings name a program runs it only as the owner settled above.
  - Verify: `cargo test -p lunite-cli --locked`

- [ ] **M6.12 — ci: fuzz with new seeds every night**
  - Note: 2026-12-25, CI fuzzes each target for 60 s from seed 0 on every change, so it makes nearly
    the same inputs each time.
  - Depends: M3.6
  - Decide first: whether the public log of a failing run shows its seed, with which anyone can
    repeat a crash before it is fixed. The agent recommends yes until the first release, since
    nobody depends on Lunite yet, and asking again in M10.5.
  - Do:
    - Add a workflow that runs once a night and by hand, and fuzzes each target that
      `cargo xtask fuzz --list` prints for longer than CI does, from a seed drawn for that run.
    - Describe it in [`04-quality.md`](04-quality.md#continuous-integration). The Fuzz job of each
      pull request stays as it is, so that a pull request fails only for its own change.
  - Accept:
    - Two runs use different seeds, and the seed of a failing run makes its input again.
  - Verify: start the workflow by hand twice, and read both logs

**Exit criteria (M6):** A person times the five programs of M6.7 before and after, and runs a
hostile script with `lunite run`: it reads no file, starts no program, and ends at a limit.

---

## M7 — Write Lunite in fewer tokens than Python

**Goal:** A coding agent that has only the `lunite` binary learns the language from a reference of
at most 1,500 tokens, and finishes a task in fewer tokens than it would in Python (ADR-0093: a
language for AI coding agents; ADR-0094: the dense syntax; ADR-0095: how a model learns it).

The milestone was added on 2026-12-25, when the owner accepted those records and approved this plan.
It replaces four tasks of M8 that were never started: two on compound assignment, which M7.1 and
M7.2 build now, and two on classes, which M7.1 and M7.3 replace. Notes that finished tasks left for
those four are under these now.

On 2026-12-26 the owner approved a new order, in three parts:

- M6.1, M6.2, and M6.3, which test the syntax on real models before the parser changes, moved to the
  start of M6.
- M7.1 to M7.5, which build the syntax, come after M6 and before M8, so that type annotations and
  the strict checks are built once, in the new syntax.
- M7.6 to M7.10 wait for M8.6, the last task of M8, so that the reference, the errors, and the
  tools are written once, and M7.10 tests the whole language.

- [ ] **M7.1 — syntax: the lexer and parser of the dense syntax**
  - Note (from M1.9): `generate_program` in `crates/testkit/src/program.rs` writes the programs
    that the `lexer` and `parser` fuzz targets start from, and
    `accepts_every_generated_program_of_every_statement_and_expression` in
    `crates/syntax/tests/parser.rs` checks that each one parses.
  - Depends: M6.3
  - Do:
    - Build the lexer, the parser's events, the lossless tree, and the recovery after errors in
      `lunite-syntax`, beside today's parser, with today's limits on size, depth, and memory.
    - Generate programs in the new syntax, for the property tests and the fuzz targets.
  - Accept:
    - Every program of M6.3 and every generated one parses, and its tree gives back its text.
    - One million runs of the `parser` target crash nothing.
  - Verify: `cargo test -p lunite-syntax --locked`;
    `cargo xtask fuzz parser --seed 1 --runs 1000000`

- [ ] **M7.2 — compiler: the dense syntax**
  - Note (from M2.1): a new opcode takes the next byte from 93 on
    ([`specs/bytecode.md`](specs/bytecode.md#opcodes-still-to-come)).
  - Note: 2026-12-26, some of M6.3's programs may use a type, which M7.3 builds, or a function of
    the denser library, which M7.4 builds. The first result under `Accept` covers the programs that
    need neither. Each of the others runs in the task that builds the last thing it needs.
  - Note (from M6.1): [`specs/dense.md`](specs/dense.md#what-this-asks-of-the-vm-and-the-library)
    lists what the syntax needs from the VM besides the instruction for `.`: one that takes a value
    apart, a `try` whose body can return or leave a loop, and an error for a field that a value
    lacks.
  - Note (from M6.3): the answers in `experiments/tasks/results/` that pass are programs to test
    with: 329 in the forms `dense` and `compact`. Of those, 73 call `sum`, `min`, or `max` as a
    method, as the test had them. ADR-0106 made the three functions, so convert these calls first.
  - Depends: M7.1
  - Do:
    - Compile it: a body's last expression as its result, defaults for parameters, maps, `??`, `?.`,
      values taken apart, `match`, comprehensions, and compound assignment.
    - Add the instruction with which `.` calls either a function that a table holds or a method.
  - Accept:
    - The programs of M6.3 print through the compiler what they print through the translator.
    - `t[f()] += g()` calls `f` once and `g` once, in that order.
  - Verify: `cargo test -p lunite-compiler -p lunite-vm --locked`

- [ ] **M7.3 — vm: types with a fixed field layout**
  - Note (from M2.1): 2026-11-30, the owner's choice: the opcodes for making an instance and for
    reaching a field by its slot come with the task that builds them, from byte 93 on.
  - Note (from M7.2): run the programs of M6.3 that this task makes possible, and check that they
    print what they print through the translator.
  - Note (from M6.3): 2026-12-27, for an instance `v`, `2 + v` is an error, because an operator
    asks only the type on its left (ADR-0106, and [`specs/dense.md`](specs/dense.md#types)). Today's
    VM asks either side, and still does so for a table with a metatable.
  - Note (from M6.3): the most common mistake of the test was a type used like a class of Python,
    in 56 failed tries. So an `__init__`, and a field that the type's first line doesn't name, each
    get an error whose hint says where fields go (ADR-0106).
  - Depends: M7.2
  - Do:
    - Build `type`, its instances, its methods, and its metamethods, as M6.3 settled them.
  - Accept:
    - Creating and dropping 100,000 instances returns the heap to its size before.
  - Verify: `cargo test -p lunite -p lunite-vm --locked`

- [ ] **M7.4 — stdlib: a library that does more in each call**
  - Note (from M7.2): run the programs of M6.3 that this task makes possible, and check that they
    print what they print through the translator.
  - Note (from M6.1): [`specs/dense.md`](specs/dense.md#the-denser-library) gives each function's
    arguments, result, errors, and work. ADR-0106 keeps maps that hold their order, so every table
    gets a new layout, which needs a decision record and new charges in
    [`specs/memory.md`](specs/memory.md). Ask the owner whether that is a task of its own.
  - Note (from M6.3): 2026-12-27, ADR-0106 makes `sum`, `min`, and `max` functions in place of
    methods, and gives `sort` an error for a function with too many parameters. The test's answers
    hold that mistake 28 times.
  - Note (from M6.1): `lunite-json` holds every number as an `f64`, so it needs a value for
    integers before `json.parse` can keep those above 2^53. The functions of `table` read a table's
    length with `#`, so check each of them if `#` counts a map's keys.
  - Depends: M6.9, M7.2
  - Do:
    - Build the functions that M6.3 settled: `sum`, `tally`, `sort` by a key, slices, `enum`, and
      JSON, each counting its work against the instruction limit.
  - Accept:
    - Each function's result matches its entry in `docs/specs/stdlib.md`, and an endless input stops
      at the limit.
  - Verify: `cargo test -p lunite-stdlib --locked`

- [ ] **M7.5 — workspace: convert every script, and remove the old syntax**
  - Note: 2026-12-25, a search of the Rust files found at least 1,500 pieces of Lunite code in 81 of
    them, about 3,200 lines, most of them in tests. `tests/` holds 37 scripts, and
    `crates/cli/pages/` a page for each diagnostic code and the primer.
  - Note (from M5.7): the primer shows the error of `n += 1`, and says that there is no `class`.
  - Note: 2026-12-26, the first step below doesn't name every place that holds code in today's
    syntax. It leaves out the 29 programs in `fuzz/corpus/`, the script crate in
    `xtask/webtest/fixture/`, and the files that `lunite new` writes, from
    `crates/cli/src/create.rs`. It also leaves out the code that the command itself runs, in
    `crates/cli/src/prompt.rs` and `crates/cli/src/run.rs`, hints that show code, such as those in
    `crates/syntax/src/python_name.rs`, and the examples in `docs/specs/`. Convert these too, and
    search for others before deleting today's parser. Two of the fuzz programs don't parse, so the
    converter can't read them; rewrite those by hand. The six chunks in `fuzz/corpus/chunk/` are
    compiled from the programs in `fuzz/corpus/compiler/`, so make them again.
  - Note: 2026-12-26, `site/index.html` holds six scripts in today's syntax, which
    `crates/cli/tests/site.rs` runs, and `site/site.js` colors that syntax's keywords. Convert both.
  - Note: 2026-12-28, `site/index.html` now holds one script and three web apps, which are the files
    in `crates/lunite/examples/web/`. `crates/cli/tests/site.rs` and
    `crates/lunite/benches/embed.rs` hold a few lines of today's syntax too, and `benches/lua/` has
    15 programs to convert.
  - Note: 2026-12-29, `xtask/webtest/reader.js` holds a small app in today's syntax too.
  - Note: 2027-01-01, `crates/lunite/benches/embed.rs` is gone. `benches/hosts/lunite/main.rs`,
    which is outside the workspace, holds those lines now.
  - Note (from M5.8): `skills/lunite/` holds today's syntax too, in its examples and its tables of
    habits. `crates/cli/tests/skill.rs` runs them, so it fails until they are converted.
  - Note (from M6.1): ADR-0106 keeps the maps of [`specs/dense.md`](specs/dense.md#maps), so a
    table's length, order, type name, and text change too. The conformance scripts compare these
    with what PUC-Rio's Lua prints, so the list under `Accept` of what may change needs the owner's
    agreement again.
  - Note (from M6.3): 2026-12-27, by ADR-0106, `setmetatable` reads a metatable once.
    `tests/extensions/gc/finalizers.lit` takes `__gc` out of one that is in use, so its output
    changes, and the same list must name it.
  - Depends: M5.9, M7.3, M7.4
  - Do:
    - Write a converter from today's lossless tree to the new syntax, and run it on the scripts in
      `tests/` and `benches/lua/`, the code inside the Rust tests, and the pages in the binary. Then
      delete today's parser, the converter, `experiments/dense/`, and `experiments/programs/today/`.
    - Make `docs/specs/language.md` describe the new syntax, and delete `docs/specs/dense.md`.
  - Accept:
    - Every converted script prints what it printed before. No recorded output changes except the
      text of a syntax error, a line number, or a `{` that `%q` or `!r` now writes with the escape
      that M6.3 settled, each read by a person.
  - Verify: `cargo test --workspace --locked`

- [ ] **M7.6 — cli: the short reference, `lunite api`, and `lunite outline`**
  - Note (from M5.8): once `lunite api` exists, `skills/lunite/references/library.md` may not be
    needed. Shorten the skill to what an agent needs before it reads the reference (ADR-0105).
  - Note: 2026-12-26, this task now waits for M8.6, the owner's choice, so that the reference covers
    type annotations and the strict checks from the start.
  - Note (from M6.1): start from `experiments/reference.md`, which M6.3 tests on real models.
  - Note (from M6.3): 2026-12-27, the limit is 4,200 bytes (ADR-0106). The page that the test used
    takes 4,149 of them. It still calls `sum`, `min`, and `max` methods, so change that line.
  - Depends: M7.5, M8.6
  - Do:
    - Rewrite the primer as the reference of ADR-0095, and build `api` and `outline`, which
      [`specs/cli.md`](specs/cli.md#commands) lists.
    - Rewrite `crates/cli/tests/primer.rs` to match, and remove the table of Lua's habits from
      [`specs/lint.md`](specs/lint.md#library-positions), which only that test reads (ADR-0096).
  - Accept:
    - The primer is within the limit in bytes that M6.3 set for 1,500 tokens, and each of its
      examples runs.
    - `lunite api list.sort` prints one signature and one example, and a host can print the same for
      a function of its own `Api` (M3.3).
  - Verify: `cargo test -p lunite-cli --locked`

- [ ] **M7.7 — cli: errors that say what to write, `--fix`, and `AGENTS.md`**
  - Note (from M5.8): settle whether the `AGENTS.md` names the skill in `skills/lunite/`, and add
    `--fix` to the skill's steps.
  - Note: 2026-12-26, this task now waits for M8.6, the owner's choice, so that it covers the errors
    of the strict checks too.
  - Note (from M6.3): 2026-12-27, a [table of
    mistakes](../experiments/tasks/README.md#what-went-wrong-in-the-dense-forms) counts what models
    wrote from habit, and `experiments/tasks/results/` holds every answer.
  - Depends: M7.5, M8.6
  - Do:
    - Give each syntax error, and each construct of another language that M6.3 saw models write,
      the form to write instead. Apply the certain fixes with `--fix`.
    - Have `lunite new` and `init` write an `AGENTS.md` that names the commands of M7.6.
  - Accept:
    - Each mistake that M6.3 recorded gets an error that names its correction, or is accepted.
  - Verify: `cargo test -p lunite-cli -p lunite-syntax --locked`

- [ ] **M7.8 — cli: `lunite mcp`, three tools for agents without a shell**
  - Note: added on 2026-12-25, the owner's choice (ADR-0104: three tools over the Model Context
    Protocol, MCP).
  - Note: 2026-12-25, the newest revision of the protocol was 2026-07-28. A server must answer
    `server/discover` and, when it has tools, `tools/list` and `tools/call`. Each request carries
    its protocol version in `_meta`, and there is no `initialize`. A message is one line, with no
    line break inside it, and only messages may go to standard output. A tool that fails gives a
    result with `isError`, which the model sees, and not a protocol error.
  - Note (from M8.4): 2026-12-26, M8.4 now comes first and reports every wrong name of a chunk in
    one run. The `check` tool reports the same errors, so test it here.
  - Depends: M6.11, M7.6, M7.7
  - Decide first:
    - Which revisions of the protocol the server speaks. The agent recommends the newest one when
      the task starts, and also those with `initialize`, if clients that people use still send it.
    - The server's default limits on output and time. The agent recommends 32 KB of output for each
      call, because a model reads all of it, and 10 s. Memory and instructions keep the limits of
      `Limits::default()`.
  - Do:
    - Read the protocol's specification again, because it changes.
    - Give `lunite-json` a reader of messages of one line each, which stops at a size limit, and the
      JSON-RPC layer that [`specs/json.md`](specs/json.md#message-framing) describes. Fuzz both with
      a target of their own.
    - Build `lunite mcp` with the tools `run`, `check`, and `docs`, as
      [`specs/cli.md`](specs/cli.md#lunite-mcp-adr-0104) describes, with the folder and limit flags
      of `lunite run`.
    - Test the built binary with hostile messages: an endless line, bytes that aren't UTF-8, deep
      nesting, an unknown method or tool, arguments of the wrong type, and a script that tries to
      write to the protocol's stream, to exit, or to run without end.
  - Accept:
    - `run` gives the text that `lunite run` writes for the same script, apart from the script's
      name, and `docs` gives the text of `primer` and of `api`.
    - `check` gives every error that `lunite run` finds before it starts a script, and runs nothing.
    - Without a flag, a script reads no file, and no argument of a tool grants one.
    - After each hostile message or script, the server answers the next call correctly.
    - The answer to `tools/list` is at most 2,000 bytes, so three tools cost a session little.
    - Two clients that people use call each tool.
  - Verify: `cargo test -p lunite-cli -p lunite-json --locked`; and a person connects two clients

- [ ] **M7.9 — lunite: a Lunite parser written in Lunite, as a test program**
  - Note: added on 2026-12-25, the owner's choice, after asking whether Lunite should compile
    itself. The agent advised against that, because every script would load more slowly, and a
    compiler that needs a built copy of itself is hard to audit. The `lunite` binary keeps its Rust
    parser, and no crate uses this program outside tests.
  - Note (from M3.22): a test build runs about 2.7 million instructions a second, so choose how many
    generated programs the test reads with that in mind.
  - Note: 2026-12-26, this task now waits for M8.6, the owner's choice, so that the parser reads
    type annotations from the start.
  - Note (from M6.7): 2027-01-01, the interpreter is faster now, so the rate in the note from M3.22
    is out of date: a test build runs a plain loop at about 50 million instructions a second on the
    development machine.
  - Note (from M6.8): 2027-01-01, `cargo xtask bench` runs each script of `benches/lua/` beside its
    twin, and stops when the twin is missing. To time a program without one, the task needs a second
    kind of benchmark, in `xtask/src/bench.rs`.
  - Depends: M7.5, M8.6
  - Do:
    - Write a lexer and a parser of the dense syntax in Lunite, in `tests/programs/parser/`, as
      several modules, the way an agent would write a real project. Add a test in
      `crates/lunite/tests/` that runs it on source text and compares its answers with
      `lunite-syntax`'s.
    - Record each place where the language, its library, or an error message got in the way. Fix a
      bug in its own task, and bring a change to the language to the owner.
    - Have `cargo xtask bench` time it, if M6.8 has built the command. It has no Lua 5.5 twin, so it
      is compared with earlier builds of Lunite only.
    - Describe the program in [`04-quality.md`](04-quality.md#test-layers).
  - Accept:
    - It accepts and refuses the same sources as `lunite-syntax`: every script in `tests/`, its own
      modules, generated programs, and a broken source for each `P` code. For each one it refuses,
      the first error is on the same line.
    - It reads each of its own modules in a state with the default limits.
    - A note on this task gives its size in bytes, its time on its own modules, and what got in the
      way.
  - Verify: `cargo test -p lunite --locked`

- [ ] **M7.10 — experiment: repeat the test with the finished binary**
  - Note: 2026-12-26, this task no longer needs Lunite to win before its box is ticked, the owner's
    choice, because a loss would have held up the release for good. Goal 12 of
    [`00-overview.md`](00-overview.md#goals), fewer tokens than in Python, stays as it is.
  - Note (from M6.3): 2026-12-27, the first test is what this one is compared with. A session cost
    a median of 1.77 times Python's price in the dense syntax, and no model cost less in it than in
    Python. A median above 1.77 reopens ADR-0106.
  - Note (from M6.3): `experiments/tasks/tasks.py` runs the dense forms through the translator,
    which M7.5 deletes, so make it run the finished binary. The tasks and every answer are public,
    so a model that came out after December 2026 may have seen them in its training.
  - Note (from M6.3): 2026-12-29, the website shows how often the models were right in seven
    languages, and what the tasks cost them. Put this task's results in those graphs and in each
    text that quotes them, as [The website](04-quality.md#the-website) says. The striped bars of the
    planned syntax then go, because it is Lunite's syntax by then.
  - Note (from M6.3): 2027-01-01, those graphs compare four languages now: Lunite, Monty, Rhai, and
    mlua, whose results are those of Lua 5.5. `tasks.py` runs Monty and Rhai in the programs of
    `benches/hosts/`, which the test's page says how to build.
  - Depends: M7.6, M7.7, M7.8, M7.9
  - Decide first: which models run it, and the most it may cost.
  - Do:
    - Give the models of M6.3, and one that wasn't in it, the binary alone, and repeat the tasks
      in `experiments/tasks/`, counted and recorded as in M6.3.
    - Have one model do the same tasks through `lunite mcp` with no shell, and record its tokens
      beside those of the same model with a shell (ADR-0104).
  - Accept:
    - A note on this task gives, for each model, the tokens for each finished task and how many
      tasks it finished, in Lunite and in Python, with the reference counted as M6.3 settled.
    - The owner decides from those numbers whether the release goes ahead. If something must change
      first, each change becomes a task that M10.1 depends on before this box is ticked.
  - Verify: the owner reads the results

**Exit criteria (M7):** A person gives an agent only the `lunite` binary and a task it hasn't seen,
and it finishes the task in fewer tokens than the same agent in Python.

---

## M8 — Write Lunite: type annotations and the strict checks

**Goal:** Scripts can use type annotations, and every script gets the strict checks, as
[`specs/language.md`](specs/language.md) defines.

On 2026-12-25 the owner approved M7, which replaces four tasks of this milestone, on compound
assignment and classes. The five tasks left build on the syntax that M7.1 to M7.5 bring. The same
day, the owner added M8.4, which reports every wrong name in one run (ADR-0103). Since 2026-12-26,
M7.6 to M7.10 wait for this milestone, the owner's choice.

- [ ] **M8.1 — vm: grow strings and lists in place when only one place holds them**
  - Note: added on 2026-11-24, when the owner asked for five improvements to draft (ADR-0032). It
    is listed where it is to be done, after the task that compiles `+=`.
  - Note: 2026-12-25, M7.2 compiles `+=` now, so this task depends on it.
  - Note: 2026-11-24, the owner accepted ADR-0032 (strings and lists grown in place).
  - Note (from M6.4): 2026-12-26, an operator will count work units for the bytes it copies, so a
    string grown in place should count only the bytes it appends.
  - Note (from M6.4): 2026-12-27, `+` on strings counts a unit for each 64 bytes of its result
    (ADR-0107), so a loop that appends one byte at a time stops near 357,000 bytes under the default
    limit until this task is done.
  - Depends: M2.13, M7.2
  - Do:
    - Build the rule of ADR-0032 in the VM, and add a benchmark to `benches/lua/`, with its Lua 5.5
      twin, that builds a string from many parts with `s += part`.
  - Accept:
    - The bytes the VM copies to build a string from n parts grow linearly with n, counted for
      n = 10,000 and n = 100,000.
    - A string or list that another variable also holds is copied, and both variables keep their
      values.
  - Verify: `cargo test -p lunite-vm --locked`

- [ ] **M8.2 — syntax: type annotations**
  - Note (from M1.3): `SyntaxTree::build` requires each `Token` event to name one lexed token
    exactly, by kind and span, so splitting `>>` into two `>` needs `build` to accept a token named
    in parts, and the spec to say how its trivia divides.
  - Note (from M1.2): The lexer takes the longest token, so `list<list<T>>` ends with one `>>`
    token, and `>>=` is one token too. The parser of type arguments splits them.
  - Note: 2026-12-25, M6.1 settles how an annotation is written in the dense syntax, and M7.5
    puts the grammar in the language spec, so this task depends on M7.5 now.
  - Note (from M6.1): the grammar is in [`specs/dense.md`](specs/dense.md#type-annotations). It
    keeps `:` before a function's result, writes `list<T>` and `map<K, V>` in place of `{T}` and
    `{[K]: V}`, and drops the `?` after a parameter's name, because a default marks an optional one.
  - Depends: M7.5
  - Do:
    - Parse the annotation grammar of [`specs/language.md`](specs/language.md#type-annotations-adr-0006),
      have the compiler drop annotations and record JIT hints, and add the erasure property test.
  - Accept:
    - Generated typed programs compile to the same bytecode with and without their annotations,
      apart from hints.
  - Verify: `cargo test -p lunite-syntax -p lunite-compiler --locked`

- [ ] **M8.3 — compiler: undeclared-variable errors in every chunk**
  - Note: 2026-12-22, the owner's choice (ADR-0086): Lunite is strict only, so this task builds no
    `--!strict` directive and no host option, and its title no longer names strict mode.
  - Note: 2026-12-22, of the 37 scripts in `tests/`, four read an undeclared name: `base.lit` (`x`),
    `debug.lit` (`gfun`), `errors.lit` (`undefined` and `undefinedfunction`), and `io.lit` (`x`),
    all in `tests/conformance/`. The chunks inside the Rust tests weren't counted.
  - Note: `generate_program` in `crates/testkit/src/program.rs` reads the names `a`, `b`, and `c`
    without declaring them, so the compiler will refuse most of its programs, and the fuzz targets
    that compile and run them would test little until it declares them.
  - Note: 2026-11-24, the owner accepted ADR-0035 (the host's API described once): the host's
    globals are the names its installed `Api` defines, which settles how a host lists them.
  - Note (from M3.3): The names an `Api` defines are its items' names, as `Api::items` gives
    them, except a userdata type's, which sets no global. `Lua::install` keeps no record of the `Api`s
    a state installed, so this task needs the state to keep their names.
  - Note: 2026-12-22, the owner's choice (ADR-0088): a name counts as declared when the chunk's
    environment holds it as the chunk is compiled. `Lua::install` sets its names as globals, so the
    state no longer needs to keep them for this task. `crates/vm/src/vm/hints.rs` already follows
    `__index` from table to table, with a bound for a cycle.
  - Note: 2026-12-22, the owner's choice (ADR-0089): `global *` declares only the names that its
    function and the functions nested in it assign, and `global <const> *` declares none.
  - Note: 2026-12-22, the owner's choice (ADR-0090): an `__index` function in a chunk's environment
    declares no name, and the compiler never calls it.
  - Note: a case in `crates/compiler/tests/errors.rs` compiles `global _ENV` and then `print(1)`,
    and expects the error about `_ENV`. PUC-Rio reports `print` as undeclared there, so this task
    may change what that test expects, which the owner agrees to first.
  - Note: 2026-12-21, the owner's choice (ADR-0083): the error for one of Python's names also gives
    the hint of M5.2, so this task depends on it.
  - Note (from M5.2): `PythonName::from_name` in `lunite-syntax` finds the name, and
    `PythonName::hint` gives its hint. It has no fix yet: this task adds the one for `True`,
    `False`, and `None`.
  - Note (from M5.7): `crates/cli/pages/primer.md` says that a name that nothing defines is `nil`,
    and that reading it raises no error, with `while True do` as the example, whose test this task
    makes fail.
  - Note: 2026-12-25, this task depends on M7.5 now, so the names it declares in the
    scripts and in the Rust tests are written once, in the dense syntax. The examples here are in
    today's syntax.
  - Note: 2026-12-26, [`specs/diagnostics.md`](specs/diagnostics.md#codes) keeps the letter `C` for
    undeclared variables and `<const>` rules, but no task adds a `C` code. With `--format json`,
    each of the compiler's own errors is an `error`, with no code and no place, and only a
    `diagnostic`, which has both, can hold the fix that this task adds. Before starting, ask the
    owner whether this task gives every error of the compiler a code, a place, and a page for
    `lunite explain`. The agent recommends it.
  - Depends: M5.2, M7.5
  - Do:
    - Build undeclared-variable errors for every chunk, as
      [`specs/language.md`](specs/language.md#undeclared-variable-errors) describes, recording
      PUC-Rio's message there, and add the first scripts of `tests/extensions/strict/`.
    - Declare the names that the scripts in `tests/`, the chunks in the Rust tests, and the programs
      of `generate_program` read.
    - Give the error for a name in M5.2's table its hint, with a fix for `True`, `False`, and
      `None`.
  - Accept:
    - The example in the spec gives its error, with or without a first line of `--!strict`, from
      `lunite run`, `load`, `require`, and `Lua::load`.
    - A chunk reads, with no declaration, a global set by an installed `Api`, by
      `lua.globals().set`, and by an earlier chunk, a name in the environment of `load` and of
      `Chunk::env`, and, at the interactive prompt, a name that an earlier line assigned.
    - A script that reads a global that its own `require` sets gives the error, and runs once it
      declares the name.
    - Under `global *`, a function reads a global that another function assigns, a name that nothing
      assigns gives the error, and so does every undeclared name under `global <const> *`.
    - In an environment whose `__index` is a function, reading a name gives the error and doesn't
      call the function, and once the chunk declares the name, the read calls it.
    - `while True do` gives the error with a hint and a fix that writes `true`, and `len(xs)` gives
      it with the hint `#x`.
  - Verify: `cargo test -p lunite --test conformance --locked`

- [ ] **M8.4 — compiler: every wrong name in one run**
  - Note: 2026-12-25, the owner's choice (ADR-0103). A script with three wrong names needs three
    runs today to find them all, and `lunite run` shows one of a file's three syntax errors, where
    `lunite parse` shows all three.
  - Note: 2026-12-26, with `--format json`, an error in a module that `require` loads has `null` for
    its file, line, and column, as [`specs/diagnostics.md`](specs/diagnostics.md#the-json-format)
    says. The traceback gives the file and line of a runtime error there, but only the message gives
    those of a syntax error and, from M8.3 on, of an undeclared name. Before starting, ask the owner
    whether this task fills in the three fields. The agent recommends it, so that an error in a
    module has a place wherever the same error in the main script has one.
  - Depends: M6.9, M8.3
  - Do:
    - Report every undeclared name of a chunk, and every syntax error of one that doesn't parse, up
      to a fixed number, from `lunite run` and `Lua::load`, in both formats. `load` still returns
      the first one's message.
    - Report a call of a library function that doesn't exist, written with the library's name, with
      the closest name as its hint.
  - Accept:
    - A script that calls `lenght(xs)` and `string.upcase("a")` gives both errors in one run, each
      with its hint, and prints nothing.
    - `if string.upcase { … }` compiles, and so does a call through a local named `string`.
  - Verify: `cargo test -p lunite-compiler -p lunite-cli --locked`

- [ ] **M8.5 — vm: arity enforcement**
  - Note: 2026-12-22, the owner's choice (ADR-0086): every function is checked, so the prototype
    needs no `strict_arity` field. This task now depends on M8.2 too, which parses the `?` that
    marks an optional parameter: without it, a function could take an optional argument only through
    `...`.
  - Note: 2026-12-22, in 18 of the 37 scripts in `tests/`, the functions on 68 lines get a wrong
    count. A script's own call does it on three: line 98 of `debug.lit`, through `__call`, line 14
    of `table.lit`, and line 19 of `utf8.lit`, in `tests/conformance/`. The VM, a library, or a hook
    does it on the rest, and on two it passes too few: `__close` gets no error value when its block
    ends without one, on line 94 of `metamethods.lit`, and `string.gsub` passes two captures to a
    function of three, on line 84 of `patterns.lit`.
  - Note: 2026-12-22, the owner's choice (ADR-0087): a call that the VM, a library, or the host
    makes drops its extra arguments, so only those five lines need a change.
  - Note: `Kind` in `crates/vm/src/vm.rs` says who made a call, except in two cases. `TFORCALL`
    calls its iterator with `Kind::Lua`, as a script's call does, and a tail call keeps the kind of
    the frame it replaces, though the script wrote it.
  - Note (from M2.1): 2026-11-30, the owner's choice: this task adds the `ARITY` opcode, from byte
    93 on, and the prototype's `optional_params`, which M2.1 left out while ADR-0008 was proposed.
    The spec's sketch also had a `strict_arity` field, which would say the same thing as an `ARITY`
    instruction at the start of the code, so this task keeps one of the two.
  - Note (from M5.7): `crates/cli/pages/primer.md` says that a missing argument is `nil` and an
    extra one is dropped, and gives a parameter a default with `n = 10 if n is nil else n`. One of
    its examples calls such a function with no argument, so its test fails once the check exists.
  - Note: 2026-12-25, in the dense syntax a parameter with a default, as in `fn f(a, b = 1)`, is
    optional too (ADR-0094).
  - Depends: M8.2, M8.3
  - Do:
    - Emit and run `ARITY` checks for every function, with optional parameters, as
      [`specs/language.md`](specs/language.md#arity-enforcement) describes, and add their scripts to
      `tests/extensions/strict/`.
    - Drop the extra arguments of the calls that no script wrote (ADR-0087).
    - Change the lines in `tests/` that the check refuses.
  - Accept:
    - The example in the spec gives its error, and so does a missing argument in a call from a
      script, a metamethod, a library function, and the host.
    - An extra argument raises the error in a script's call, tail calls included, and is dropped in
      a call by a metamethod, a generic `for`, `pcall`, `string.gsub`, and the host.
    - Every conformance and extension script passes.
  - Verify: `cargo test -p lunite --test conformance --locked`

- [ ] **M8.6 — fuzz: the extensions in the generator**
  - Note: 2026-12-03, the user's choice: M3.6 builds the `interpreter` target, which M2.21 was to
    build before it was split, so this task depends on M3.6 too.
  - Note: 2026-12-25, M7.3 builds types with methods in place of classes, so this task depends on
    it.
  - Depends: M3.6, M7.3, M8.4, M8.5
  - Do:
    - Extend the program generator with every extension, and run the existing targets on it.
  - Accept:
    - One million runs of the `parser` and `interpreter` targets on extension programs crash
      nothing.
  - Verify: `cargo xtask fuzz interpreter --seed 1 --runs 1000000`

**Exit criteria (M8):** A person writes a small program using each extension, runs it, and checks
its output against the spec.

---

## M9 — Give each script crate only what its host approves

**Goal:** A script crate reaches files, the shell, or the environment only when its `Cargo.toml`
says so and the program that uses it agrees.

The milestone was added on 2026-12-25, the owner's choice (ADR-0101). It comes before the first
release, because it adds a key to the `Cargo.toml` of a script crate, and changes what a crate
published without that key may do.

- [ ] **M9.1 — package: the permissions that a script crate declares**
  - Depends: M4.5, M6.9, M6.11
  - Decide first:
    - The permissions and their names. The agent recommends the four things M6.11 withholds: reading
      files, writing files, starting programs, and reading the environment.
    - How the VM enforces them. The agent recommends giving a crate without a permission a library
      in which the function always refuses, and also checking the crate that makes each call,
      because a check of the caller alone fails when a crate is handed a function.
    - What happens with a crate that declares nothing but calls such a function: the agent
      recommends an error that names the missing permission.
  - Do:
    - Record the answers in a new decision record, and describe them in
      [`specs/package.md`](specs/package.md#the-manifest-cargotoml) and
      [`specs/sandbox.md`](specs/sandbox.md#modules).
    - Read the permissions from `[package.metadata.lunite]` into the module graph and the crate's
      generated `src/scripts.rs`, with an `M` code for a name that doesn't exist.
  - Accept:
    - `ModuleGraph` gives each crate's permissions, the same from `cargo metadata` and from the
      crate's Rust side.
    - The `metadata` fuzz target covers the new key.
  - Verify: `cargo test -p lunite-package -p lunite-cli --locked`

- [ ] **M9.2 — lunite: approve and enforce a script crate's permissions**
  - Depends: M9.1
  - Do:
    - Let a host approve permissions for each crate when it installs a `ModuleGraph`, and let
      `lunite run` approve them on the command line. Enforce them as M9.1 settled.
    - Add hostile tests: a crate that is handed another crate's function, that calls through
      `pcall`, a coroutine, a metamethod, or `load`, and that changes the table of another crate's
      module.
  - Accept:
    - A crate that declares nothing opens no file in a state that is granted files, in any of those
      ways.
    - A crate gets no permission that its host didn't approve, and the error names the crate and the
      permission.
  - Verify: `cargo test -p lunite -p lunite-cli --locked`

**Exit criteria (M9):** A person runs a script that depends on a crate without permissions, makes
the crate try to read a file, and sees it refused.

---

## M10 — First release on crates.io

**Goal:** Lunite's crates are on crates.io with documentation, and a user can follow a guide to
embed Lunite, write its whole language, and run scripts and script crates with the `lunite` command.

On 2026-12-22 the owner asked for a first release once the interpreter works, before all of the
tools are built, and moved this milestone here from the end of the roadmap, after M8 completes the
language (ADR-0091). Since 2026-12-25 it also follows M6 and M9, and on 2026-12-26 the owner added
M10.2, a security review. The release runs scripts interpreted on all six platforms. The type
checker, the linter, the formatter, the security scanner, the language server, the debugger, and the
JIT come after it, and reach users in later releases, which follow the same steps
([`05-release.md`](05-release.md#making-a-release)).

- [ ] **M10.1 — docs: the release document**
  - Note: 2026-12-22, the first release comes before the JIT, the owner's choice (ADR-0091), so this
    task depends on the last tasks of M4, M5, and M8, and no longer on M18.6 and M19.5.
  - Note: 2026-12-25, the release holds the dense syntax, so this task depends on M7.10 too.
  - Note (from M3.26): the checklist's run on an Android device is the only run of the
    `aarch64-linux-android` tests, which CI builds without running (ADR-0077), so it uses
    `cargo xtask test --target aarch64-linux-android` on an AArch64 device.
  - Note: 2026-12-02, the owner's choice (ADR-0052): `docs/05-release.md` exists, with the
    versioning, the one-time setup, how to make a release with `make release`, and the release
    workflow, which publishes in the order of the crates' dependencies. This task adds the build
    profiles and the release checklist.
  - Note: 2026-12-25, the release holds the faster interpreter, the safe defaults, and the
    permissions of script crates, so this task depends on the last tasks of M6 and M9 too.
  - Note: 2027-01-01, the faster interpreter is what M6.7 built and M6.8 measured. Specialized
    instructions come after the release, with the JIT (ADR-0114).
  - Note: 2026-12-26, M10.2 reviews the security of the first release only, and no task repeats that
    review. Before starting, ask the owner whether the checklist asks for one before each later
    release, of what changed since the last. The agent recommends it.
  - Depends: M4.7, M5.6, M5.7, M5.9, M6.8, M6.11, M6.12, M7.10, M8.1, M8.6, M9.2
  - Do:
    - Write `docs/05-release.md`: build profiles, versioning, the publishing order of the crates,
      and the release checklist, which includes running the Android and iOS tests on a device
      (ADR-0028).
  - Accept:
    - The checklist names every step from tagging to publishing, in order.
  - Verify: read the rendered document

- [ ] **M10.2 — workspace: a security review before the first release**
  - Note: added on 2026-12-26, the owner's choice. It comes before M10.3, because a fix can change
    the public API that M10.3 reviews.
  - Depends: M10.1
  - Do:
    - The owner runs `/security-sweep`, the instructions for a coding agent in
      `.claude/skills/security-sweep/`, on the whole repository. Only a person can start it. It
      proves each finding locally and reports it to the owner alone.
    - Fix each finding that the owner approves. Give each fix a commit of its own, and a test that
      fails without it.
  - Accept:
    - Each finding is fixed, or the owner has decided what happens with it. The owner chooses where
      a finding that stays open is recorded, and it isn't this file, which anyone can read.
  - Verify: the owner reads the report of the sweep; `cargo test --workspace --locked`

- [ ] **M10.3 — lunite: API review, READMEs, and docs.rs settings**
  - Note (from M4.6): `lunite new` and `init` write the version of this repository's
    `lunite-package` as the dependency of the crate they make, so they need that version on
    crates.io. After the release, run `lunite new` and `lunite run` with no patch.
  - Note: 2026-12-22, the first release comes before the tools and the JIT (ADR-0091), so eight of
    the 19 crates will hold no code in it: `lunite-jit`, `lunite-analysis`, `lunite-types`,
    `lunite-lint`, `lunite-fmt`, `lunite-sast`, `lunite-lsp`, and `lunite-dap`. The release workflow
    leaves out each crate that sets `publish = false`.
  - Note (from M0.1): No crate sets `version` yet, so Cargo gives each one 0.0.0 and won't publish
    it. Once the crates have versions, `lunite-testkit`, `lunite-fuzz`, `lunite-webtest`,
    and `xtask`, which the crate map keeps off crates.io, each need `publish = false`.
  - Note: 2026-12-02, the owner's choice (ADR-0052): every crate has version 0.1.0, a
    `description`, and the workspace's `repository`; the four test tools set `publish = false`;
    and a dry run of `cargo publish --workspace --locked` packaged and built the 19 crates that the
    crate map marks for crates.io. The READMEs, license files, keywords, categories, and docs.rs settings
    remain, with the review of every public item.
  - Depends: M10.1, M10.2
  - Decide first: whether the first release publishes the eight crates that hold no code. Publishing
    them keeps their names, but crates.io's policy forbids a package that only reserves a name
    (ADR-0081).
  - Do:
    - Review every public item of every published crate by hand, give each crate a README, and set
      its docs.rs metadata.
    - Describe only what the release holds. The `description` in `crates/lunite/Cargo.toml` names a
      JIT compiler today, which M17 builds after the release.
  - Accept:
    - No README or `description` of a published crate names a part that the release doesn't hold as
      if it did.
    - `cargo publish --dry-run` succeeds for every crate, in publishing order.
  - Verify: `cargo publish --dry-run -p <crate>` for each crate in order

- [ ] **M10.4 — docs: user guide**
  - Note: 2026-12-22, the first release comes before the tools and the JIT (ADR-0091), so the guide
    covers the commands that exist by then, and each later task that adds a command or a part of the
    embedding API adds it to the guide.
  - Note: 2026-12-21, M5.7 writes a one-page primer on how Lunite differs from Lua and from Python,
    so the guide links to it instead of repeating it.
  - Note: 2026-12-21, the packages the guide covers are script crates (ADR-0081): making one,
    publishing it on crates.io, adding it to a host with `cargo add`, and running it with
    `lunite run`.
  - Note: 2026-11-25, the guide also covers packages: making one, adding dependencies, and running
    a package in a host (ADR-0038, ADR-0039, both proposed; M4).
  - Depends: M10.3
  - Decide first: whether a feature list starts with this release. The **Feature list** in
    `.claude/rules/roadmap-and-docs.md` is "none" only until the first release.
  - Do:
    - Write a guide to embedding Lunite on each platform, to its language and how it differs from
      Lua 5.5, and to the `lunite` command, with examples that run as doc tests or conformance
      scripts.
    - Add the guide to the update map in [`../CONTRIBUTING.md`](../CONTRIBUTING.md#documentation),
      for each change that adds a command or a part of the embedding API.
  - Accept:
    - Every example in the guide runs.
  - Verify: `cargo test --workspace --locked`

- [ ] **M10.5 — ci: release checks**
  - Note: 2026-12-02, the owner's choice (ADR-0052): `.github/workflows/release.yml` publishes
    the crates on each tag `v<version>` with the owner's token, kept in the `crates-io`
    environment, where this task planned dry runs without a token. `cargo publish --workspace`
    packages and builds every crate before it uploads any, which is the dry run planned here.
    This task adds the checks of M10.1's checklist that can run in CI to that workflow.
  - Note (from M6.12): ask the owner again whether the public log of the nightly fuzz run may show a
    failing seed, now that others depend on Lunite.
  - Depends: M10.3
  - Do:
    - Add a workflow that runs the dry runs on each tag, pinned by commit hash, without a token.
  - Accept:
    - A test tag runs every dry run.
  - Verify: push a test tag and observe the workflow; the owner publishes with their own token

**Exit criteria (M10):** The owner publishes the crates, and a new user embeds Lunite by
following the guide, on any of the six platforms.

---

## M11 — Keep the interpreter within checked budgets

**Goal:** A build whose interpreter exceeds an agreed budget fails.

The milestone was added on 2026-12-22, when the owner moved the JIT to the end of the roadmap and
chose to keep three of its tasks, which need no JIT, right after the first release (ADR-0091). It
sits before the tools, because the language server's budget check (M15.6) builds on M11.1. On
2026-12-25 the owner moved the other two, M6.8 and M17.3, to M6, ahead of the dense syntax
(ADR-0097), so this milestone holds M11.1 alone. M17.3 went on to M17 on 2027-01-01 (ADR-0114).

- [ ] **M11.1 — xtask: budget checks**
  - Note: 2026-12-22, moved from M17 to M11, after the first release, the owner's choice (ADR-0091).
    It comes before the JIT now, so it no longer depends on M17.8 and checks the interpreter's
    budgets. M15.6 adds the language server's, M17.9 the baseline JIT's, and M19.5 the optimizing
    JIT's.
  - Note (from M6.8): 2027-01-01, the longest loop collection of two benchmarks is above the
    proposed 2 ms: 11 to 15 ms in `sort`, which keeps 200,000 records in a list, and 3 to 4 ms in
    `trees`. A collection walks each record that has lost a reference since the last one, and all
    that they reach, so its time grows with what the program keeps. Either the budget is higher, or
    the collector works in steps, which the [backlog](#backlog-each-needs-a-trigger-or-a-decision)
    holds.
  - Note (from M6.8): 2027-01-01, two runs of `cargo xtask bench` on the benchmark machine, with
    little else running, gave mean times 2% apart, and single programs up to 8% apart. A check needs
    at least that much room above a budget.
  - Note (from M6.8): 2027-01-01, `files` writes a file to the disk. In a run while other programs
    kept the disk busy, it took 6.9 s in Lunite instead of 0.38 s, and 0.25 s in PUC-Rio instead of
    0.11 s. A likely cause is that Lunite writes in twice as many calls: when its buffer of 4,096
    bytes is full, it writes what the buffer holds, and then the next bytes in a call of their own,
    to a page that the system may be saving (`Stream::buffer` in `crates/stdlib/src/stream.rs`).
  - Depends: M6.8
  - Decide first: the owner agrees the budgets in [`00-overview.md`](00-overview.md#budgets).
  - Do:
    - Make `cargo xtask bench --check` fail when an agreed budget for the interpreter is exceeded:
      its run time, its peak memory, its longest loop collection, or the time to create a state. Add
      the check to CI on the benchmark machine.
  - Accept:
    - A deliberately slowed build fails the check.
  - Verify: `cargo xtask bench --check`

**Exit criteria (M11):** A person runs the benchmarks on the benchmark machine, and sees the
interpreter's budgets met.

---

## M12 — Type-check scripts before they run

**Goal:** `lunite check` reports type errors in annotated Lunite code, using inline annotations and
declarations for the standard library.

On 2026-12-25 the owner dropped a task that was never started, on types read from LuaCATS comments
(ADR-0096: drop the tools for Lua's comments and positions).

- [ ] **M12.1 — analysis: names, scopes, and symbols**
  - Depends: M8.2
  - Do:
    - Build name resolution and symbols on the lossless tree, as
      [`specs/analysis.md`](specs/analysis.md#names-and-scopes) describes.
  - Accept:
    - On generated programs, every name resolves as the compiler resolves it.
  - Verify: `cargo test -p lunite-analysis --locked`

- [ ] **M12.2 — analysis: control flow and data flow**
  - Depends: M12.1
  - Do:
    - Build control flow graphs, reaching definitions, and liveness.
  - Accept:
    - Unit tests give the expected graph for each statement kind, including `goto` and `break`.
  - Verify: `cargo test -p lunite-analysis --locked`

- [ ] **M12.3 — analysis: projects, modules, and the settings file**
  - Note: 2026-12-21, the owner accepted ADR-0082 (the generated file of modules, the tool settings,
    and how `lunite` runs Cargo), which answers the `Decide first` line.
  - Note: 2026-12-21, the owner chose crates managed by Cargo (ADR-0081), so `Lunite.toml` names no
    package. Under ADR-0082, it keeps the `[lints]` and `[tools]` tables alone, this task reads it
    with `lunite-toml`, and the module graph comes from `cargo metadata` (M4.5), which M4.6 runs;
    it was "analysis: projects, modules, and the manifest".
  - Note: 2026-12-19, the owner accepted ADR-0038 (packages and modules).
  - Note: 2026-11-25, ADR-0038 (packages and modules, proposed) moves the settings of
    `.lunite.lua` into the `[lints]` and `[tools]` tables of the package manifest,
    `Lunite.toml`, a TOML file as the owner chose, and links a package's files through its
    module graph. This task now reads the manifest through `lunite-package` and depends on
    M4.3; it was "analysis: projects, modules, and `.lunite.lua`".
  - Depends: M4.6, M12.2
  - Decide first: the owner accepts ADR-0082 (the generated file of modules, the tool settings, and
    how `lunite` runs Cargo).
  - Do:
    - Read the `[lints]` and `[tools]` tables of `Lunite.toml` as
      [`specs/diagnostics.md`](specs/diagnostics.md#configuration-lints-and-tools-in-lunitetoml)
      describes, and link files through `require` as
      [`specs/analysis.md`](specs/analysis.md#modules) describes.
  - Accept:
    - A `Lunite.toml` with an unknown key in `[tools]`, or with a `[package]` table, gives its `M`
      diagnostic with its span.
    - In a workspace of two script crates, `require` resolves each module's value across the crates,
      and a private module of the other crate gives its diagnostic.
  - Verify: `cargo test -p lunite-analysis --locked`

- [ ] **M12.4 — types: representation and subtyping**
  - Depends: M12.1
  - Do:
    - Build the types of [`specs/types.md`](specs/types.md#types), with `list<T>`, `tuple<A, B>`,
      and `set<T>` (ADR-0025), and the subtype relation.
  - Accept:
    - Subtyping is reflexive and transitive on generated types, and recursive types terminate.
  - Verify: `cargo test -p lunite-types --locked`

- [ ] **M12.5 — types: inference, narrowing, and checking**
  - Depends: M12.2, M12.4
  - Do:
    - Build checking as [`specs/types.md`](specs/types.md#checking) describes, and register the
      first `T` codes in the diagnostics spec.
  - Accept:
    - Each `T` code has a file that triggers it and a near miss that doesn't.
  - Verify: `cargo test -p lunite-types --locked`

- [ ] **M12.6 — types: declaration files and the standard library**
  - Depends: M12.5
  - Do:
    - Settle the declaration syntax in [`specs/types.md`](specs/types.md#declarations), and write
      declarations for every Lua 5.5 library function.
  - Accept:
    - With `check-all` on, the conformance scripts give no `T` diagnostics beyond their marked
      lines.
  - Verify: `cargo test -p lunite-types --locked`

- [ ] **M12.7 — types: declarations from a host's API**
  - Note: added on 2026-11-24 with M3.3 (ADR-0035).
  - Note (from M3.3): 2026-12-04, the owner's choice: the doc comments and parameter names of a
    userdata type's methods and fields are this task's to add, so that its declarations can show
    them; M3.3 keeps only the type's name and doc comment.
  - Note (from M3.3): `Api::items` gives each item's name, doc comment, and `ItemKind`, and a
    function's `Signature` its parameters' names and the `Types` of its parameters and results.
    `Display` of a `Type` writes it as a type annotation, but `Types::rest`, the type of any number
    of values that `Variadic` takes or gives, has no syntax yet in a result type, which M12.6's
    declaration syntax settles. A userdata type's members and their types would come from
    `UserDataMethods`, whose arguments' types every `FromLuaMulti` type already gives.
  - Depends: M3.3, M12.6
  - Do:
    - Build `api.declarations()`, which writes an installed `Api` as a declaration file in the
      syntax of [`specs/types.md`](specs/types.md#declarations).
  - Accept:
    - `lunite check` reports a wrong argument type in a script that calls a host function
      declared this way, and the language server completes the host's names.
  - Verify: `cargo test -p lunite -p lunite-types --locked`

- [ ] **M12.8 — types: classes and strict arity**
  - Note: 2026-12-25, M7.3 builds types with methods in place of classes, so this task
    checks those, with the inheritance that M6.3 settles, if any.
  - Note (from M6.3): 2026-12-27, there is no inheritance: ADR-0106 keeps the types of
    [`specs/dense.md`](specs/dense.md#types) as they are.
  - Depends: M7.3, M8.5, M12.5
  - Note: 2026-12-22, the owner's choice (ADR-0086): Lunite is strict only, so argument counts are
    checked in every checked file. A function that takes fewer arguments than a library passes it is
    right, because the extra ones are dropped (ADR-0087).
  - Do:
    - Check class fields, methods, and inheritance, and argument counts.
  - Accept:
    - Reading an undeclared field of an instance and a wrong argument count each give their `T`
      diagnostic.
  - Verify: `cargo test -p lunite-types --locked`

- [x] **M12.9 — json: values, parser, and writer**
  - Note: 2026-12-21, M4.5 reads the JSON of `cargo metadata` with this crate (ADR-0081), so this
    task is done before M4.5. It keeps its place in M12.
  - Note: built on 2026-12-24 in `crates/json/src/`, as
    [`specs/json.md`](specs/json.md#parser-and-writer) describes, with no dependencies but
    `lunite-testkit` for its tests. `Limits::default()` is 64 MB and `MAX_DEPTH`, 128 levels, which
    `Limits::depth` can only lower.
  - Note: the parser refuses three things that RFC 8259's grammar allows and leaves the meaning of
    open: an object with the same key twice, as the spec says, half of a surrogate pair, and a
    number too large for an `f64`. The writer gives `null` for an infinity or NaN, which no
    document gives, as JavaScript's `JSON.stringify` does.
  - Note: `crates/json/tests/grammar.rs` compares the parser with a second reading of the RFC's
    grammar on 355,082 short documents. The number of valid ones among them is the one that
    Python 3's `json` module gives.
  - Note: Rust's `parse` misreads an exponent of 655,360 or more, so it reads 1 followed by a
    million zeros and `e-1000000` as an infinity instead of 1. The JSON parser rewrites such
    numbers first. The script lexer (`crates/syntax/src/lexer/numeral.rs`) and `lunite-toml` hand
    their numbers to `parse` as they are, so they still misread them.
  - Note: `generate_json`, in `lunite-testkit`, writes valid documents for the property tests and
    the `json` fuzz target, which joins CI's Fuzz job. 5,433,000 runs from seed 0 took 60 s in a
    debug build on an Intel Core i7-11800H, and none failed.
  - Depends: M0.2
  - Do:
    - Build [`specs/json.md`](specs/json.md) without message framing, plus the `json` fuzz target.
  - Accept:
    - Every valid and invalid test document is accepted or rejected as RFC 8259 says.
  - Verify: `cargo test -p lunite-json --locked`

- [ ] **M12.10 — cli: `lunite check`**
  - Note (from M4.6): start Cargo with `Start::Home` from `crates/cli/src/project/cargo.rs`, and
    remove the `expect(dead_code)` on it. `Project::find` starts it in the project's folder, so it
    needs a parameter for that. `write_scripts` compares `src/scripts.rs` with its text, for the `M`
    diagnostic of a stale file, and `project/manifest.rs` makes the diagnostic of a `ManifestError`.
  - Note (from M1.10): The text format of `crates/cli/src/text.rs` shows no labels, notes, or fixes,
    because no `P` diagnostic has a label or a note. If the type checker's diagnostics have them,
    the text format needs them too, in the code and in
    [`specs/diagnostics.md`](specs/diagnostics.md#the-text-format).
  - Note: 2026-12-21, M5.1 shows notes in the text format, and M5.5 writes diagnostics as JSON
    Lines, so this task reuses both and adds labels and fixes to the text if it needs them.
  - Note (from M5.5): `json::diagnostic` in `crates/cli/src/json.rs` writes a diagnostic's object.
    It has no field for labels, because no `P` diagnostic has one, so this task adds the field, with
    each label's place, if the type checker's diagnostics have them.
  - Note: 2026-12-25, the `check` tool of `lunite mcp` (M7.8) then gives what this command prints
    (ADR-0104).
  - Depends: M5.5, M12.6, M12.9
  - Do:
    - Build `lunite check` with text and JSON Lines output, and the diagnostic registry test of
      [`specs/diagnostics.md`](specs/diagnostics.md#tests).
  - Accept:
    - The exit status follows [`specs/cli.md`](specs/cli.md#exit-status), and JSON output parses.
  - Verify: `cargo test -p lunite-cli --locked`

- [ ] **M12.11 — fuzz: analysis and type checker targets**
  - Depends: M8.6, M12.6
  - Do:
    - Add the `analysis` and `types` targets.
  - Accept:
    - One million runs of each from seed 0 crash nothing.
  - Verify: `cargo xtask fuzz types --seed 0 --runs 1000000`

**Exit criteria (M12):** A person annotates a real script, sees `lunite check` find a planted type
error, and sees no diagnostics on unannotated files.

---

## M13 — Lint and format scripts

**Goal:** `lunite lint` finds likely bugs, slow code, and reference loops, and `lunite fmt`
formats files without changing what they do.

On 2026-12-25 the owner dropped a task that was never started, on rules for Lua's positions, which
count from 1 (ADR-0096).

- [ ] **M13.1 — lint: the rule engine, configuration, and suppression**
  - Depends: M12.3, M12.5
  - Do:
    - Build rule registration, severities from the manifest's `[lints]` table, and suppression
      comments, as [`specs/diagnostics.md`](specs/diagnostics.md#suppression-comments) describes.
  - Accept:
    - Each comment form suppresses exactly the codes and lines it names.
  - Verify: `cargo test -p lunite-lint --locked`

- [ ] **M13.2 — lint: correctness, porting, and memory rules**
  - Note: 2026-11-24, the owner's choice (ADR-0023): the porting rules join this task, to catch
    Lua habits that Python's operators and 0-based indexes turn into bugs.
  - Depends: M13.1
  - Do:
    - Build the correctness, porting, and memory rules of [`specs/lint.md`](specs/lint.md#rules),
      registering each code.
  - Accept:
    - Each rule has a triggering file and a near miss, `Class.__index = Class` is reported, and so
      are `x ^ 2`, `for i = 1, #t do`, and a counter closure that assigns an outer local without
      `nonlocal`.
  - Verify: `cargo test -p lunite-lint --locked`

- [ ] **M13.3 — lint: performance and style rules**
  - Depends: M13.1
  - Do:
    - Build the performance and style rules, with fixes where they are certain.
  - Accept:
    - Every offered fix leaves the bytecode unchanged apart from the fixed construct.
  - Verify: `cargo test -p lunite-lint --locked`

- [ ] **M13.4 — fmt: layout and comments**
  - Note: 2026-12-25, the formatter prints the one form of the dense syntax, without optional spaces
    if M6.3 shows that models handle it as reliably (ADR-0094), so this task depends on M7.5.
  - Note (from M6.3): 2026-12-27, the test didn't show that, so the formatter writes the optional
    spaces (ADR-0106).
  - Depends: M1.7, M7.5
  - Do:
    - Build the document layout and the printer of [`specs/fmt.md`](specs/fmt.md#layout).
  - Accept:
    - The meaning, idempotence, and comment property tests pass.
    - `[[1], [2]]` written as a list comes out as `[ [1], [2] ]`, and f-string text is unchanged.
  - Verify: `cargo test -p lunite-fmt --locked`

- [ ] **M13.5 — fmt: options and the check mode**
  - Depends: M12.3, M13.4
  - Do:
    - Read the options of [`specs/fmt.md`](specs/fmt.md#options), and report `F` diagnostics.
  - Accept:
    - Every expected-output case passes with each option at its limits.
  - Verify: `cargo test -p lunite-fmt --locked`

- [ ] **M13.6 — cli: `lunite lint` and `lunite fmt`**
  - Depends: M13.2, M13.3, M13.5
  - Do:
    - Build both commands, with `--fix` and `--check`.
  - Accept:
    - `lunite fmt --check` exits with 1 on an unformatted file and 0 after `lunite fmt`.
  - Verify: `cargo test -p lunite-cli --locked`

- [ ] **M13.7 — ci: lint and format the repository's Lunite scripts**
  - Note: On 2026-11-25 the owner asked for the references to `.claude/rules/lua.md`, which M0.1
    removed, to go, so this task adds the two commands to the checks in `04-quality.md` and
    `CLAUDE.md` instead.
  - Depends: M0.6, M13.6
  - Do:
    - Format the Lunite scripts in `tests/` and `benches/`, excluding the Lua 5.5 twins in
      `reference/` folders in the `[tools]` table of a `Lunite.toml` at the repository's root,
      run both commands on them in CI, and add both to the
      [automated checks](04-quality.md#automated-checks) and to "Definition of done" in
      [`../CLAUDE.md`](../CLAUDE.md).
  - Accept:
    - CI fails on a pull request that adds an unformatted script.
  - Verify: `lunite fmt --check tests benches`; `lunite lint tests benches`

**Exit criteria (M13):** A person runs both commands on a real project, and its formatted code
still passes its tests.

---

## M14 — Find security problems in Lua code

**Goal:** `lunite sast` follows untrusted data to dangerous functions across a project and
reports each flow, in text or as SARIF for code scanning.

- [ ] **M14.1 — sast: sources, sinks, and sanitizers**
  - Depends: M12.3, M12.5
  - Do:
    - Build the built-in lists of [`specs/sast.md`](specs/sast.md#sources-sinks-and-sanitizers) and
      the `[tools.sast]` settings in the manifest.
  - Accept:
    - A host-declared source and sink are honored like built-in ones.
  - Verify: `cargo test -p lunite-sast --locked`

- [ ] **M14.2 — sast: taint analysis across functions and files**
  - Depends: M14.1
  - Do:
    - Follow taint through assignments, calls, returns, table fields, and string operations.
  - Accept:
    - A flow through five functions in three files is reported with its whole path, and recursion
      terminates.
  - Verify: `cargo test -p lunite-sast --locked`

- [ ] **M14.3 — sast: the security rules**
  - Depends: M14.2
  - Do:
    - Build each rule of [`specs/sast.md`](specs/sast.md#rules), registering each code.
  - Accept:
    - Each rule reports its flow and stays quiet through a sanitizer.
  - Verify: `cargo test -p lunite-sast --locked`

- [ ] **M14.4 — sast: SARIF output**
  - Depends: M12.9, M14.3
  - Do:
    - Write SARIF 2.1.0 logs with rules, results, and code flows.
  - Accept:
    - The log has every field SARIF 2.1.0 requires, and GitHub accepts it in a test upload to a
      scratch repository.
  - Verify: `cargo test -p lunite-sast --locked`; upload a log with
    `github/codeql-action/upload-sarif` and observe the results under **Security**

- [ ] **M14.5 — fuzz: the SAST target**
  - Depends: M12.11, M14.3
  - Do:
    - Add the `sast` target.
  - Accept:
    - One million runs from seed 0 crash nothing.
  - Verify: `cargo xtask fuzz sast --seed 0 --runs 1000000`

- [ ] **M14.6 — cli: `lunite sast`**
  - Depends: M14.4
  - Do:
    - Build the command, with `--format sarif`.
  - Accept:
    - The exit status follows the CLI spec, and the SARIF output matches the library's.
  - Verify: `cargo test -p lunite-cli --locked`

**Exit criteria (M14):** A person runs `lunite sast` on a script with a planted command injection
and sees the flow reported, in the terminal and in GitHub's code scanning.

---

## M15 — Edit with auto complete and live diagnostics

**Goal:** An editor with an LSP client gets type-aware completion, diagnostics as you type, hover,
navigation, rename, and formatting from `lunite lsp`.

- [ ] **M15.1 — json: message framing and JSON-RPC**
  - Note (from M12.9): `lunite_json::parse` refuses a document past `Limits::len`, but only once the
    caller holds it, so framing checks the header's length against the limit before it reads the
    body.
  - Note: 2026-12-25, M7.8 comes first and builds the JSON-RPC layer, for messages of one line
    each (ADR-0104), so this task adds the `Content-Length` header to it.
  - Depends: M7.8, M12.9
  - Do:
    - Build the `Content-Length` framing, on the JSON-RPC layer of M7.8, as in
      [`specs/json.md`](specs/json.md#message-framing).
  - Accept:
    - A header that lies about its length is rejected without reading past the limit.
  - Verify: `cargo test -p lunite-json --locked`

- [ ] **M15.2 — lsp: lifecycle, documents, and diagnostics**
  - Depends: M13.2, M14.3, M15.1
  - Do:
    - Build initialization, shutdown, document sync with incremental edits, and published
      diagnostics.
  - Accept:
    - An end-to-end test opens a file, edits it, and receives the right diagnostics after each edit.
  - Verify: `cargo test -p lunite-lsp --locked`

- [ ] **M15.3 — lsp: completion**
  - Depends: M15.2
  - Do:
    - Build completion as [`specs/lsp.md`](specs/lsp.md#features) describes, on unparsed code too.
  - Accept:
    - After `p.` where `p` is an instance, the items are exactly its fields and methods.
  - Verify: `cargo test -p lunite-lsp --locked`

- [ ] **M15.4 — lsp: hover, signature help, navigation, and symbols**
  - Depends: M15.2
  - Do:
    - Build hover, signature help, definition, references, and document symbols.
  - Accept:
    - Each request gives the expected result on the end-to-end test project.
  - Verify: `cargo test -p lunite-lsp --locked`

- [ ] **M15.5 — lsp: rename, formatting, and code actions**
  - Depends: M13.5, M15.4
  - Do:
    - Build rename across files, formatting, and code actions from diagnostic fixes.
  - Accept:
    - Rename changes exactly the references that find-references returns.
  - Verify: `cargo test -p lunite-lsp --locked`

- [ ] **M15.6 — lsp: the completion budget**
  - Depends: M11.1, M15.3
  - Do:
    - Make the completion benchmark a check that fails over the agreed budget.
  - Accept:
    - The check passes on the benchmark machine, and fails on a deliberately slowed build.
  - Verify: `cargo xtask bench --check`

- [ ] **M15.7 — cli: `lunite lsp` and editor setup**
  - Depends: M15.5
  - Do:
    - Build the command, and a guide in `docs/` to configuring Neovim, Helix, Emacs, and Zed.
  - Accept:
    - A person follows the guide in one editor and gets completion and diagnostics.
  - Verify: `cargo test -p lunite-cli --locked`; follow the guide in Neovim and observe
    completion after `p.`

**Exit criteria (M15):** A person edits a real project in an editor and gets completion and
diagnostics without noticeable delay.

---

## M16 — Debug scripts from an editor

**Goal:** An editor with a DAP client sets breakpoints, steps, and inspects variables in scripts
launched by `lunite dap` or running inside a host.

- [ ] **M16.1 — vm: the debugger interface**
  - Note: 2026-12-22, the owner's choice: the JIT comes after the debugger (ADR-0091), so this task
    no longer depends on M17.7, which now checks that breakpoints stop with the JIT on.
  - Note (from M3.19): the hooks exist for each thread, as `debug.sethook` sets them, with a
    hook's function run as a plain call that can't yield, and no hook inside a hook of the same
    thread (ADR-0072). `NativeCall::stack_levels`, `level_info`, `local`, and `set_local` read and
    change a stack's levels, locals, and temporaries. No host sets a hook in Rust yet.
  - Depends: M3.19
  - Do:
    - Build breakpoints, stepping, pausing, and frame inspection on the VM's hooks, as
      [`specs/vm.md`](specs/vm.md#debug-hooks) describes.
  - Accept:
    - A breakpoint stops before the line's first instruction every time it runs.
  - Verify: `cargo test -p lunite-vm --locked`

- [ ] **M16.2 — dap: lifecycle, launch, and breakpoints**
  - Depends: M15.1, M16.1
  - Do:
    - Build the protocol's lifecycle, `launch`, and every breakpoint kind of
      [`specs/dap.md`](specs/dap.md#features).
  - Accept:
    - An end-to-end test launches a script, stops at a conditional breakpoint, and continues.
  - Verify: `cargo test -p lunite-dap --locked`

- [ ] **M16.3 — dap: stack, variables, and evaluation**
  - Note (from M2.15): A stop on an error can show `lunite::RuntimeError`'s `location` and
    `hint`, which the VM works out only for an error that leaves the script (ADR-0056).
  - Note (from M6.5): when an error leaves a function that a native function called, such as the
    comparator of `table.sort`, the function that raised it is no longer among the stack's levels
    when `xpcall`'s message handler runs. PUC-Rio shows it. A stop on such an error needs that
    level.
  - Depends: M16.2
  - Do:
    - Build stack traces, scopes, variables with expansion, `evaluate`, `setVariable`, and stopping
      on errors.
    - Show objects by the IDs `tostring` prints (ADR-0019).
  - Accept:
    - Variables shown for a frame are exactly the locals and upvalues in scope.
  - Verify: `cargo test -p lunite-dap --locked`

- [ ] **M16.4 — lunite: a debug server inside a host**
  - Depends: M16.3
  - Do:
    - Let a host serve the protocol over a loopback TCP port, off by default.
  - Accept:
    - An editor attaches to a running host, stops at a breakpoint, and the host resumes afterward.
  - Verify: `cargo test -p lunite --locked`

- [ ] **M16.5 — cli: `lunite dap` and editor setup**
  - Depends: M16.3
  - Do:
    - Build the command, and add debugging to the editor guide.
  - Accept:
    - A person follows the guide and debugs a script in one editor.
  - Verify: `cargo test -p lunite-cli --locked`; follow the guide in Neovim and step through a
    script

**Exit criteria (M16):** A person debugs a script inside a small host program from an editor.

---

## M17 — Run hot code as x86-64 machine code

**Goal:** Hot functions run as machine code from the baseline JIT, every script prints the same
output with the JIT on or forced, and the baseline JIT's agreed budget is checked.

On 2026-12-22 the owner moved the JIT to the end of the roadmap, because it is optional: this
milestone, M18, and M19 now come after the first release (M10) and the tools (ADR-0091: release once
the language is complete, then build the analysis tools, and the JIT last). M6.8, M17.3, and M11.1,
which measure and speed up the interpreter, moved to M11. On 2026-12-25 M6.8 and M17.3 moved on to
M6 (ADR-0097), and the owner decided that the JIT stays off in a state whose host doesn't trust its
scripts (ADR-0102). On 2027-01-01 the owner moved M17.3 back here, because the interpreter had
reached its target without it (ADR-0114: build specialized instructions only with the JIT).

- [ ] **M17.1 — jit: the x86-64 encoder**
  - Depends: M0.1
  - Do:
    - Build `jit::asm`, as [`specs/jit.md`](specs/jit.md#the-encoders) describes.
  - Accept:
    - Each instruction form encodes to the bytes the Intel manual gives, with tests citing the page.
  - Verify: `cargo test -p lunite-jit --locked`

- [ ] **M17.2 — jit: executable memory**
  - Note: 2026-12-25, the owner decides on both records with the interpreter's speed measured
    (ADR-0102).
  - Note: 2027-01-01, the owner decides from the measurements of M6.8 (ADR-0114), so this task
    depends on M6.8. It no longer waits for specialized instructions, which are M17.3 now.
  - Depends: M6.8, M17.1
  - Decide first: the owner accepts ADR-0012 (a method JIT) and ADR-0013 (`unsafe` only in the
    JIT's memory and entry modules).
  - Do:
    - Build `jit::memory`, with the crate's own `[lints]` table, as ADR-0013 describes.
  - Accept:
    - A test that reads `/proc/self/maps` while code exists finds no mapping with both `w` and `x`.
  - Verify: `cargo test -p lunite-jit --locked`

- [ ] **M17.3 — vm: specialize instructions in place**
  - Note: 2027-01-01, moved from M6, where its number was 6.9, to M17, after the decision on the
    JIT, the owner's choice (ADR-0114). M6.7 reached the speed that the owner wanted without it.
  - Note: 2027-01-01, the most that this task could save, from the samples that `cargo xtask bench`
    takes of its 18 benchmarks. If the search for a table's field took no time, they would take 4.2%
    less, by geometric mean. If arithmetic and tests took none, they would take 4.0% less, and with
    both 8.3%, but 38% in `planets`. A specialized form still does a part of that work.
  - Note: 2027-01-01, M17.5's templates read the specialized opcodes as their record of types, as
    [`specs/jit.md`](specs/jit.md#baseline-tier) describes.
  - Note: 2026-12-25, moved from M11 to M6, ahead of the dense syntax, the owner's choice
    (ADR-0097).
  - Note: 2026-12-22, moved from M17 to M11, after the first release, the owner's choice (ADR-0091).
  - Note: added on 2026-11-24, when the owner asked for five improvements to draft (ADR-0031). The
    benchmarks of M6.8 measure it.
  - Note: 2026-11-24, the owner accepted ADR-0031 (instructions specialized in place).
  - Note (from M2.1): Bytes 128 to 255 are kept for the specialized opcodes, and
    `Instruction::decode` refuses them, so a loaded chunk can't hold one.
  - Note (from M3.20): the verifier already refuses a specialized opcode as `Rule::Specialized`,
    which `crates/bytecode/tests/verifier.rs` checks. `Vm::dump` copies a function's code from the
    state as it is, in `crates/vm/src/vm/load.rs`, so once code specializes in place it must
    write the generic forms.
  - Note: 2026-12-26, M6.7 records the target time, as a multiple of PUC-Rio's, at which it and
    this task stop.
  - Note (from M6.7): 2027-01-01, the owner's target is 2.5 times PUC-Rio's time, by geometric mean
    over the 15 programs in `benches/lua/`. M6.7 reached 2.34 times without this task.
  - Note (from M6.7): 2027-01-01, the code of a prototype is in `Body`, in
    `crates/vm/src/function.rs`. A running frame shares it through an `Rc`, and the quick loop reads
    its words as a slice. To rewrite an opcode in place, the words have to be `Cell<u32>`, or
    something like it.
  - Note (from M6.7): 2027-01-01, what the quick loop still leaves to the general code most often,
    counted in the 15 programs: the parts of f-strings (800,000 times in `rows`, 750,000 in `logs`),
    `+` of two strings (500,000 in `words`), the steps of a `for` loop over a native iterator
    (400,000 in `files`), `/` of two integers (200,000 in `rows`), and `#` of a list (180,000 in
    `planets`).
  - Note (from M6.8): 2027-01-01, the three slowest benchmarks spend most of their time outside the
    instructions that this task could specialize. `yields` takes 5.50 times as long as on PUC-Rio,
    and 60% of its time is in calls of native functions, which the general code makes. `compile`
    takes 4.72 times as long, and 84% of its time is in the parser and the compiler. `fog` takes
    4.35 times as long, and 49% of its time is in calls of native functions, 22% in `lunite-math`
    alone.
  - Note (from M6.8): 2027-01-01, `links`, `objects`, and `trees` take 21% to 27% longer with some
    hash seeds than with others, in processor cycles, because two fields of a table can share a
    place, and finding the second takes a step more. One of ADR-0031's forms, a table read that
    remembers where it found its key, would save the time of those steps.
  - Depends: M6.7, M6.8, M17.2
  - Do:
    - Build specialized forms of the instructions M6.8's benchmarks spend the most time in, with the
      rewriting and rewriting back of ADR-0031, the verifier's rule against specialized opcodes,
      and `string.dump` writing the generic forms.
  - Accept:
    - Every conformance script prints its recorded output and its stored collection log with
      specialization on and off.
    - A function dumped after it specialized loads in another state, and the verifier rejects a
      chunk that holds a specialized opcode.
    - The interpreted benchmarks run faster, by an amount a note on this task records.
  - Verify: `cargo test -p lunite --test conformance --locked`; `cargo xtask bench`

- [ ] **M17.4 — jit: entry, exits, and the `Tier` trait**
  - Note: 2026-11-24, the owner's choice: `JitMode` and the conformance runner's forced pass moved
    here from M17.8, because M17.5 to M17.7 check their work in `JitMode::Forced`.
  - Note (from M0.3): `cargo xtask coverage` takes no options. It runs `cargo test --workspace` with
    each crate's default features, so covering `lunite` with the `jit` feature off, as well as
    on, needs an option for it, such as `-p lunite`.
  - Note: 2026-12-25, with the feature on, `Options::default()` keeps `JitMode::Off`, and
    `Options::trusted()` sets `JitMode::On` (ADR-0102).
  - Depends: M2.18, M17.2
  - Do:
    - Build `jit::entry`, the `Tier` trait in `lunite-vm`, and exits to the interpreter, with
      layout assertions for every `#[repr(C)]` type, as [`specs/vm.md`](specs/vm.md#the-compiled-tier)
      describes.
    - Add the `lunite` crate's `jit` feature, off by default, which plugs the tier in
      (ADR-0022). Lint, test, and cover `lunite` with the feature off (`-p lunite`) and on
      (the workspace run), in CI and in "Definition of done" in [`../CLAUDE.md`](../CLAUDE.md), and
      check that `cargo tree -p lunite --edges normal` lists no `lunite-jit`, in
      [`04-quality.md`](04-quality.md#automated-checks) as well.
    - Add `JitMode` to `Options` in both builds of `lunite`, refused without the feature, as
      [`specs/jit.md`](specs/jit.md#modes) describes, and the forced pass to the conformance runner,
      which runs when the feature is on.
  - Accept:
    - A compiled function that does nothing but exit continues correctly in the interpreter.
    - Without the feature, `cargo tree -p lunite --edges normal --prefix none` lists no
      `lunite-jit`, and `lunite`'s tests pass with the feature off and on.
    - Without the feature, `Lua::new` refuses `JitMode::On` and `JitMode::Forced` with an error that
      names it.
    - With the feature, the conformance runner's forced pass prints every script's recorded output.
  - Verify: `cargo test -p lunite-jit -p lunite-vm --locked`;
    `cargo test -p lunite --locked`;
    `cargo test -p lunite --features jit --locked`

- [ ] **M17.5 — jit: baseline tier for arithmetic, tables, and control flow**
  - Note (from M3.20): the verifier checks the code's structure, not what a register holds when the
    code runs: that `APPEND` and `TUPLE` find a list, `SETLIST` a table, and `FORMAT` a string
    spec, that a numeric loop's registers keep what its `FORPREP` put there, and that no
    `TAILCALL` leaves a `<close>` variable open. A verified chunk can break those rules, and the VM
    refuses such code with `InvalidCode` as it runs (ADR-0073), so the templates must guard them
    too.
  - Note (from M6.9): no store of a script changes the standard library (ADR-0098). So a template
    that stores in a table must check the marks that
    [Read-only tables](specs/vm.md#read-only-tables) describes, as the quick loop does, and leave a
    store that they refuse to the interpreter, which raises the error.
  - Depends: M17.3, M17.4
  - Do:
    - Emit templates with type guards for every instruction outside calls, as
      [`specs/jit.md`](specs/jit.md#baseline-tier) describes.
  - Accept:
    - Conformance scripts without calls print their output in `JitMode::Forced`.
  - Verify: `cargo test -p lunite --features jit --test conformance --locked`

- [ ] **M17.6 — jit: calls, returns, and on-stack replacement**
  - Note (from M6.6): 2026-12-31, 200 nested calls must fit in 1 MB of stack in a release build and
    4 MB in a debug build (ADR-0110), and `crates/lunite/tests/nested_calls.rs` checks that. The
    interpreter returns from `Vm::execute` to `Vm::run_loop` before a native function runs, so that
    no large frame waits on the stack. The frame of compiled code must be gone by then too, or be
    small.
  - Note (from M6.7): 2027-01-01, `Vm::execute` now has a small frame and calls native functions
    itself. The functions that run the instructions, `Vm::run_quickly` and `Vm::step`, have the
    large frames, and have returned by then.
  - Depends: M17.5
  - Do:
    - Compile calls, returns, varargs, and tail calls, and enter hot loops through on-stack
      replacement.
  - Accept:
    - Every conformance script prints its output in `JitMode::Forced`.
  - Verify: `cargo test -p lunite --features jit --test conformance --locked`

- [ ] **M17.7 — jit: limits and debug hooks in compiled code**
  - Note: 2026-12-22, the owner's choice: the debugger (M16) is built before the JIT (ADR-0091), so
    this task depends on M16.1, and the check that a breakpoint stops with the JIT on moved here
    from it.
  - Note: 2026-11-24, the owner accepted ADR-0037 (scripts that wait on the host): compiled code
    hands the last instructions before the limit to the interpreter, so a task pauses at the same
    instruction.
  - Note (from M3.14): the interpreter pauses a task in `Vm::execute`
    (`crates/vm/src/vm/interpreter.rs`): when `Heap::count_instruction` refuses the next
    instruction, `Vm::pausing` walks from the running coroutine up through the ones that resumed
    it, and `Vm::pause` stops the chain before that instruction if the walk reaches a task resumed
    with `OnLimit::Pause` before a call that can't yield. Compiled code that hands the instruction
    to the interpreter gets the same pause.
  - Note (from M6.6): 2026-12-31, `Vm::execute` now returns `Flow::Pause` when the walk reaches such
    a task, and `Vm::run_loop` then calls `Vm::pause`.
  - Note (from M3.19): the interpreter runs the hooks in `crates/vm/src/vm/debug.rs`:
    `Vm::trace` before each instruction for the line and count hooks, `hook_lua_call` and
    `hook_native_call` when a call starts, and `hook_return` and `hook_native_return` before a
    return places its results (ADR-0072). A thread's hook mask, `Hook::mask`, is 0 when no hook is
    on, so compiled code can check one byte to know whether it must hand a function to the
    interpreter.
  - Depends: M16.1, M17.6
  - Do:
    - Count instructions and check memory in compiled code, and run functions with breakpoints or
      hooks interpreted.
    - Let the loop collector run only at safe points in compiled code, with every count exact.
  - Accept:
    - The limit tests of the sandbox spec pass in `JitMode::Forced`.
    - A breakpoint stops before the line's first instruction every time it runs, with the JIT on.
  - Verify: `cargo test -p lunite --features jit --locked`

- [ ] **M17.8 — lunite: JIT modes and differential fuzzing**
  - Note: 2026-11-24, the owner's choice: `JitMode` and the conformance runner's forced pass moved
    to M17.4, because M17.5 to M17.7 check their work in `JitMode::Forced`.
  - Depends: M17.7
  - Do:
    - Turn the `jit` feature on in `lunite-cli` and the fuzzer (ADR-0022).
    - Add `--jit` to `lunite run`, and the `differential` fuzz target, which compares the output
      and collection logs of the interpreter and the JIT.
  - Accept:
    - One million differential runs from seed 0 find no difference in output or collection log
      between the interpreter and the JIT.
  - Verify: `cargo xtask fuzz differential --seed 0 --runs 1000000`

- [ ] **M17.9 — xtask: the baseline JIT budget**
  - Note: added on 2026-12-22, when the owner moved M11.1's budget checks ahead of the JIT
    (ADR-0091).
  - Depends: M11.1, M17.8
  - Do:
    - Add the baseline tier's budget to `cargo xtask bench --check`, measured with the JIT on.
  - Accept:
    - The check passes on the benchmark machine, and fails on a build whose baseline tier is slowed
      on purpose.
  - Verify: `cargo xtask bench --check`

**Exit criteria (M17):** A person runs the benchmarks with the JIT on and off, and sees the baseline
JIT's budget met.

---

## M18 — Run hot code as machine code on every platform that allows it

**Goal:** The baseline JIT runs on Linux, Windows, macOS, and Android, on x86-64 and AArch64, and
every script prints the same output with the JIT off, on, or forced, on each (ADR-0027). The
milestone was added on 2026-11-24, when the owner chose all six platforms by the first release. On
2026-12-22 the owner moved the JIT after that release, which runs scripts interpreted on all six
(ADR-0091).

- [ ] **M18.1 — jit: the AArch64 encoder**
  - Depends: M17.1
  - Do:
    - Build the AArch64 half of `jit::asm`, as [`specs/jit.md`](specs/jit.md#the-encoders)
      describes, with each instruction form's bytes taken from Arm's Architecture Reference Manual.
  - Accept:
    - Each instruction form encodes to the manual's bytes, and labels fix up across the whole
      range of each branch form.
  - Verify: `cargo test -p lunite-jit --locked`

- [ ] **M18.2 — jit: executable memory on Windows, macOS, and Android, and on AArch64**
  - Depends: M3.26, M17.2
  - Do:
    - Build `jit::memory` for each operating system, and the instruction cache flush on AArch64, as
      ADR-0013 (proposed) lists, each `unsafe` block with its `// SAFETY:` comment and a test.
  - Accept:
    - On every JIT target, a buffer written and then run returns what it should, and a buffer
      rewritten after it ran runs the new code.
    - The W^X test of [`03-platforms.md`](03-platforms.md#invariants-tested-on-every-target)
      passes on each target.
  - Verify: `cargo xtask test --target <triple>` for each JIT target in
    [`03-platforms.md`](03-platforms.md#targets)

- [ ] **M18.3 — jit: the baseline tier on AArch64**
  - Depends: M17.7, M18.1, M18.2
  - Do:
    - Emit the baseline tier's templates, calls, returns, on-stack replacement, limits, and debug
      hooks for AArch64, with the procedure call standard and Apple's and Microsoft's variants of
      it.
  - Accept:
    - Every conformance script prints its recorded output in `JitMode::Forced` on every AArch64
      target, with the collection log stored for it.
  - Verify: `cargo xtask test --target aarch64-unknown-linux-gnu`, and the same on each other
    AArch64 JIT target

- [ ] **M18.4 — jit: Windows on x86-64**
  - Depends: M17.7, M18.2
  - Do:
    - Emit the Windows x64 calling convention, and register unwind tables for generated code.
  - Accept:
    - Every conformance script prints its recorded output in `JitMode::Forced` on
      `x86_64-pc-windows-msvc`.
    - A debugger walks a stack through generated code to the host's frames.
  - Verify: `cargo xtask test --target x86_64-pc-windows-msvc`; observe the stack in a debugger on
    Windows

- [ ] **M18.5 — lunite: JIT modes on every target**
  - Note: 2026-12-25, only a trusted state turns the JIT on by default (ADR-0102).
  - Depends: M17.4, M18.2
  - Do:
    - Make `JitMode::On` the default of `Options::trusted()` where a backend exists, compile
      `lunite-jit` to nothing on iOS and the web, and fall back to the interpreter when the
      operating system refuses executable memory, as [`specs/jit.md`](specs/jit.md#modes) describes
      (ADR-0028).
  - Accept:
    - A hardened macOS host without the `allow-jit` entitlement runs in `JitMode::On`, interpreted,
      and its state reports that the JIT isn't running; `JitMode::Forced` returns the error.
    - On iOS and the web, `Lua::new` refuses `JitMode::On` with an error that names the target.
  - Verify: `cargo xtask test --target aarch64-apple-darwin`;
    `cargo xtask test --target aarch64-apple-ios-sim`

- [ ] **M18.6 — ci: the JIT on every JIT target**
  - Note (from M3.26): CI builds the `aarch64-linux-android` tests without running them, and the
    owner runs them on a device before each release (ADR-0077), because GitHub's AArch64 runners
    give an emulator no KVM. This task decides how the JIT's forced pass reaches that target.
  - Depends: M17.8, M18.3, M18.4, M18.5
  - Do:
    - Run the forced conformance pass and a differential fuzz run of 60 s on each JIT target in CI.
  - Accept:
    - Every job passes on every JIT target.
  - Verify: open a pull request and observe its checks on GitHub

**Exit criteria (M18):** A person runs the benchmarks with the JIT on and off on an AArch64 Mac, a
Windows PC, and an Android device, and sees each script print the same output as on Linux.

---

## M19 — Faster machine code from types and profiles

**Goal:** The optimizing tier makes hot code faster, using what the baseline tier observed and the
hints from annotations, within the optimizing JIT budget.

- [ ] **M19.1 — jit: SSA form and type feedback**
  - Note: 2026-11-24, the owner's choice (ADR-0027): the optimizing tier emits code for both
    backends, x86-64 and AArch64.
  - Depends: M17.8, M18.6
  - Do:
    - Build the SSA form of [`specs/jit.md`](specs/jit.md#optimizing-tier) from bytecode and the
      types the baseline tier recorded.
  - Accept:
    - Every conformance script prints its output with the optimizing tier forced.
  - Verify: `cargo test -p lunite --test conformance --locked`

- [ ] **M19.2 — jit: optimizations**
  - Depends: M19.1
  - Do:
    - Build constant and type propagation, guard removal, field caches by shape, inlining, and
      removal of count updates that cancel out.
  - Accept:
    - The differential target finds no difference, and the count-update share from M6.8 falls.
  - Verify: `cargo xtask fuzz differential --seed 2 --runs 1000000`; `cargo xtask bench`

- [ ] **M19.3 — jit: register allocation**
  - Depends: M19.1
  - Do:
    - Allocate machine registers by linear scan, spilling to the frame.
  - Accept:
    - Every exit rebuilds the interpreter's frame exactly, and every count is exact at each safe
      point, checked by the shadow run.
  - Verify: `cargo test -p lunite-jit --locked`

- [ ] **M19.4 — jit: hints from type annotations**
  - Depends: M19.2
  - Do:
    - Use the compiler's hints as first guesses, always behind a guard (ADR-0006).
  - Accept:
    - A wrong annotation gives the right result through an exit, never a wrong value.
  - Verify: `cargo test -p lunite-jit --locked`

- [ ] **M19.5 — xtask: the optimizing JIT budget**
  - Depends: M19.3, M19.4
  - Do:
    - Add the optimizing tier's budget to `cargo xtask bench --check`.
  - Accept:
    - The check passes on the benchmark machine.
  - Verify: `cargo xtask bench --check`

**Exit criteria (M19):** A person sees every budget in the overview met on the benchmark machine.

## Old task numbers

Until 2026-12-30, a task kept its number when it moved, so the numbers in this file were out of
order. That day the owner asked for numbers that follow the list. Each milestone and task got the
number of its place in this file, and their order stayed as it was.

Older commits and version 0.1.0 of the crates use the old numbers. The table leaves out the `M` of
an old task number, so a search for a task finds only its new one. To look up 18.7, for example,
read the row of the old milestone M18: that task is now M6.5.

On 2027-01-01 the owner moved one task from M6 to M17 (ADR-0114), which changed the numbers after
its old place and after its new one: 6.9 became M17.3, 6.10 to 6.13 became M6.9 to M6.12, and 17.3
to 17.8 became M17.4 to M17.9. The table gives the numbers since that day. No commit message names
one of the numbers that this changed, but the files of the commits since 2026-12-30 do.

| Old milestone | New milestone | Old task → new task |
| :- | :- | :- |
| M0 | M0 | no change |
| M1 | M1 | no change |
| M2 | M2 | 2.1 to 2.5: no change; 2.6 to 2.10 → M2.7 to M2.11; 2.11 → M2.14; 2.12 to 2.15 → M2.16 to M2.19; 2.16 → M2.21; 2.17 → M2.12; 2.18 → M2.13; 2.19 → M2.6; 2.20 → M2.15; 2.21 → M2.20 |
| M3 | M3 | 3.1: no change; 3.2 → M3.5; 3.3 to 3.6 → M3.7 to M3.10; 3.7 → M3.12; 3.8 → M3.13; 3.9 → M3.16; 3.10 → M3.17; 3.11 to 3.13 → M3.19 to M3.21; 3.14 → M3.23; 3.15 → M3.11; 3.16 → M3.15; 3.17 → M3.25; 3.18 → M3.26; 3.19 → M3.24; 3.20 → M3.22; 3.21 → M3.3; 3.22 → M3.14; 3.23 → M3.18; 3.24 → M3.4; 3.25 → M3.6; 3.26 → M3.2 |
| M4 | M8 | 4.3 → M8.2; 4.6 → M8.3; 4.7 → M8.5; 4.8 → M8.6; 4.9 → M8.1; 4.10 → M8.4 |
| M5 | M17 | 5.1 → M6.8; 5.2 and 5.3 → M17.1 and M17.2; 5.4 to 5.8 → M17.4 to M17.8; 5.9 → M11.1; 5.10 → M17.3; 5.11 → M17.9 |
| M6 | M12 | 6.1 to 6.6 → M12.1 to M12.6; 6.8 to 6.11 → M12.8 to M12.11; 6.12 → M12.7 |
| M7 | M13 | 7.1 to 7.7 → M13.1 to M13.7 |
| M8 | M14 | 8.1 to 8.6 → M14.1 to M14.6 |
| M9 | M15 | 9.1 to 9.7 → M15.1 to M15.7 |
| M10 | M16 | 10.1 to 10.5 → M16.1 to M16.5 |
| M11 | M19 | 11.1 to 11.5 → M19.1 to M19.5 |
| M12 | M10 | 12.1 → M10.1; 12.2 to 12.4 → M10.3 to M10.5; 12.5 → M10.2 |
| M13 | M18 | 13.1 to 13.6 → M18.1 to M18.6 |
| M14 | M4 | 14.1 → M4.2; 14.4 → M4.3; 14.5 → M4.4; 14.6 → M4.6; 14.8 → M4.7; 14.9 → M4.1; 14.10 → M4.5 |
| M15 | M5 | 15.1 to 15.7 → M5.1 to M5.7; 15.8 → M5.9; 15.9 → M5.8 |
| M16 | M11 | no task had its number |
| M17 | M7 | 17.1 to 17.3 → M6.1 to M6.3; 17.4 to 17.10 → M7.1 to M7.7; 17.11 → M7.10; 17.12 → M7.9; 17.13 → M7.8 |
| M18 | M6 | 18.1 → M6.7; 18.2 to 18.5 → M6.9 to M6.12; 18.6 to 18.8 → M6.4 to M6.6 |
| M19 | M9 | 19.1 → M9.1; 19.2 → M9.2 |

Nine old numbers have no new one, because their tasks were dropped before anyone started them:

- 4.1 and 4.2 (compound assignment). M7.1 and M7.2 build it now.
- 4.4 and 4.5 (classes). The types of M7.1 and M7.3 replace them.
- 6.7 (types read from LuaCATS comments) and 7.8 (lint rules for Lua's positions). The owner dropped
  the tools for Lua's comments and positions (ADR-0096).
- 14.2 (versions and requirements), 14.3 (the resolver and the lock file), and 14.7 (Git
  dependencies and the package cache). A package is a Rust crate now, so Cargo does their work
  (ADR-0081).

---

## Backlog (each needs a trigger or a decision)

| Item | Trigger / reason |
| :- | :- |
| A WebAssembly JIT, which compiles hot functions to WebAssembly modules in the browser; the web runs interpreted today (ADR-0027) | A web host measures its scripts too slow interpreted |
| `wasm32-wasip1`, the WebAssembly System Interface, as a target | A host asks to run Lunite under WASI |
| 32-bit targets, such as Android on ARMv7 | A host asks for one |
| Arrow-key history and line editing at the interactive prompt, which need the terminal's raw mode and so `unsafe` system calls (ADR-0033) | The standard library gains a way to set raw mode, or the owner allows `unsafe` in `lunite-cli` |
| The Lua C API and C modules; today hosts must be Rust programs (ADR-0017) | A C or C++ host asks to embed Lunite |
| Incremental loop collection, which spreads one collection over several safe points to shorten pauses | A host measures a collection pause above the agreed budget that turning off automatic runs and scheduling collections can't avoid |
| Spreading the freeing of one large structure over several safe points | A benchmark measures a pause over 1 ms from freeing one value |
| Deferred counting of register references, which changes when `__gc` runs and needs a new record | M6.8 shows count updates above ADR-0018's threshold after M19.2 |
| Running lua.org's official 5.5.1 test suite, ported to Lunite; it isn't part of the platform today | The owner adds it to the platform in a decision record |
| PUC-Rio's `bad extra argument #1` for an argument error in the object that a `__call` metamethod adds before a library function's arguments; Lunite counts it as argument #1 (M2.17) | A user reports the message, or a conformance script needs it |
| An `Event` of 2 bytes, with the parser's errors in a list of their own and no span in `Event::Token`, which would halve the memory of reading most sources (ADR-0042) | A source that a host needs reads past 176 bytes per byte, or a host's memory limit refuses a source it needs |
| A tool that ports Lua 5.5 scripts to Lunite's operators, indexes, and ranges, and reports what it can't change safely (ADR-0023) | A user reports porting a Lua library by hand, or a host asks for one |
| Coverage-guided fuzzing; stable Rust can't read coverage counters while running | A stable rustc option exposes coverage counters in process |
| Branch coverage instead of regions | rustc stabilizes branch coverage |
| The four tests of `xtask/tests/coverage.rs` that measure a workspace, on `aarch64-pc-windows-msvc`, where Rust 1.100.0's `llvm-profdata` merges none of the target's profiles (M3.26) | A new pinned toolchain's `llvm-profdata` merges a profile that a test program of `aarch64-pc-windows-msvc` writes |
| A mutation testing tool of Lunite's own; none runs today | A bug ships past a test that ran its code without asserting on the result |
| A Visual Studio Code extension (ADR-0015) | The owner decides to publish one, with its client either written here or approved as an exception |
| Sharing compiled prototypes between states | A host measures the cost of loading the same scripts into many states |
| Re-recording conformance output for a new Lua 5.5 release | lua.org releases Lua 5.5.2 |
| A dependency on a script crate that is optional, as Cargo's features allow, or limited to some platforms; the generated file of modules lists every one today (ADR-0082) | An author asks to make a dependency on a script crate optional |
| Rust functions of a script crate under `lunite run`, which would compile a host for the crate and run its dependencies' build scripts (ADR-0081) | A user reports a script crate with Rust functions that they want to run without writing a host |
| Module names relative to the requiring module, such as `require(".lexer")`, as Rust's `crate::` and `super::` give (ADR-0038) | A user reports that renaming a script crate meant editing every `require` inside it |
| `select`, `assert`, `coroutine.resume`, `coroutine.yield`, and the functions `coroutine.wrap` makes, passing on their arguments where they lie; each pushes a copy of each argument, so each takes about half the arguments PUC-Rio's takes (ADR-0069) | A script or a host needs one of them to take more than about 500,000 arguments |
| A file system in memory that a web host can give `io` and `os`, so `io.lit`, `os.lit`, and `files.lit` run in the browser harness too (ADR-0076) | A web host asks for `io` on files |
| A fixed clock for `lunite run`; `--seed` fixes a script's table order and random numbers (M5.3), but not the time it reads | A user reports a failure that `--seed` doesn't replay because the script reads the time |
