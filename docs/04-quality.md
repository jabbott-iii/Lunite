# 04 — Quality

Lunite's tests guard three things: that it runs its language as the specs define it, and the part
it keeps from Lua 5.5 exactly as PUC-Rio Lua 5.5.1 does; that a hostile script can't break memory
safety or the host; and that it stays within its performance budgets. This document lists the test
layers, the test tools Lunite writes for itself, the checks every change passes, and the review
checklists. The rules behind it are [`.claude/rules/testing.md`](../.claude/rules/testing.md), which
forbids weakening a test to make it pass and sets coverage at 100% of lines and regions.

## Test layers

| Layer | Where | What it checks |
| :- | :- | :- |
| Unit tests | `#[cfg(test)] mod tests` beside the code | Each function's outcomes and edges |
| Integration tests | Each crate's `tests/` | The crate through its public API only |
| Conformance scripts | `tests/conformance/` | Behavior Lunite keeps from Lua 5.5, against the output PUC-Rio Lua 5.5.1 printed for each script's Lua 5.5 twin, interpreted and with the JIT forced on |
| Extension scripts | `tests/extensions/` | Behavior with no Lua 5.5 counterpart: Python's operators, indexes, ranges, f-strings, scoping, collections, and truth, the language extensions, and the intended differences, against output written from the spec |
| Differential tests | `crates/vm/src/vm/quick.rs` and `crates/stdlib/tests/quick_loop.rs`, and from M17 on, `crates/lunite/tests/` and a fuzz target | The interpreter's two ways to run an instruction print the same output, raise the same errors, take the same instructions, work units, and bytes, and give the same collection log ([`specs/vm.md`](specs/vm.md#the-quick-loop)). From M17 on, so do the interpreter and the JIT |
| Determinism tests | `crates/lunite/tests/` | Two runs with a fixed hash seed give the same collection log, which matches the log stored for the script, on every target ([`specs/memory.md`](specs/memory.md#determinism)) |
| Property tests | Beside the code, using `lunite-testkit` | Laws that hold for every input, such as "formatting doesn't change the bytecode" |
| Hostile-input tests | `tests/hostile_*.rs` in each crate that reads outside data | Empty, oversized, malformed, truncated, and deeply nested input, and each limit one past its value |
| Memory tests | `crates/lunite/tests/process_memory.rs` and `memory_limits.rs` | The most memory a hostile script takes from the system, a script that goes on when the system refuses memory, and an operation that a limit stops anywhere and that leaves nothing behind ([Memory tests](#memory-tests)) |
| Fuzzing | `fuzz/`, with crashes saved in `fuzz/regressions/` | Every parser and loader of outside data, and the interpreter, for crashes and hangs |
| Benchmarks | `benches/` in each crate, and `benches/lua/`, which [`cargo xtask bench`](#xtask) runs | Run time, memory, and loop collections, next to the budgets in [`00-overview.md`](00-overview.md#budgets) |
| Doc tests | The examples in doc comments | Every example in the API reference compiles and runs |

`cargo test --workspace --locked` runs every layer except fuzzing and benchmarks. It does replay
every saved fuzz input.

### Conformance scripts

PUC-Rio Lua can't run Lunite's scripts (ADR-0023: a language of its own, with Python's operators
and 0-based indexes), so each feature Lunite keeps from Lua 5.5 has a pair of scripts, named
after the feature, such as `goto`:

- `tests/conformance/goto.lit`, written in Lunite;
- `tests/conformance/reference/goto.lua`, its twin in plain Lua 5.5, with `goto.out` beside it,
  holding what PUC-Rio Lua 5.5.1 printed for the twin.

The twins make the same calls in the same order, keep each statement on the same line so that line
numbers in messages agree, and print the same text. Where a value means something different in
the two languages, the reference script prints it in Lunite's terms. A Lua position `i` prints as
`i - 1`. The end `j` of a Lua range from `i` to `j` prints unchanged, because Lunite's range for
the same elements stops before `j`. A script without a twin or recorded output, or a twin or output
without a script, fails the runner.

Each script runs under its file name alone as the chunk name, so its messages name `goto.lit` where
its twin's name `goto.lua` (ADR-0092: Lunite's files end in `.lit`). The recorded output stays as
PUC-Rio wrote it, and a script must print the same bytes with each `.lua` as `.lit`, which also
covers the modules and the chunk files a script names. The two extensions have the same length, so
positions, lengths, and counted bytes agree. `expected_from_twin` in `lunite-testkit` makes that
change for each runner of these scripts.

A feature only Lunite has, which Lua 5.5 has no twin for, gets an extension script in
`tests/extensions/`, or a folder inside it, with its written output beside it, such as
`tests/extensions/gc/weak.lit` and `weak.out`, written from the specs. An extension script without
its output, or an output without a script, fails the runner too.

The conformance runner, a Rust test in `crates/lunite/tests/conformance.rs` (M2.18), runs each
script through the embedding API in a fresh state with hash seed 0 and the standard library, which
is the base library until M3 builds the rest. Since M3.16, the state has every function of `os` and
`io` under a read-write file access policy on an empty folder of the run's own, so the files a
script makes by name go there, as its twin's go to its folder under `lua`; local time is UTC, as
the state's clock gives it (ADR-0068), and the state has no error sink and no input source, so
what a script writes to `io.stderr` is dropped and `io.stdin` reads an empty file. Since M3.17,
it also has `package` and `require`, whose loader is a read-only file access policy on the
script's folder, so a script finds its modules in a folder named after it beside it, such as
`tests/conformance/require/`, and its twin finds copies of them in a folder beside the twin, such
as `tests/conformance/reference/require/`, with the extension `.lua`. Since M3.22, it has no limits,
`Limits::none()`, as `lua` has none, so a script gets the `not enough memory` that its twin gets
(ADR-0075). It names the chunk `@` and the script's file name, captures what the script prints,
drops the state so that the finalizers that run then print too, and compares the bytes with the
expected output. It writes each warning into the output as
`lua -W` writes one to standard error, `Lua warning: ` and the warning, with `@on` and `@off`
turning warnings on and off, and fails when the output holds `0x` and 12 or more hexadecimal
digits, a memory address (ADR-0055: every script runs through the embedding API). From M17, it also
runs each script with the JIT compiling every function on its first call. That run needs the
`lunite` crate's `jit` feature, which is off by default (ADR-0022: the JIT is an optional
feature), so CI will run the runner with the feature on.

The runner's binary pass, `every_conformance_script_prints_what_puc_rio_printed_for_its_twin` in
`crates/cli/tests/run.rs` (M2.19), runs each conformance script through `lunite run` instead,
under the script's file name, as `cargo xtask record` runs each twin, from a copy of the script in
a folder of its own, where the files it makes go, beside a copy of the folder of the modules it
requires. It passes
when the binary prints the twin's `.out` file, writes nothing to standard error, and exits with 0.
`run` starts with warnings off and writes them to standard error, as `lua` does, so the pass leaves
out the extension scripts, whose written output can hold the warnings that the runner turns on, as
`tests/extensions/gc/finalizers.out` does.

A script's output must not depend on what Lua leaves unspecified, or the recorded output won't
repeat:

- the order `pairs` and `next` visit keys, so scripts sort keys before printing them;
- how objects print: `tostring` shows an ID for a table or a function on Lunite (ADR-0019:
  objects print as IDs, never addresses) but an address on PUC-Rio, so conformance scripts never
  print one, while extension scripts may;
- the time, and `math.random` without a fixed seed;
- the sign of a NaN, which PUC-Rio prints as `-nan` or `nan` by processor while Lunite always
  prints `nan`, and the last digits of `math` functions, which come from the C library on PUC-Rio
  and from `lunite-math` on Lunite (ADR-0027), so scripts print those with `%.12g`;
- when a value outside a loop is freed, which is earlier on Lunite by design (ADR-0018:
  reference counting plus a deterministic loop collector). A script that observes freeing only
  after calling `collectgarbage()` behaves as on PUC-Rio and stays in `tests/conformance/`;
  one that observes it earlier goes in `tests/extensions/`;
- which register a statement leaves a value in after it ends: PUC-Rio and Lunite both keep such
  a value until the register is used again, so a script that drops a loop builds it inside a
  function that returns, as `gc.lit` does.

Never edit a `.out` file by hand. Record it again with `cargo xtask record`, and read the
difference before committing it.

#### Collection logs

Each conformance script also has a stored collection log, `tests/conformance/logs/<name>.log`: one
line for each loop collection the script ran with hash seed 0, with the number of instructions run
before it, the bytes the heap counted before and after it, and the objects it freed, in order
([`specs/memory.md`](specs/memory.md#determinism); ADR-0021: bytes count alike on every target). A
script with no collection has an empty log. The runner runs each script twice and fails when the two
logs differ, or differ from the stored one, so a change in what a script allocates, frees, or
counts shows in review. The runner reads each log through the embedding API's
`Lua::record_collections` and `Lua::collections`, and compares the logs of extension scripts only
with each other (ADR-0049: collection logs; ADR-0055). Each log counts the base library's own
setup, so a change to what the library allocates when it opens changes every log.

Never edit a log by hand. When a change is meant to alter one, record the logs again and read the
difference before committing it:

```bash
LUNITE_RECORD_LOGS=1 cargo test -p lunite --test conformance --locked
```

```bash
git diff tests/conformance/logs/
```

### Memory tests

A state's process takes at most 3 times the state's memory limit
([`specs/sandbox.md`](specs/sandbox.md#what-the-memory-limit-bounds)). No test can count the bytes
that Lunite asks the system for, because a counting allocator needs `unsafe`, which the workspace
forbids. So `crates/lunite/tests/process_memory.rs` (M6.5) reads from Linux the most memory that a
process ever had, `VmHWM` in `/proc/self/status`, and runs each script in a process of its own,
because that number never falls.

- **Children:** a test starts its own program again for each job, with the number of the job in
  `LUNITE_PROCESS_MEMORY_JOB`, and fails when a child fails or writes to its standard error. At most
  as many children run at once as the computer has processors. To run one job alone, for example in
  a debugger, set the variable yourself:

  ```bash
  LUNITE_PROCESS_MEMORY_JOB=3 cargo test --locked -p lunite --test process_memory -- \
    --exact a_hostile_script_takes_at_most_3_times_its_memory_limit_from_the_system
  ```

- **Refusals:** two of the tests start each child under `ulimit -v`, which makes the system refuse
  memory, and reserve most of the addresses before the script runs. Only a real refusal shows that
  no allocation ends the process.
- **Coverage:** the children write no coverage profile. The tests run on Linux alone, so a line that
  only they reach would count as covered there and not on Windows and macOS. Unit tests cover those
  lines on every target.

`crates/lunite/tests/memory_limits.rs` runs on every target. It runs each operation under many
memory limits, from no room at all to the least that is enough, so that the limit stops it nearly
everywhere it asks for memory. Each time, it checks the error, and that the state then holds no more
than after a run without a limit.

Both files, and `work_units.rs`, run the operators and library functions that
`crates/lunite/tests/operations/mod.rs` lists. `work_units.rs` fails when a library function is
missing from that list, so a new function gets all three kinds of test.

## The project's own test tools

ADR-0002 (Lunite uses no third-party code) rules out test libraries, so Lunite writes these.
Each is tested like any other code.

### `lunite-testkit`

A dev-dependency of the other crates and a dependency of the fuzzer and `lunite-webtest`, never
published (M0.2):

- a seeded generator of random numbers (SplitMix64 to expand the seed, xoshiro256** to generate),
  so every test that uses random input repeats exactly. Its tests check both against the output
  of the reference code that their authors publish at <https://prng.di.unimi.it/>;
- a property-test runner: it checks a property against a fixed number of generated cases, and on a
  failure, shrinks the case to a smaller one that still fails and reports the seed;
- a generator of valid Lunite programs, `generate_program` (M1.9), which writes Lua 5.5's
  statements and every expression of the grammar in [`specs/syntax.md`](specs/syntax.md) and
  [`specs/language.md`](specs/language.md), under a depth limit of three that each nested block and
  each nested expression counts against. The property tests of `lunite-syntax` and the fuzzer
  share it, and the fuzzer makes each `Source` it needs with `Source::from_seed`, which gives the
  choices of a property test's case with the same seed;
- a generator of valid TOML documents, `generate_toml` (M4.1), which writes every kind of key,
  string, number, date and time, array, and table that TOML 1.0.0 has, with comments, blank lines,
  and line feeds or carriage returns and line feeds between lines, under a depth limit of three.
  The property tests of `lunite-toml` and the `toml` fuzz target share it;
- a generator of valid JSON documents, `generate_json` (M12.9), which writes every kind of value,
  escape, number, and whitespace that RFC 8259 has, with arrays and objects at most three levels
  deep and no key twice in an object. The property tests of `lunite-json` and the `json` fuzz target
  share it;
- `expected_from_twin`, which gives what a conformance script must print from the output PUC-Rio
  recorded for its twin, with each `.lua` as `.lit` (ADR-0092). The conformance runner, its binary
  pass, and `lunite-webtest` share it;
- `wrong_counts` (M6.4), which holds 21 scripts, each with the exact number of instructions and
  work units that it takes, and gives a line for each that takes another number. Between them, the
  scripts do every kind of work that counts work units
  ([`specs/sandbox.md`](specs/sandbox.md#work-units)), and seven ask for more than 2^32 units, which
  a length of 32 bits doesn't hold. Four of those run under a memory limit of 6 GB or 1 TB, which
  must stop each once it has counted its work. Without it, three of them would take at least 8 GB of
  the system's memory. A test of `lunite` runs all 21 on every target that runs Rust's tests, and
  `lunite-webtest` in a browser, so a script stops at the same point on every target. A change to
  what an operation counts changes these numbers. Before you record a new one, work out from the
  change how much it must differ;
- `wrong_nestings` (M6.6), which holds 66 scripts, one for each function that calls a script back
  from Rust and each thing that the function may call. `table.sort`, for example, has one for its
  order function and one for an element's `__lt`. Each script nests its calls one level past the
  VM's limit of 200, which must raise `C stack overflow`, and then up to the limit, which must
  succeed. The function gives a line for each script that does anything else. A runner gives each
  script a thread of its own, with exactly the stack that the documents promise: 1 MB in a release
  build and 4 MB in a debug build (ADR-0110: 200 nested calls in 1 MB of stack). A stack that
  overflows ends the process, and no test can catch that. So the thread has the script's name, and
  one of the last lines of the output says which it was: `thread 'table.sort, __lt'`, a number, and
  `has overflowed its stack`. `crates/lunite/tests/nested_calls.rs` runs all 66 on every target that
  runs Rust's tests, and `lunite-webtest` in a browser. A new library function that calls a script
  gets a script here for each thing that it may call;
- `on_documented_stack` (M6.6), which runs a test on a thread with that same stack.

A generator is a function that builds a case from the random choices of a `Source`, which records
each choice. To shrink a failing case, the runner edits that record: it deletes runs of choices and
lowers each choice toward zero, then runs the generator again on the edited record. It keeps each
edit that still fails and leaves a smaller record. Every generator therefore shrinks without a
shrinking function of its own, as in Hypothesis, a property-testing library for Python, provided
that choices nearer zero give simpler cases. A property returns `true`, `false`, or a `Result`, and
a property that panics fails too.

A run checks 256 cases from seed 0 unless its `Config` says otherwise, and tries at most 10,000
edits while shrinking. Case `i` uses seed `seed + i`, so the seed of a failing case reruns that case
alone. `Config::check` returns the failure, and `Config::assert` panics with a report of the seed,
the shrunk case, and the original case, which the test harness prints.

### `lunite-fuzz`

The fuzzer, a program in `fuzz/` that `cargo xtask fuzz` builds and runs (M0.4). A fuzzer feeds a
target, such as the parser, a large number of inputs, and reports each one that makes the target
fail. Lunite's fuzzer isn't coverage-guided, because stable Rust offers no way to read coverage
counters while a program runs. It makes up for that in three ways:

- **Mutation:** a run takes an input from `fuzz/corpus/<target>/` and changes it with one to eight
  edits. An edit flips one bit, inserts one byte, or splices: it keeps the input up to a random
  point and appends the end of a corpus input from another random point. A corpus input close to the
  inputs that reach deep code does the work that coverage guidance would. A target without a corpus
  starts from the empty input. The `parser` target's corpus holds five constructs nested at the
  parser's limit of 197 levels, so one edit can reach the error for nesting one level too deep, and
  the `lexer` target's holds a source of each kind of token and trivia (the spaces, line breaks, and
  comments between tokens). The `compiler` target's holds sources at four of the compiler's limits:
  200 locals in a function, 255 upvalues, 255 registers, and a return of 254 values. A run's edits
  can pass each limit and reach its error. The corpus also holds constructors and an f-string long
  enough that `SETLIST`, `APPEND`, and `JOIN` take their parts in more than one batch, and a source
  of the statements that control flow. The `interpreter` target's corpus holds programs that call
  the base, string, table, `list`, `tuple`, `set`, `math`, `utf8`, `coroutine`, `io`, `package`,
  and `debug` libraries and the time functions of `os`, which generated programs never do. Fifteen
  run to their end under the target's limits, one for each of these:
  errors and protected calls; the metamethods of the operators, of indexing, and of calls;
  finalizers and weak tables with the loop collector; lists, tuples, sets, f-strings, and `load`;
  each string function with each kind of pattern item and the errors of bad patterns; each
  conversion of `string.format`, f-string fields with specs, `format`, and `__format`, with their
  errors; each option of `string.pack` and `string.unpack`, with the errors of bad formats; each
  table function, with a sort of more than 100 elements and the errors of bad positions, ranges,
  lengths, and order functions; each function of the `list`, `tuple`, and `set` libraries, with a
  sort of more than 100 elements, collections that hold themselves, and the errors of bad arguments
  and missing values; each math function at its edges, with `math.random` from a script's seed and
  from the state's, and the errors of bad arguments, empty ranges, and comparisons; each `utf8`
  function, with `lax`, positions at both ends, and the errors of bad positions and of bytes that
  start no character; and each `coroutine` function, with generators that `wrap` makes, yields
  across protected calls and metamethods, `close` with pending `<close>` variables, resumes nested
  past their limit, and coroutines left suspended or holding themselves; `io` with no file access,
  with reads of every format, writes to the standard files, refused paths, and dates written by
  each conversion of `os.date`; and `package` with no file access, with loaders in
  `package.preload`, searchers of the program's own, `package.searchpath` with each separator,
  and the errors of bad names, paths, and searchers; and `debug`, with tracebacks and `getinfo` of
  each level, of a coroutine, and of functions, locals and upvalues read, set, and joined, hooks
  of each event that raise errors and set other hooks, metatables past `__metatable`, and the
  errors of bad levels, options, and upvalues. The sixteenth runs to the memory limit, with loops
  of garbage for the collector on the way. The `chunk` target's corpus holds the precompiled
  chunks of the `compiler` target's programs, each function named `=fuzz`, as `string.dump`
  writes the function that `load` gives for the program named `=fuzz`. `fuzz/tests/corpus.rs`
  checks that each chunk is the one its program compiles to, so a change to the chunk format fails
  it; running that test with `LUNITE_RECORD_CORPUS=1` writes the chunks again instead, and the
  difference needs reading before it is committed. The `toml` target's corpus holds a package's
  manifest and its lock file, in the shapes of `Cargo.toml` and `Cargo.lock`, a document of every
  kind of key, string, number, and date, one of tables, dotted keys, and arrays of tables in each
  order TOML allows, and one of arrays, inline tables, dotted keys, headers, and arrays of tables
  nested at the parser's limit of 128 levels. The `json` target's corpus holds output in the shape
  of `cargo metadata`'s, a message that an editor sends a language server, a document of every form
  of number, one of every escape, and arrays and objects nested at the parser's limit of 128
  levels. The `metadata` target's corpus holds the output of Cargo 1.100.1 for a workspace of three
  script crates, and two shorter workspaces in its shape: one with two versions of one crate, and
  one with each kind of dependency. Its inputs hold `LUNITE_VERSION` where Cargo prints the version
  of `lunite-package`, and the target fills in its own, so a release doesn't change the corpus.
- **Generation:** a target with a generator, which every target that checks Lunite's code has,
  makes each run's input in one of three ways, each about as likely: a valid input, such a valid
  input changed by one to eight edits, or a mutated corpus input, as above. For the `lexer`,
  `parser`, `compiler`, and `interpreter` targets, a valid input is a program that
  `generate_program` writes; for `chunk`, it is the precompiled chunk of the first of up to 16 such
  programs that compiles, stripped one time in four; for `toml` and `json`, it is a document
  that `generate_toml` or `generate_json` writes; and for `metadata`, it is a workspace that the
  target's own generator writes, and most of those make a graph. A valid input reaches what only
  valid input
  reaches, such as the compact tree that the compiler reads, and an edited one reaches the parser's
  recovery from each error, or each refusal of the chunk reader and the verifier.
- **Differential checks:** from M17.7, it will run each program interpreted and with the JIT forced
  on, and report any difference.

A target fails an input when it panics, crashes the process, or runs longer than the time limit,
1,000 ms unless `--time-limit` says otherwise. Run `n` of a campaign from seed `s` makes its input
from the seed `s + n`, so every run repeats, on every target. The fuzzer runs each batch of 1,000
inputs in a child process: its own program, started again with `--child`, so a crash or a hang ends
only the child. The child writes a newline to a file before each input, so the parent knows which
input was running when the child stopped, and the parent stops a child once one input runs past the
time limit. Neither process needs a thread.

On Linux, the time limit counts the processor (CPU) time that the child uses on an input, which the
parent reads from `/proc/<pid>/stat` in steps of 10 ms. A child that the system pauses, while it
waits for the disk or while other programs use every processor, uses none of its limit, so a busy
machine doesn't turn a fast input into a hang. By the wall clock, fast inputs once failed while
swap kept the disk busy, most likely because a write that grows the progress file waited more than
a second (see M2.21 in the [roadmap](roadmap.md)). A child that sleeps for 30 times the time limit
without progress, 30 s by default, is stopped too, and its input is reported as `stalled`, so a
child that waits forever, for a lock or a read that never ends, can't stop the fuzzer. Only the time
that `/proc/<pid>/stat` shows the child sleeping, in its state `S`, counts toward a stall. Time it
spends waiting for the disk (`D`) or for a processor (`R`), or stopped by another process (`T`),
doesn't. The parent looks at the child about once a millisecond, and each look adds at most 10 ms,
so a long gap while the parent itself was held up counts as no more than that. On other systems both
limits count wall-clock time, because `std` can't read another process's CPU time or state there.

The targets that check Lunite's code today are in `fuzz/src/syntax.rs` (M1.9),
`fuzz/src/compiler.rs` (M2.21), `fuzz/src/interpreter.rs` (M3.6), `fuzz/src/chunk.rs`
(M3.20), `fuzz/src/toml.rs` (M4.1), `fuzz/src/json.rs` (M12.9), and `fuzz/src/metadata.rs`
(M4.5). Each target that reads Lua source or a precompiled chunk reads each input under the
default limits of a sandbox, except that `interpreter` and `chunk` count the memory of reading it
against their own memory limit:

- `lexer` lexes the input both as a string and as a file, and checks that the spans of its tokens
  and trivia cover it in order, with no gap and no overlap, so that writing them out gives back
  the input byte for byte, that the last token is the end of the input, and that each lexical error
  lies within it.
- `parser` lexes the input as a string, as `load` reads one, parses it, and checks that the
  lossless tree, which keeps every byte of the source for the tools, gives back the input byte for
  byte, that each diagnostic and each edit of its fixes lies within the input, that the
  compact tree is built exactly when the input has no error, and that the compiler resolves the
  names of each compact tree it builds the same way twice (M2.5), and compiles it the same way
  twice (M2.7).
- `compiler` lexes and parses the input as `parser` does, and compiles each input with no error.
  It checks every prototype of the code against the rules of the verifier, as
  [`specs/bytecode.md`](specs/bytecode.md#verifier) lists them, both itself and by running the
  verifier, so a rule the verifier misses still fails an input: each word an instruction; each
  register within the frame; each constant, upvalue, and child there, with a string constant for
  each field's or variable's name; each jump and skip inside the code and never onto an `EXTRA`
  word; an `EXTRA` word after exactly the instructions that take one; each test followed by its
  `JMP`; each loop's instructions jumping to each other; and a return at the end. It also checks
  that each upvalue has a name and each child's upvalues come from its parent, that each word has
  a line and a span inside the input, and that each compile error's span lies inside it. Last, it
  checks that `Vm::load_text` gives a function for each input that compiles and a syntax error for
  any other.
- `interpreter` runs the input in a new state with the base, string, table, `list`, `tuple`, `set`,
  `math`, `utf8`, `coroutine`, and `debug` libraries, the time functions of `os`, and `io` and
  `package` with no file access, under a memory limit of 1 MiB and an instruction limit of 40,000
  instructions and work units for each call (M3.5, M6.4), so that a program that loops forever, as
  many generated programs do, stops at a limit. So does a pattern that makes the matcher backtrack,
  since each of its steps is a work unit (ADR-0060: the string functions count their work, and the
  fuzzer runs the string library), and so does a table function given a long range, since each
  element it reads or writes is a work unit (ADR-0062: the table functions count each element they
  touch). It loads the input as `load` reads a string, and checks that this gives a function, a
  syntax error, or the memory limit's error. It calls the function twice, since the state must be
  ready for another call however a call ends, releases each call's results or error value, releases
  the function, and runs a collection. It checks that no step gives an internal error, which only a
  bug in Lunite raises, and that the heap counts no more bytes than the memory limit after each call
  and after the collection. A hang shows work that the instruction limit doesn't count. Since M6.4,
  all work that grows with its data counts (ADR-0107: a work unit for each 64 bytes that an operator
  copies or compares, and counts for compiling, collections, and caught errors). In a debug build on
  an Intel Core i7-11800H, the slowest of 271 scripts, most of them a loop of one kind of operation,
  took 0.26 s for its two calls, about a quarter of the time limit.
- `chunk` reads the input as a precompiled chunk, as `load` reads one in binary mode, with no
  budget but the reader's own of 64 bytes for each byte of the chunk, which runs the verifier. For a
  chunk it reads, it checks that the prototype written with all its debug information reads back
  the same, and that a stripped chunk of it reads back and writes the same stripped chunk again.
  It loads the input with `Vm::load_binary` in a state with the `interpreter` target's libraries
  and limits, checks that the VM loads exactly the chunks the reader reads, or stops at the memory
  limit, and runs the function as `interpreter` does. It checks that no step gives a stale handle,
  which only a bug in Lunite raises. A step may give `InvalidCode`: the verifier checks the
  code's structure, not what a register holds when it runs, so a verified chunk can still break a
  rule about one, such as an `APPEND` to a register that holds a string, and the VM refuses that
  code as it runs (ADR-0073). One million runs from seed 0 took about 30 minutes in a debug build
  on an Intel Core i7-11800H.
- `toml` reads the input as a TOML document under the default limits of `lunite-toml`, 1 MiB
  and 128 levels of nesting, both with `parse` and as a `Document`, and checks that the two agree.
  For an input it refuses, it checks that the error's line and column are the ones its offset
  gives, inside the input, and that only an input past the length limit is refused for its length.
  For a document it reads, it checks that printing it gives back the input byte for byte, that
  every item's and key's span lies inside the input, and that the writer's form of its table reads
  back as the same table and writes the same bytes again. Then it edits copies of the document:
  it sets a value that is neither a table nor an array to `0` and checks that only that value's
  bytes change, removes the root's first key and checks that the removal gives back its value, and
  adds a new key to a table and checks that the table holds it. One million runs from seed 0 took
  about 12 minutes in a debug build on an Intel Core i7-11800H.
- `json` reads the input as a JSON document under the default limits of `lunite-json`, 64 MB and
  128 levels of nesting. For an input it refuses, it checks that the error's offset lies inside the
  input, and that only an input past the length limit is refused for its length. For a document it
  reads, it checks that the writer's form is on one line, reads back as the same value, and writes
  the same bytes again. A run of 60 s from seed 0 makes about 5.4 million inputs in a debug build on
  an Intel Core i7-11800H.
- `metadata` reads the input as the output of `cargo metadata` under the default limits of
  `lunite-package`, for crates whose files the target makes up from the names of their folders. It
  makes the graph twice and checks that both times agree. For an input it refuses, it checks that a
  JSON error's offset lies inside the input, that a diagnostic's code is one of the registry's, and
  that a file's error comes from a crate whose files the target makes fail. For a graph, it looks up
  names from every crate, from its tests, and from outside every crate, and checks that each module
  found holds the source of its own file, and that one of another crate is exported. One million
  runs from seed 0 took about 8 minutes in a debug build on an Intel Core i7-11800H, with other
  tests running beside it.

At the first input that fails, the fuzzer stops and shrinks the input. It runs each smaller
candidate in a child process of its own: it deletes runs of bytes and lowers each byte toward 0,
and keeps each edit after which the input still fails in the same way (a panic, a crash, or a
hang). It saves the result as `fuzz/regressions/<target>/<hash>.bin`, where `<hash>` is the 64-bit
Fowler–Noll–Vo (FNV-1a) hash of its bytes in hex, so finding a failure again doesn't save a second
copy. Then it prints the command that replays the input in one process, where a panic shows its
location.

`cargo test` replays every saved input, each in a child process under the time limit, through the
test `every_input_saved_in_the_repository_runs_as_it_should` in `fuzz/tests/fuzzer.rs`. A saved
input of a target that checks Lunite's code must pass. The two fixture targets, `fixture-panic`
and `fixture-hang`, fail on purpose, to give the fuzzer's own tests something to find, and their
saved inputs must still fail as each is built to.

```bash
cargo xtask fuzz <target> --seed 0 --runs 100000
cargo xtask fuzz <target> --seed 0 --seconds 60
cargo xtask fuzz <target> --replay fuzz/regressions/<target>/<hash>.bin
cargo xtask fuzz --replay-saved
cargo xtask fuzz --list
```

Without a failure, a campaign stops once it has made its runs: 100,000, unless `--runs` says
otherwise. With `--seconds <n>`, it also stops once `n` seconds have passed, and with no `--runs`,
only the time stops it. It checks the time before each batch, so it can run past `n` seconds by up
to one batch. How many runs fit in the time depends on the machine, but run `n` still makes its
input from the seed `s + n`, so the seed in a report, with the same corpus, makes the failing input
again.
`cargo xtask fuzz --list` prints the name of each target that checks Lunite's code, one per
line, leaving out the fixtures, and CI fuzzes each one (see "Continuous integration" below).

`cargo xtask fuzz` with nothing after it lists every option and target. A target is a function in
`fuzz/src/target.rs` that takes an input's bytes, and it must keep no state from one input to the
next, because a child runs many inputs, and shrinking runs one again alone.

### `lunite-webtest`

The WebAssembly test module of the browser harness, in `xtask/webtest/` (M3.25). Rust's test harness
can't run in a browser, so this module, built for `wasm32-unknown-unknown`, checks scripts through
`lunite`'s API: the conformance and extension scripts with their stored collection logs, the saved
fuzz inputs, the test kit's counted scripts and its scripts that nest calls, a script crate, and a
script that asks for files. It reports each result to the page that loaded it,
`xtask/webtest/page.html`.
`cargo xtask test --target wasm32-unknown-unknown` serves the module and the page from a local HTTP
server written with the standard library, opens the page in a headless browser, and collects the
results (ADR-0027: a browser harness of Lunite's own). ADR-0076 settles how it reports and what it
leaves out:

- Its build script builds in the files it reads: `tests/conformance/`, with each twin's recorded
  `.out` file but not the twin, `tests/extensions/`, and `fuzz/regressions/`.
- It checks each script as the conformance runner does: it runs the script twice, each time from a
  state with the hash seed 0, no limits, every library, a clock fixed at the start of 1970, and a
  loader over the script's folder, and compares the output with the `.out` file, the two runs'
  collection logs with each other, and the log with the one stored in `logs/`.
- It runs each saved fuzz input under the limits of the fuzzer's `interpreter` target, and an
  input of the `chunk` target as a precompiled chunk, and passes it when it doesn't trap. It
  reports the inputs of the fuzzer's two fixtures, and `io.lit`, `os.lit`, and `files.lit`, which
  open files, as skipped.
- It runs the test kit's counted scripts as one case (M6.4), which it reports as
  `crates/testkit/src/units.rs`. It finds the least instruction limit under which each script ends,
  each time in a fresh state with the hash seed 0, every library, a clock fixed at the start of
  1970, and no other limit than the memory limit of the scripts that need one.
- It runs the test kit's scripts that nest calls as one case (M6.6), which it reports as
  `crates/testkit/src/nesting.rs`. Each runs in a fresh state with the hash seed 0, every library,
  no limits, and a clock fixed at the start of 1970. The web has no threads, so the scripts run on
  the stack that the browser gives the page.
- It uses a script crate next (M4.7): `lunite-fixture`, in `xtask/webtest/fixture/`, which it
  depends on, as any host depends on a script crate, so Cargo compiles the crate's modules into it.
  A script requires the root module and the exported one, and is refused the private one. It runs
  twice, each time in a state with the default options and the hash seed 0, which has no file
  access, no loader, and in a browser no clock. The report names the case by the crate's folder. A
  test in `crates/cli/tests/crates.rs` checks that the crate's `src/scripts.rs` is up to date.
- It runs `xtask/webtest/unrestricted.lit` last, in a state made with `Options::trusted()`, which
  allows every file. The script calls each function that reaches files, most of them with a path
  where nothing is. In a browser, each must give the script its error. Rust's standard library has
  no files there, and some of its functions panic, such as `env::temp_dir`, so a library function
  that called one would end the whole module.
- It exports only `main`, and each call returns the next byte of its report, or 0 after its end.
  The report is a line `run <path>` before each case, then `pass <path>`, `fail <path>: <why>`, or
  `skip <path>: <why>`, with the line feeds and other control characters of `<why>` escaped. The
  page calls `main` until it returns 0, and posts each line to the server.
- Its own tests run natively with `cargo test`, and check that every case passes there, except the
  ones it leaves out.

After the module's cases, the page uses the website's front page as a reader would (ADR-0108: the
website's web apps run in its front page), through `xtask/webtest/reader.js`. Those cases are in
JavaScript, because they check what a browser does. Each runs once in a frame 1200 px wide and once
in one 375 px wide, and [the website](#web-apps-in-the-page) says what they check.

### `xtask`

Build tasks run with `cargo xtask`, written with the standard library alone:

- `cargo xtask coverage` (M0.3): builds the tests with `-C instrument-coverage` in
  `target/coverage/`, runs every test program with `--no-fail-fast`, even after one fails, merges
  the profiles with `llvm-profdata` from the `llvm-tools` component, and reads which lines and
  regions ran from `llvm-cov export`. A region is a span of code that the compiler counts as one
  unit, such as the body of one `if` branch. The command prints each crate's lines and regions,
  then each line and region that no test ran, and exits with status 1 unless the tests ran all of
  them. Stable Rust can't measure branch coverage, so regions stand in for it. Its rules for what
  counts:
  - It counts each crate's files outside its `tests/`, `benches/`, and `examples/` folders, so a
    `#[cfg(test)]` module beside the code counts, and an integration test doesn't. Doc tests don't
    run, because stable Rust can't instrument them.
  - A region counts as covered when any copy of its function ran it. A generic function has a copy
    for each type it is used with, and a library's code is compiled once for its unit tests and
    once for its integration tests. `llvm-cov report` scores a function by its one copy that ran
    the most regions, so a region that only another copy ran shows as missed there. A line counts
    as covered when `llvm-cov`'s view of the whole file, which adds up the counts of every copy,
    shows that it ran.
  - Every `?` is a region of its own, which runs only when it returns an error, so each `?` needs a
    test that makes it return one.
  - A program writes its profile when it ends through C's `exit`, as it does when `main` returns.
    On Windows, `std::process::exit` calls `ExitProcess`, which skips that step, so a binary whose
    code must count there returns its status from `main` (ADR-0078: `lunite` returns from
    `main`), and stops a script whose output fails through its output sink, not with an exit
    (ADR-0079: an output sink may stop the script).
  - On `aarch64-pc-windows-msvc`, the toolchain's `llvm-profdata` merges none of the profiles that
    the target's programs write, so no CI job measures coverage there, and the tests in
    `xtask/tests/coverage.rs` that measure a workspace are left out on it (M3.26).
- `cargo xtask record [script]` (M0.5): runs PUC-Rio Lua 5.5.1 on the reference scripts in
  `tests/conformance/reference/`, or on the one script named, and saves what each prints to
  standard output in a `.out` file beside it, such as `goto.out` for `goto.lua`. It reads the
  interpreter's path from `LUNITE_PUC_LUA`, or finds `lua` on the `PATH`, and refuses an
  interpreter whose `lua -v` doesn't report 5.5.1. Its rules:
  - It runs each script as `lua -E goto.lua` from that folder, so Lua names the chunk `goto.lua`,
    as the twins require. `-E` makes Lua ignore `LUA_INIT`, `LUA_PATH`, and its other
    environment variables, which could change what a script prints, and each script reads an empty
    standard input. Since M3.16, it sets `TZ=UTC`, so a twin's local time is UTC, as the
    conformance runner's state has it (ADR-0068).
  - A named script must be one of the `.lua` files in `tests/conformance/reference/`, so it
    refuses the Lunite script `tests/conformance/goto.lit`.
  - It saves the `.out` files only after Lua has run every script and exited with status 0 each
    time. If any script stops with an error, it saves no `.out` file, and Lua's message appears on
    standard error.
  - It prints one line for each `.out` file, which says whether the file is `new`, `changed`, or
    `unchanged`, and leaves an unchanged file as it is.
- `cargo xtask apps`: builds the WebAssembly module that runs the website's web apps in its front
  page, puts it at `site/apps/lunite.wasm`, where Git ignores it, and prints whether the file is
  new, changed, or unchanged, and its size. It builds in the profile `web` of the root
  `Cargo.toml`, which makes the module small. [The website](#web-apps-in-the-page) says what the
  module does.
- `cargo xtask site`: writes the website's files that come from other files, as
  [the website](#the-website) lists, and prints one line for each, as `record` does. It takes no
  Markdown or HTML that those pages don't use.
- `cargo xtask fuzz [arguments]` (M0.4): builds `lunite-fuzz` and runs it with the arguments
  after `fuzz`, as the section above describes, and exits with its status. Unlike the other tasks,
  it leaves the report to the fuzzer.
- `cargo xtask test --target <triple>` (M3.25): runs the tests on any target in
  [`03-platforms.md`](03-platforms.md#how-tests-run-on-each-target), natively, in the Android
  emulator or on a device, in the iOS simulator, or in a headless browser through the harness
  above, and exits with status 1 unless every test passes.
  [`CONTRIBUTING.md`](../CONTRIBUTING.md#testing-on-other-targets) lists what each target needs
  installed. Its rules:
  - On Linux, Windows, and macOS, it runs
    `cargo test --workspace --locked --no-fail-fast --target <triple>`, which runs every test
    program even after one fails, so that its output names each one that failed, and prints
    whether it passed.
  - On Android and iOS, Cargo builds the test programs without running them, leaving out
    `lunite-cli`, `lunite-dap`, `lunite-lsp`, `lunite-webtest`, and `xtask`, and the
    task runs each one, from its crate's folder, with `CARGO_MANIFEST_DIR` naming that folder. It
    prints `pass` or `fail`, the program's name, and its crate's folder for each, then the counts.
    A test reads `CARGO_MANIFEST_DIR`, `CARGO_TARGET_TMPDIR`, and `CARGO_BIN_EXE_<name>` when it
    runs, and uses the path Cargo fixed when it compiled the test only when the variable isn't
    set, so that the same test finds its files on the host and on a device.
  - For Android, it finds the SDK through `ANDROID_HOME`, and the NDK through `ANDROID_NDK_HOME` or
    as the newest in the SDK's `ndk/` folder. Cargo links with the NDK's `clang` for API level 21,
    the oldest that NDK 28 links for. On the device, the task empties
    `/data/local/tmp/lunite`, copies into it every file and folder at the top of the workspace
    except the target folder and those whose names start with `.`, and copies into its `bin/` the
    test programs and the programs of the binary targets that Cargo built for them, today the
    fuzzer's. Each test program runs with `CARGO_TARGET_TMPDIR` naming the folder's `tmp/` and
    `CARGO_BIN_EXE_<name>` naming each binary's copy, set with `env`, because the shell can't set
    a name such as `CARGO_BIN_EXE_lunite-fuzz`. `adb` reaches the one device attached, or the
    one `ANDROID_SERIAL` names.
  - For iOS, it builds for `aarch64-apple-ios-sim` and runs each program with
    `xcrun simctl spawn`, in the simulator that is running, or the one that
    `LUNITE_IOS_SIMULATOR` names.
  - For the web, it builds `lunite-webtest` in the release profile, and the module of the website's
    web apps as `cargo xtask apps` does. It serves the harness's page, both modules, and the files
    of `site/` from 127.0.0.1 on a port the system picks, and opens the page in the browser that
    `LUNITE_BROWSER` names, or the first it finds on the `PATH`, headless, with a new profile in
    `target/webtest/profile`. It prints each case's line, with the escapes of its reason written
    out, and the counts of cases passed, failed, and skipped. The run fails when a case fails, when
    the module traps, when the browser exits before the page posts the end, and when the browser
    sends nothing for 60 s, the time limit that stops a script that never ends.
- `cargo xtask bench` (M6.8): runs each script in `benches/lua/` on Lunite, and its Lua 5.5 twin in
  `benches/lua/reference/` on PUC-Rio Lua 5.5.1, and prints a table with a row for each script and a
  last row for all of them. Once it has built `lunite`, it takes about two minutes, on a machine
  that does nothing else meanwhile. It needs Linux and two programs: PUC-Rio Lua, which it finds as
  `record` does, and `perf`, Linux's profiler, which notes 4,000 times a second which functions a
  program is in. Linux lets you profile your own programs when
  `/proc/sys/kernel/perf_event_paranoid` holds 2 or less. What the table holds:
  - **Time:** the median of 11 runs of the whole process, and Lunite's as a multiple of PUC-Rio's.
    The two take turns, so that a change in the machine's speed meets both. A script and its twin
    have to print the same, or the task stops. Each of a script's 11 runs in Lunite has a hash seed
    of its own, from 0 to 10, because the seed decides where a table keeps its fields. When two
    fields share a place, finding one of them takes a step more, so `links`, `objects`, and `trees`
    take 21% to 27% longer with some seeds than with others.
  - **Memory:** the most that each process had at once, as Linux counts it.
  - **Counting:** the share of Lunite's time in which it updates reference counts or records
    candidates for the loop collector. ADR-0018 (the loop collector on top of reference counting)
    asks to look at that decision again if this share is above a third.
  - **Collecting:** the share of loop collections, and the longest of them, to about 0.25 ms, the
    time between two samples. Two collections with no sample between them count as one.

  Both shares leave out the time in the system's kernel. Under the table, the task names each script
  that the default limits of a state stop, and the limit (ADR-0030: finite limits unless the host
  asks for others), because then the limit is too low or the script takes more than it should. Every
  other run has no limits.

  To add a benchmark, write a script that takes Lunite between 50 ms and 1 s, and a twin that prints
  the same, and start both with a comment that says what they measure.

## The website

`site/` holds the website, `https://lunite-lang.org/`, as static files. It loads no font, script, or
style from another site, as [`02-dependency-policy.md`](02-dependency-policy.md) asks. One of its
files needs a build and isn't in Git: `apps/lunite.wasm`, the WebAssembly module that runs the web
apps in the front page. To see the website with those apps running, build the module and serve the
folder, for example with Python, and then open `http://127.0.0.1:8000`:

```bash
cargo xtask apps
python3 -m http.server --bind 127.0.0.1 --directory site
```

You can also open `site/index.html` from the disk. The apps then stay pictures, because a browser
doesn't let such a page load the module. Type `index.html` after a folder's address there, such as
`site/faq/`, because the browser lists a folder that it opens from the disk.

The Pages workflow, `.github/workflows/pages.yml`, publishes the folder through GitHub Pages on each
push to `main` that changes it, or the program that runs its web apps. It first runs the site's
tests and builds the module, and publishes nothing when either fails. It doesn't wait for the CI
workflow. To publish `main` again, for example so that the apps run on a newer Lunite, run the
workflow by hand: on GitHub, open the **Actions** tab, choose **Pages**, and then **Run workflow**.
The domain and the Pages source, "GitHub Actions", are in the repository's settings, under
**Pages**.

- **Examples:** the front page shows three web apps whole, each under a page that it serves, and
  the part of a Rust program that runs them. They are the files in `crates/lunite/examples/web/`,
  and `site/apps/` holds the pages. `crates/cli/tests/site.rs` checks that the code on the page is
  the code in those files. It gives each app the forms in its window's `data-forms`, without a
  network, and compares its answer with the page. When one differs, the test writes the real page to
  a file and names it, so read that page before you copy it into `site/apps/`. The test also runs
  the `lunite` command that the page shows, and compares all of its output. To run an app's server,
  run `cargo run --release -p lunite --example web -- crates/lunite/examples/web/todo.lit`, and open
  `http://127.0.0.1:8080`.
- **Benchmarks:** every benchmark on the front page has a bar graph that compares Lunite with Monty,
  Rhai, and mlua, the scripting languages for Rust programs that the owner chose (ADR-0113). A
  measurement of Lunite alone doesn't go there: measure the other three too, or leave it out. A
  table on the page holds every number, and `cargo xtask site` draws a graph from each row, in the
  `<figure>` whose `data-chart` names it. The best language comes first. That is the one with the
  least, or in a row with `data-best="most"`, the one with the most. The graphs are HTML, so a
  reader without JavaScript sees them too.
- **What `compare.py` measures:** `benches/compare.py` writes the table's rows, but for those on AI
  models. It runs each language in a Rust program of its own, in `benches/hosts/`, which it builds
  first. Three of those need crates from crates.io, so no check builds them or runs the script. A
  run that other programs on the machine disturbed doesn't count, and is done again. After a run,
  run `cargo xtask site`, and compare each text that quotes the numbers with them: on the front
  page, in `README.md`, in `site/faq/index.md`, and in `site/llms.txt`. The script measures:
  - what each language adds to a Rust project: the crates in the build of its program, those of
    other projects among them, the lines of code in them, the time of a build from nothing, and the
    size of the program;
  - the time and the memory of 15 of the programs of `benches/lua/`, those that `benches/` has in
    each language, and of an empty script. It stops when two languages give different answers;
  - what a program pays for a state and for a call;
  - the tokens in the code of the 15 programs;
  - the 15 programs on LuaJIT, which mlua can embed too, and on Rhai's optional bytecode engine. The
    page's text gives these times, and no graph shows them.
- **AI models:** the table's last four rows, in `<tbody id="agents">`, hold results of
  [the test on AI models](../experiments/tasks/README.md): how often the models were right in each
  language, on the first try and within five, the tokens in the tasks' solutions, and the price.
  mlua runs Lua 5.5, so that language's results stand for it. `data-planned` in a row holds the
  number of the syntax that M7 builds, whose bar is striped. These rows are written by hand, and
  `xtask/tests/site.rs` compares their graphs with that page.
- **Layout:** each part of a section is as wide as the section, an example's window and its code
  included. Every text has a contrast of at least 4.5 to 1 with what is behind it, and no page is
  wider than the screen. `xtask/webtest/reader.js` checks this in a browser, on the front page, the
  FAQ, and the primer, at the widths of a computer and of a phone. It can't read the colors of a
  picture, so after a change to the first screen, look at its text over the night scene yourself.
- **Versions:** the server lets a browser keep its copy of the style sheet and of the scripts for
  four hours, but of a page for ten minutes. So each page asks for those files by addresses that
  hold their versions, such as `style.css?v=e40c292c`. `cargo xtask site` makes a version from what
  the file holds. Without them, a reader who comes back soon after a publish gets the new page with
  the old style sheet, as happened on 2026-12-29.
- **Files that a command writes:** `cargo xtask site` writes the graphs and the versions into
  `index.html`. It makes `faq/index.html` from `faq/index.md`, `primer/index.html` from the page
  that `lunite primer` prints, `404.html`, and `llms-full.txt`, which holds the text of every page
  in Markdown. Run it after any change to the website or the primer. `xtask/tests/site.rs` fails
  when one of those files is out of date.
- **Search engines and AI models:** most AI models' crawlers run no JavaScript, so everything a page
  says is in its HTML. Each page has a title of at most 60 characters, a description of at most 160,
  its address, a picture for links to it, and structured data in schema.org's vocabulary, which
  names the language, the code, and their author, and holds the FAQ's questions with their answers.
  `robots.txt` lets every crawler read every page, `sitemap.xml` lists them, and `llms.txt`, in the
  form that [llmstxt.org](https://llmstxt.org/) proposes, sums up the language for a model and links
  to its documents in Markdown. The tests in `xtask` check that the addresses agree, that every link
  within the site leads to a file and an anchor, and that the structured answers are the ones the
  page shows. They can't check a date: when a page's text changes, change its `lastmod` in
  `sitemap.xml`.
- **Pictures:** `logo.svg` is a copy of `docs/assets/logo.svg`, and `night.svg` holds the same moon.
  A browser drew the `icon-*.png` files from `logo.svg`, and `social-card.png`, 1200 × 630 px, from
  both.

### Web apps in the page

A reader can use the three web apps in the front page, where Lunite runs as WebAssembly (ADR-0108:
the module is built at each publish, and talks to the page without `unsafe`). Two files do the work:

- **`crates/lunite/examples/web/page.rs`** is the program in the module. It runs an app as the
  server beside it does, with the same limits, and answers the same HTTP requests. `session.rs`
  describes how the page and the program pass text to each other.
- **`site/live.js`** loads the module once a reader comes within a screen of the examples, and
  starts an instance of it for each app. For the app it is the browser and the network: it sends
  what a form asks, goes where the answer says, and shows the page that comes back.

What the page promises:

1. Until the apps run, and in a browser without JavaScript or WebAssembly, each window shows the
   app's saved page from `site/apps/` as a picture, and the text above the examples says so.
2. An app starts with the page in its picture. The forms that lead to that page are in the window's
   `data-forms`, and both the test and `live.js` read them from there.
3. When an app fails or never ends, its window shows the error, as the server does, and **Reload**
   asks for its page again. An app whose module crashes starts again from its first page.
4. Nothing that an app writes can run a script or reach the website's page. The app's page shows in
   a frame with an origin of its own, which may run only one small program from `live.js`.

`crates/cli/tests/site.rs` runs the module's program natively, and compares its answers with the
server's. `xtask/webtest/reader.js` checks all four promises in a browser. It adds an item, ticks
one off, votes, and picks a day. It makes a request that is too long, an app that never ends, a
crash, and an app that tries to run scripts in four ways. After a change to `live.js`, run
`cargo xtask test --target wasm32-unknown-unknown` with Chrome, as CI does, and once more with
`LUNITE_BROWSER=firefox`, because no job of CI runs Firefox.

## The agent skill

`skills/lunite/` holds an Agent Skill, a folder of instructions in an
[open format](https://agentskills.io/specification) that coding agents read when a task calls for it
(ADR-0105: an Agent Skill, kept in this repository). It is for people who write Lunite in their own
projects. The skills in `.claude/skills/` and `.agents/skills/` are for work on this repository.

| File | What it holds |
| :- | :- |
| `SKILL.md` | When to use the skill, the order to work in, the habits from Lua and Python that go wrong, and a whole script |
| `references/library.md` | Every function that a script can call, with its arguments |
| `references/embedding.md` | How a Rust program runs Lunite |
| `.claude-plugin/marketplace.json`, in the repository's root | What Claude Code reads to install the folder, and nothing else, as the plugin `lunite` |

An agent pays for each page in tokens, so `SKILL.md` holds at most 8,000 bytes and each other page
at most 10,000. A page holds what an agent would get wrong without it, and leaves the rest to
`lunite primer`.

`crates/cli/tests/skill.rs` keeps the pages true:

- **Examples:** it runs each one, and compares all of its output with the text after it. The Rust
  example is a doc test of `lunite`, from `SkillDoctests` in `crates/lunite/src/lib.rs`.
- **Habits:** it runs both sides of each row in the two tables. In the first, "Runs without an error,
  and does something else", each side must give the value that the row says. In the second, "Stops
  with an error", the habit must fail and its replacement must run.
- **The library:** it compares the functions that the page lists with those that a script finds, in
  both directions, and checks what a script goes without under `--sandbox`.
- **Installing:** it checks the front matter, the links, and the files that an install copies.

No check covers the rest of the prose, so read it when the language changes.

To try the skill as an agent would, give a model that hasn't seen this repository the folder and the
`lunite` command, and a script to write.

## Automated checks

Every change passes these, locally and in CI, with the same flags:

```bash
cargo fmt --all --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked
RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps --locked
cargo xtask coverage
cargo tree --workspace --edges normal,build,dev --target all --prefix none
```

The last command must list only Lunite's own crates, and CI fails when it lists any other
package. Once M13 lands, `lunite fmt --check` and
`lunite lint` also check every Lunite script in `tests/` and `benches/`, skipping the Lua 5.5
twins in `reference/` folders.

## Continuous integration

CodeQL scans the workflows and the Rust code on every push and pull request to `main`, and once a
week (`.github/workflows/codeql.yml`). It skips `benches/hosts/`, because it would load the
third-party crates there and run their build scripts (ADR-0113). Dependabot proposes each new Rust
release for `rust-toolchain.toml`, and each new release of an action that the workflows use, as a
pull request (`.github/dependabot.yml`).

The CI workflow, `.github/workflows/ci.yml` (M0.6), runs on the same pushes and pull requests. Each
automated check above is a job of its own on `ubuntu-latest`, so a pull request shows which check
failed:

| Job | What it runs |
| :- | :- |
| Format | `cargo fmt --all --check` |
| Clippy | `cargo clippy --workspace --all-targets --locked -- -D warnings` |
| Test | `cargo test --workspace --locked` |
| Documentation | `RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps --locked` |
| Coverage | `cargo xtask coverage` |
| Dependencies | The `cargo tree` command above, and a check that each package it lists is named `lunite`, `lunite-<part>`, or `xtask` and is in this repository |
| Fuzz | `cargo xtask fuzz <target> --seed 0 --seconds 60` for each target that `cargo xtask fuzz --list` prints |

Each job installs the Rust version that `rust-toolchain.toml` pins, with its components, may only
read the repository's contents, and fails if it runs longer than 30 minutes. Every action is pinned
to a full commit hash. A target that checks Lunite's code joins the Fuzz job once it is in
`TARGETS` in `fuzz/src/target.rs`; today those are the `lexer`, `parser`, `compiler`,
`interpreter`, `chunk`, `toml`, `json`, and `metadata` targets.

A job for each other target in [`03-platforms.md`](03-platforms.md#targets) runs
`cargo xtask test --target <triple>` there, or for `aarch64-linux-android` only builds the test
programs, and coverage also runs on Windows and macOS (ADR-0027: six platforms). The Test job
covers `x86_64-unknown-linux-gnu`:

| Job | Runner | What it runs |
| :- | :- | :- |
| Test (`aarch64-unknown-linux-gnu`) | `ubuntu-24.04-arm` | `cargo test` natively |
| Test (`x86_64-pc-windows-msvc`) | `windows-latest` | `cargo test` natively |
| Test (`aarch64-pc-windows-msvc`) | `windows-11-arm` | `cargo test` natively |
| Test (`aarch64-apple-darwin`) | `macos-latest` | `cargo test` natively |
| Test (`x86_64-apple-darwin`) | `macos-15-intel` | `cargo test` natively |
| Test (`x86_64-linux-android`) | `ubuntu-latest` | Each test program in the Android emulator |
| Build (`aarch64-linux-android`) | `ubuntu-latest` | `cargo test --no-run`, with the NDK's linker and the packages a device gets |
| Test (`aarch64-apple-ios-sim`) | `macos-latest` | A build of `lunite` for `aarch64-apple-ios`, then each test program in an iPhone simulator |
| Test (`wasm32-unknown-unknown`) | `ubuntu-latest` | The web harness, with the website's web apps, in headless Google Chrome |
| Coverage (Windows) | `windows-latest` | `cargo xtask coverage` |
| Coverage (macOS) | `macos-latest` | `cargo xtask coverage` |

These jobs run the tests in a debug build. The documents promise a release build a smaller stack for
nested calls, so the Test job and the five jobs that run `cargo test` natively also run that test in
a release build (M6.6):

```bash
cargo test --release --package lunite --test nested_calls --locked
```

The Fuzz job starts from seed 0 each time, so it makes nearly the same inputs on every run. M6.13
adds a workflow that fuzzes each target every night from a new seed. GitHub turns off a scheduled
workflow in a public repository after 60 days without activity there, so the owner turns it on again
after a long break.

The Android jobs install NDK 28.2.13676358 with the SDK's `sdkmanager`. The x86-64 job also installs
the emulator and Google's system image for API level 36 on x86-64, gives the emulator KVM, makes the
virtual device in the folder that `ANDROID_AVD_HOME` names, where `avdmanager` and the emulator both
look, and boots it before the tests run: it prints whether the emulator can use KVM and the virtual
devices it finds, stops when the emulator quits or Android hasn't booted after 10 minutes, and
prints the emulator's log when a step fails. GitHub's AArch64 runners give no KVM, so the AArch64
job only builds the test programs, and the owner runs them on a device before each release
(ADR-0077: build the `aarch64-linux-android` tests in CI without running them), as
[`03-platforms.md`](03-platforms.md#what-each-target-needs) explains. The iOS job boots the first
iPhone simulator that Xcode lists. From M18.6 on, each JIT target also runs the forced pass and a
short differential fuzz run. The owner makes each job required before a merge to `main`. CI never
installs PUC-Rio Lua: it compares against the recorded `.out` files.

## Review checklists

**Every change:**

- The tests came with the code, assert exact results, and pass alone and in any order.
- No test was weakened, skipped, or deleted, and coverage is still 100%.
- The spec, the roadmap, and the status locations agree with the code, as the update map in
  [`CONTRIBUTING.md`](../CONTRIBUTING.md#documentation) lists.

**`unsafe` code:**

- It is inside a module that an accepted decision record allows (ADR-0013).
- Each block has a `// SAFETY:` comment that names the invariant it relies on.
- A test exercises it, and a test checks each invariant it relies on.

**Behavior kept from Lua 5.5:**

- A conformance script and its Lua 5.5 twin cover the change, with output recorded from PUC-Rio
  Lua 5.5.1, and the review reads the two side by side.
- An intended difference from PUC-Rio names its decision record, and its script is in
  `tests/extensions/`.

**The language:**

- The precedence property test in `crates/syntax/tests/expression.rs` still passes.
- [`specs/language.md`](specs/language.md) describes the change, its decision record is accepted,
  and a script in `tests/extensions/` covers it, with output written from the spec.

**Parsers, loaders, and limits:**

- Hostile-input tests cover the new path, a fuzz target reaches it, and each limit has a test one
  past its value.
- A buffer whose size the input decides is checked against the memory limit before it is filled, and
  is allocated with `try_reserve`, or after `Heap::make_room_in_parts`.

**Diagnostics:**

- A new diagnostic takes the next free code, and no code is renamed or reused
  ([`specs/diagnostics.md`](specs/diagnostics.md)).

**Public API:**

- Each public item has a doc comment with an example, and a breaking change names its decision
  record.
