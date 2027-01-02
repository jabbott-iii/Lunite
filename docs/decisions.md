# Decision Log

This log records each significant or hard-to-reverse decision about Lunite as an architecture
decision record (ADR): what was decided, why, and what would change it. Records are numbered in the
order they were made, and an accepted record's decision is never edited: a new record supersedes
it. A record is `Accepted` only when the project's owner made or approved the decision; until then
it is `Proposed`, and no code may depend on it.

The records cite the milestones and tasks of the [roadmap](roadmap.md) by the numbers they have now.
Its table of [old task numbers](roadmap.md#old-task-numbers) gives the older ones.

## ADR-0001 — Branch from Lua 5.5

- **Status:** Accepted; ADR-0023 makes Lunite a language of its own, so PUC-Rio Lua 5.5.1 is the
  reference only for what Lunite keeps from Lua 5.5, through paired scripts, and ADR-0093 ends
  likeness to Lua as a goal
- **Date:** 2026-11-24
- **Context:** Lunite implements an existing Lua version, so scripts written for it run on
  Lunite and its behavior can be checked against a reference. Lua 5.5 was released on
  December 22, 2025, and its current release is 5.5.1, from August 3, 2026, as
  [lua.org's version history](https://www.lua.org/versions.html) lists. The same page says Lua 5.4
  ends at 5.4.9: "There will be no further releases of Lua 5.4." Lua 5.5 adds `global`
  declarations, which make an undeclared name an error inside their scope. That gives Lunite's
  undeclared-variable errors a standard base to build on (ADR-0004).
- **Decision** (the owner chose Lua 5.5 on 2026-11-24): Lunite branches from Lua 5.5. The
  reference is PUC-Rio Lua 5.5.1, the interpreter that Lua's authors at the Pontifical Catholic
  University of Rio de Janeiro (PUC-Rio) publish, and the
  [Lua 5.5 Reference Manual](https://www.lua.org/manual/5.5/). A valid Lua 5.5 script must print
  on Lunite what it prints on PUC-Rio Lua 5.5.1, apart from the differences other records name.
- **Consequences:**
  - Good: the baseline is the current Lua release, which still gets fixes, and its `global`
    declarations match the strict mode Lunite wants.
  - Good: conformance has one reference interpreter to record expected output from.
  - Bad: Lua 5.1 and LuaJIT code that relies on `setfenv`, `module`, or `unpack` as a global doesn't
    run unchanged, and much of the Lua ecosystem targets 5.1.
  - Bad: `global` is a reserved word in 5.5, so a 5.4 script that names a variable `global` doesn't
    parse.
  - Follow-up: the rules in `.claude/rules/`, `CONTRIBUTING.md`, and the issue forms name Lua 5.5
    as the baseline.
- **Alternatives considered:**
  - Lua 5.4: it gets no further releases, and it lacks `global` declarations.
  - Lua 5.1 with LuaJIT's extensions: it is the version most existing Lua code targets, but it
    lacks integers, `goto`, `<close>`, and `global`, and its reference implementation no longer
    changes.
- **Revisit when:** lua.org releases Lua 5.6, or a Lua 5.5 bug-fix release changes the output of
  a conformance script.

## ADR-0002 — Use no third-party code

- **Status:** Accepted; ADR-0081 covers the crates a project's scripts depend on, which this rule
  doesn't, and ADR-0113 makes one exception, to measure other languages for the website
- **Date:** 2026-11-24
- **Context:** Lunite runs scripts its hosts didn't write, so every line of code in it is part
  of its attack surface. A dependency brings in code that its owners can change in any release,
  and a dependency tree grows with each update. The owner set the rule in
  `.claude/rules/dependencies.md`, and [`02-dependency-policy.md`](02-dependency-policy.md) explains
  it for contributors.
- **Decision** (the owner chose no third-party crates at all, dev-dependencies included, on
  2026-11-24): Lunite uses only the Rust toolchain, its standard library, PUC-Rio Lua 5.5 from
  lua.org as the reference for tests, Linux, Git, and GitHub. It uses no third-party crate, even for
  tests, linting, formatting, benchmarks, coverage, or fuzzing. An exception needs its own accepted
  record first.
- **Consequences:**
  - Good: `cargo tree` lists only Lunite's own crates, so a host that embeds Lunite adds no
    one else's code.
  - Good: no update can bring in a package the project didn't review.
  - Bad: Lunite writes its own JSON parser, x86-64 assembler, float formatting, argument parser,
    property-test helper, and fuzzer. [`00-overview.md`](00-overview.md) estimates their size.
  - Bad: tools many Rust projects use, such as cargo-llvm-cov, cargo-mutants, cargo-semver-checks,
    and libFuzzer, are out. The toolchain's `llvm-tools` component stands in for coverage.
- **Alternatives considered:**
  - Allow dev-dependencies only: test tools would still run in CI with access to the source and
    its secrets.
  - Allow a short list of widely used crates: popularity isn't evidence that a crate is safe, and
    the list would grow.
- **Revisit when:** a law, a contract, or a platform requires a specific library, or Lunite needs
  cryptography that the standard library doesn't provide.

## ADR-0003 — Free memory by reference counting, with no garbage collector

- **Status:** Superseded by ADR-0018
- **Date:** 2026-11-24
- **Context:** PUC-Rio Lua frees memory with a tracing garbage collector: it pauses now and then to
  find every value still reachable from the program, and frees the rest. Lunite aims for the
  memory model Rust programs use instead: a value is freed at a known point, and freeing never
  waits for a collector to run. Reference counting does this. Each value counts the references to
  it and is freed when the count reaches zero, the model behind Rust's `Rc`. Reference counting
  can't free a loop of values that refer to each other. Lua code makes such loops often: a recursive
  local function refers to itself, the usual class pattern `Class.__index = Class` points a table at
  itself, and a tree with parent pointers links each child back to its parent.
- **Decision** (the owner chose the first of three options on 2026-11-24):
  - Every value is reference counted, and is freed as soon as its count reaches zero.
  - Every value belongs to one Lua state, so dropping the state frees every value left, loops
    included.
  - A local function's references to itself compile to "the running function" and hold no count,
    so recursion makes no loop.
  - Classes built with Lunite's class syntax (ADR-0007) need no self-reference.
  - The linter reports the loop patterns it can find.
  - Lunite has no collector of any kind, including one that runs only on request.
  - [`specs/memory.md`](specs/memory.md) gives the details.
- **Consequences:**
  - Good: memory is freed at a predictable point, with no collection pauses, and `__gc` finalizers
    run at a predictable point too.
  - Good: the heap needs no `unsafe` code (ADR-0011).
  - Bad: a loop the script builds stays in memory until the state is dropped. A long-running host,
    such as a game that keeps one state for hours, grows if its scripts keep building loops, until
    the state's memory limit stops them.
  - Bad: every copy of a reference updates a count, which costs time on each move between
    registers. The optimizing JIT (M19) removes counts it can prove redundant.
  - Bad: this is an intended difference from PUC-Rio Lua 5.5.1. `collectgarbage("collect")` frees no
    loops, and a `__gc` finalizer may run earlier than in PUC-Rio, or, for a value in a loop, only
    when the state is dropped. Weak tables whose values refer back to their own keys keep both
    alive. Conformance scripts that depend on collection timing go in `tests/extensions/`, with
    output written from the spec.
- **Alternatives considered:**
  - Reference counting plus a loop sweep that runs only when the host or the script asks: it
    frees loops in long-running hosts, but the sweep is a collector, which the owner ruled out.
  - One arena per state, freed only when the state is dropped: allocation is fastest, but memory
    grows with every allocation, so only short scripts could use it.
  - A tracing garbage collector, as PUC-Rio Lua has: it frees loops, but it pauses at times the
    host doesn't choose, and its heap needs `unsafe` code.
- **Revisit when:** a host reports that loops its scripts can't avoid exhaust a state's memory
  limit, or benchmarks in M6.8 show that updating counts costs more than a third of the
  interpreter's run time.

## ADR-0004 — Extend Lua 5.5 as a superset, with strict checks turned on per chunk

- **Status:** Superseded by ADR-0023, which keeps strict mode turned on per chunk
- **Date:** 2026-11-24
- **Context:** Lunite adds optional types, classes, compound assignment and `++`, arity
  enforcement, and undeclared-variable errors to Lua 5.5. The new syntax is a syntax error in
  Lua 5.5 today, so accepting it changes no valid script. The two checks are different: Lua 5.5
  lets a caller pass any number of arguments and lets code read any global, so turning the checks
  on changes how valid scripts run.
- **Decision** (the owner chose the first of three options on 2026-11-24): Lunite's language is
  a superset of Lua 5.5. Every valid Lua 5.5 script runs unchanged, and the new syntax works in
  every chunk. Arity enforcement and undeclared-variable errors, together called strict mode, are
  off unless the host turns them on for a chunk or the chunk turns them on with a directive
  (ADR-0008).
- **Consequences:**
  - Good: conformance with PUC-Rio Lua 5.5.1 stays a hard promise, and existing Lua code runs
    without changes.
  - Good: a project can move to strict mode one file at a time.
  - Bad: a file that uses Lunite's syntax doesn't run on PUC-Rio Lua, so the repository's
    conformance scripts can't use it.
  - Bad: every new token and keyword must be checked against valid Lua 5.5, which a property
    test does, in the task that adds the first of them.
- **Alternatives considered:**
  - Strict by default, with a Lua 5.5 mode to opt into: existing code would fail until it opted
    out.
  - A separate dialect with no promise to run Lua 5.5 scripts: it would lose the reference
    interpreter that conformance tests compare against.
- **Revisit when:** a future Lua release adds syntax that conflicts with one of Lunite's
  extensions.

## ADR-0005 — Add `++` and compound assignment, but no `--` or XOR-assign

- **Status:** Superseded by ADR-0023
- **Date:** 2026-11-24
- **Context:** C, Java, and JavaScript programmers expect `x += 1` and `x++`. In Lua, `--` starts a
  comment, so `x--` can't mean "decrement" without breaking every comment written after code on a
  line. Lua also uses `~=` for "not equal", so it can't mean XOR-assign.
- **Decision** (the owner chose the first of three options on 2026-11-24): Lunite adds `x++` and
  the compound assignments `+=`, `-=`, `*=`, `/=`, `//=`, `%=`, `^=`, `..=`, `&=`, `|=`, `<<=`, and
  `>>=`. Decrement is written `x -= 1`, and there is no XOR-assign. Each is a statement, like Lua's
  own assignment, and none is an expression.
- **Consequences:**
  - Good: comments and `~=` keep their Lua meaning, so the superset promise (ADR-0004) holds.
  - Good: because they are statements, `a[i++] = b` can't be written, which removes the
    order-of-evaluation puzzles C has.
  - Bad: `++` has no matching decrement, which surprises C programmers.
- **Alternatives considered:**
  - Compound assignment only: symmetric, but drops the increment that loops use most.
  - `++` and `--`, with a new comment marker in Lunite files: it breaks every existing Lua file.
- **Revisit when:** a future Lua release gives `++` or a compound operator a meaning of its own.

## ADR-0006 — Write optional types inline, check them before run, and use them only as guarded hints

- **Status:** Accepted; under ADR-0023, plain Lua 5.5 files no longer parse as Lunite, so the
  LuaCATS annotations it reads serve code ported from Lua 5.5, and ADR-0096 drops them
- **Date:** 2026-11-24
- **Context:** Optional types let a program declare what kind of value a variable holds, so a tool
  can report mistakes before the program runs. Untyped code keeps working, which is the "optional"
  part: this is gradual typing. Types can be written in new syntax or in comments, and a runtime
  can check them on every call or not at all.
- **Decision** (the owner chose the first of three options on 2026-11-24):
  - Types are written inline, as in `local x: number` and `function f(a: number): string`, the form
    that Luau and TypeScript use.
  - The type checker reports type errors before a script runs, and it also reads LuaCATS
    annotations in comments, such as `---@param`, so plain Lua 5.5 files get checked too.
  - The compiler drops the annotations, so they don't change what a script does.
  - The JIT may use them as hints, but checks each one with a guard before relying on it, and never
    trusts a type for memory safety.
  - [`specs/language.md`](specs/language.md) gives the syntax, and [`specs/types.md`](specs/types.md)
    the type system.
- **Consequences:**
  - Good: types cost nothing at run time, and a wrong annotation can't crash the VM.
  - Good: the language server (M15) uses the types for completion.
  - Bad: a value from untyped code can still break a typed function at run time, because nothing
    checks types when a function is called.
- **Alternatives considered:**
  - LuaCATS comments only: every file stays valid Lua 5.5, but types are wordier to write.
  - Inline types also checked on every call: it catches untyped callers, at a cost on every typed
    call.
- **Revisit when:** users report bugs that a runtime check on typed function boundaries would have
  caught, often enough to be worth that check's measured cost.

## ADR-0007 — Add classes as a declaration with a fixed field layout

- **Status:** Superseded in part by ADR-0094, before it was accepted: `type` declares a type, not
  `class`. ADR-0106 keeps its fixed field layout, without inheritance, and M7.3 builds it
- **Date:** 2026-11-24
- **Context:** Lua has no classes. Programs build them from tables and metatables, usually with
  `Class.__index = Class`, a table that refers to itself, which reference counting alone can't free,
  so only the loop collector (ADR-0018) frees it. Every library builds classes a little differently,
  so tools can't tell what fields an object has. A class declaration in the language fixes both
  problems.
- **Decision:** Lunite adds a `class` declaration with fields, methods, single inheritance with
  `extends`, a constructor named `new`, and `super` calls, as
  [`specs/language.md`](specs/language.md) describes. `class` is a keyword only at the start of a
  statement and followed by a name, so a function named `class` keeps working.
  - Each class is a runtime object, and calling it creates an instance.
  - Each instance refers to its class with a counted reference, and nothing refers back, so no loop
    forms.
  - Each class declares its fields, so instances have a fixed layout. The JIT can then read a field
    at a known offset after one check of the instance's class, and the type checker knows every
    field.
- **Consequences:**
  - Good: classes make no reference loops, so an instance is freed as soon as it's dropped, without
    waiting for the loop collector, and tools see the full shape of every class.
  - Good: field access on an instance can be faster than a table lookup.
  - Bad: instances aren't plain tables, so code that calls `pairs` or `rawget` on an instance needs
    the rules in the spec.
  - Bad: the class syntax is the largest extension to the grammar.
- **Alternatives considered:**
  - A standard library function such as `class("Name")`: no new syntax, but tools can't see the
    shape, and the result is still a table that refers to itself.
  - Classes as plain tables with generated metatables: compatible with `pairs`, but every instance
    lookup stays a hash lookup, and the self-reference stays.
- **Revisit when:** the owner accepts or changes this record, which the task on classes needs first.

## ADR-0008 — Turn strict mode on with `--!strict` or a host option

- **Status:** Superseded by ADR-0086, which keeps the two checks and applies them to every chunk
- **Date:** 2026-11-24
- **Context:** ADR-0004, and ADR-0023 after it, make arity enforcement and undeclared-variable
  errors opt-in per chunk, by the host or by a directive in the file. Lua 5.5's `global`
  declarations already make an undeclared name an error inside their scope: a chunk that starts
  with `global none` may use only the names it declares.
- **Decision:**
  - A chunk turns strict mode on with a first line of `--!strict`. It is a comment, so a tool that
    doesn't know the directive reads an ordinary comment.
  - A host turns it on with an option when it loads a chunk, and can turn on either check alone.
  - Undeclared-variable errors work as if the chunk started with a `global` declaration that lists
    only the names the host registered. Using any other free name without declaring it is a
    compile-time error.
  - Arity enforcement makes a function compiled in strict mode raise an error when it's called with
    more or fewer arguments than its parameters. It counts `self` for methods, and doesn't count
    parameters marked optional with `?` or a vararg `...`. The check runs in the called function,
    so it holds whoever calls it.
  - [`specs/language.md`](specs/language.md) gives the details.
- **Consequences:**
  - Good: turning strict mode on or off changes one line and no code.
  - Good: undeclared-variable errors reuse Lua 5.5's own rules, so they need no new semantics.
  - Bad: arity enforcement adds a comparison to each call of a strict function.
- **Alternatives considered:**
  - A pragma statement such as `strict()`: it runs as code, so it can't change how the chunk
    compiles.
  - A file extension such as `.flua`: it ties behavior to file names, which hosts that load
    scripts from strings don't have.
- **Revisit when:** the owner accepts or changes this record, which M8.3 needs first.

## ADR-0009 — Use one parser for the compiler and the tools

- **Status:** Accepted; the owner accepted it on 2026-11-25
- **Date:** 2026-11-24
- **Context:** The compiler needs a fast parse of valid code. The formatter, linter, type checker,
  and language server need every comment and space, and a useful tree even for code that is still
  being typed. Two parsers would drift apart, and the tools would accept code the compiler rejects.
- **Decision:** `lunite-syntax` has one parser, which emits a stream of events: start a node,
  add a token, finish a node, report an error. Two consumers build from the same events:
  - a lossless syntax tree, which keeps every byte of the source and marks errors in place, for
    the tools;
  - a compact tree of the valid program, for the compiler.
  [`specs/syntax.md`](specs/syntax.md) gives the details.
- **Consequences:**
  - Good: the compiler and the tools agree on every program by construction.
  - Good: the parser recovers from errors once, for every tool.
  - Bad: the event stream adds a layer that a parser written only for the compiler wouldn't need.
- **Alternatives considered:**
  - A single-pass compiler like PUC-Rio's, plus a separate tool parser: faster to start, but two
    grammars to keep in agreement.
  - One lossless tree for everything: simpler, but `load` would build a heavy tree for every chunk
    at run time.
- **Revisit when:** benchmarks show that parsing through events makes `load` more than 20% slower
  than a direct parser would.

## ADR-0010 — Run Lunite's own register bytecode, and verify precompiled chunks

- **Status:** Accepted; the owner accepted it on 2026-11-30
- **Date:** 2026-11-24
- **Context:** PUC-Rio Lua compiles source to a register-based bytecode and can save it as a
  precompiled chunk with `string.dump`. Its format changes between releases and fits its own VM.
  Lunite's VM, its reference counting (ADR-0018), and its extensions need instructions PUC-Rio's
  format lacks. A precompiled chunk is untrusted input: a crafted one can point a register or a jump
  anywhere.
- **Decision:** Lunite compiles to a register-based bytecode of its own, defined in
  `lunite-bytecode`. `string.dump` writes Lunite's format, and `load` reads only that format.
  Loading a precompiled chunk is off unless the host turns it on (ADR-0014), and a verifier checks
  every register, constant, upvalue, and jump target before the chunk runs. The JIT relies on the
  verifier's checks, so the verifier is part of the safety argument.
- **Consequences:**
  - Good: the bytecode fits the VM, and a crafted chunk is rejected before it runs.
  - Bad: chunks compiled by PUC-Rio's `luac` don't load in Lunite. This is an intended difference
    from PUC-Rio Lua 5.5.1.
- **Alternatives considered:**
  - PUC-Rio's format: it would load `luac` output, but the VM would inherit a format built for
    another design, and it changes with each release.
  - No precompiled chunks at all: safer still, but hosts that ship compiled scripts lose startup
    time.
- **Revisit when:** a host needs to load chunks compiled by PUC-Rio's `luac`.

## ADR-0011 — Keep the heap in safe Rust, with generational handles

- **Status:** Accepted; the owner accepted it on 2026-11-30
- **Date:** 2026-11-24
- **Context:** A heap built from raw pointers needs `unsafe` code, and a reference-counting bug in
  it can read freed memory. ADR-0018 frees values by count and frees loops with a collector, so a
  bug that frees too early is the worst failure the heap can have.
- **Decision:** Each Lua state keeps its values in arenas: one growable array of slots for each
  kind of object, such as tables, strings, and closures. A reference to a value is a handle: the
  slot's index plus a generation number that changes each time the slot is reused. A stale handle,
  one whose generation doesn't match, is detected and raises an internal error instead of reading
  another value. The heap uses no `unsafe` code. [`specs/memory.md`](specs/memory.md) gives the
  details.
- **Consequences:**
  - Good: a counting bug can leak memory or raise an internal error, but never read freed memory.
  - Good: dropping the state drops the arenas, which frees everything left at once.
  - Good: the loop collector walks objects in slot order, which is the same on every run, so it
    frees and finalizes in a fixed order (ADR-0018).
  - Bad: each access checks an index and a generation, which costs time that raw pointers wouldn't.
    The JIT removes checks it can prove.
- **Alternatives considered:**
  - Raw pointers with `unsafe`: faster, but a counting bug becomes a memory-safety bug.
  - `Rc<RefCell<T>>` from the standard library: safe, but each value is its own allocation, and
    dropping the state doesn't free loops.
- **Revisit when:** benchmarks show that handle checks cost more than 10% of the interpreter's run
  time after the JIT removes the ones it can.

## ADR-0012 — Build a method JIT for x86-64 and AArch64 with assemblers of Lunite's own

- **Status:** Proposed; ADR-0114 has the owner decide it from M6.8's measurements of the interpreter
- **Date:** 2026-11-24
- **Context:** A just-in-time (JIT) compiler turns hot bytecode into machine code while the program
  runs. There are two common designs:
  - A method JIT compiles whole functions.
  - A tracing JIT, like LuaJIT's, records the path a loop takes and compiles that path.
  Tracing JITs reach high speeds on loops, but they are harder to make correct and to debug. ADR-0002
  rules out assembler libraries, so Lunite writes its own encoders. ADR-0027 asks for a JIT on
  every platform that allows one: Linux, Windows, macOS, and Android, on x86-64 and AArch64.
- **Decision:** Lunite's JIT works in tiers:
  - The interpreter counts calls and loop iterations.
  - A hot function goes to a baseline tier, which translates each instruction into machine code,
    with guards on the types it has seen (M17).
  - A later optimizing tier builds a static single assignment (SSA) form of the function and
    optimizes it (M19).
  - When a guard fails, generated code exits to the interpreter at the same instruction, so the
    interpreter is always the reference.
  - Two backends: x86-64, with the System V calling convention on Linux, macOS, and Android and
    the Windows x64 convention on Windows; and AArch64, with the AArch64 procedure call standard
    and Apple's and Microsoft's variants of it. x86-64 on Linux comes first (M17), and the rest in
    M18.
  [`specs/jit.md`](specs/jit.md) gives the details.
- **Consequences:**
  - Good: each tier can be tested against the interpreter on the same scripts.
  - Good: a method JIT handles code without loops, such as callbacks, as well as loops.
  - Bad: each encoder is a large piece of work, which the overview sizes as L for x86-64, and the
    AArch64 backend repeats the baseline tier's templates for a second instruction set.
  - Bad: peak loop speed may stay below LuaJIT's.
- **Alternatives considered:**
  - A tracing JIT: faster on loops, harder to build correctly.
  - No JIT, only a fast interpreter: safer, but it misses the project's performance goal.
- **Revisit when:** benchmarks after M19 show the JIT missing its budget on loop-heavy scripts.

## ADR-0013 — Allow `unsafe` only in the JIT's memory and entry modules

- **Status:** Proposed; ADR-0114 has the owner decide it from M6.8's measurements of the interpreter
- **Date:** 2026-11-24
- **Context:** The unsafe policy in `.claude/rules/rust.md` forbids `unsafe` in every crate until an
  accepted record names the crate, its modules, and the invariants its `unsafe` code relies on.
  Running generated machine code needs `unsafe`: Lunite must map memory, make it executable, and
  call into it. With the heap in safe Rust (ADR-0011), nothing else needs it.
- **Decision:** Only `lunite-jit` may use `unsafe`, and only in two modules:
  - `jit::memory` maps, protects, and unmaps executable memory with each operating system's own
    calls (ADR-0027: a JIT on Linux, Windows, macOS, and Android), declared in `extern` blocks
    against the libraries the standard library already links:
    - Linux and Android: `mmap`, `mprotect`, and `munmap`;
    - Windows: `VirtualAlloc`, `VirtualProtect`, `VirtualFree`, `FlushInstructionCache`, and
      `RtlAddFunctionTable` for the unwind tables of generated code;
    - macOS: `mmap` with `MAP_JIT`, `munmap`, `sys_icache_invalidate`, and, on AArch64,
      `pthread_jit_write_protect_np`.
    On Linux and Android for AArch64, it also flushes the instruction cache with the AArch64 cache
    maintenance instructions, through inline assembly, because no system call does.
  - `jit::entry` calls generated code.
  The code relies on these invariants:
  1. A page is writable or executable, never both (W^X). On macOS for AArch64, where `MAP_JIT`
     memory is both to the system, `pthread_jit_write_protect_np` keeps each thread on one side,
     and no thread runs code from memory it can write.
  2. Generated code runs only from a buffer that `jit::memory` finalized, and the buffer lives as
     long as any function or frame refers to it.
  3. Generated code reads and writes VM state only through `#[repr(C)]` layouts that `lunite-vm`
     exports, and tests check each layout's size and field offsets.
  4. Generated code checks each value's type and each index before using it, and exits to the
     interpreter when a check fails, unless the bytecode verifier (ADR-0010) already proved the
     fact.
  5. Generated code reloads every arena address after any operation that can allocate or free.
  6. At every exit to the interpreter, and at every safe point where the loop collector can run,
     reference counts match what the interpreter would hold (ADR-0018).
  7. On AArch64, every byte of a buffer reaches the instruction cache before the buffer first
     runs.
- **Consequences:**
  - Good: one crate, two modules, and seven invariants hold all of Lunite's `unsafe` code.
  - Bad: generated code itself can't be checked by the Rust compiler. Differential tests, which run
    each script interpreted and with the JIT forced on, and fuzzing stand in (M17.8).
  - Follow-up: `lunite-jit` repeats the workspace lints with `unsafe_code` at `deny`, and each
    `unsafe` block allows it locally, with its `// SAFETY:` comment.
- **Alternatives considered:**
  - Inline assembly system calls instead of `extern "C"`: no reliance on the C library, but more
    `unsafe` code to review.
  - No JIT: no `unsafe` at all, but no machine code either (ADR-0012).
- **Revisit when:** another crate needs `unsafe`, or a new platform needs other system calls.

## ADR-0014 — Make the VM the sandbox

- **Status:** Accepted; the owner accepted it on 2026-12-04 for M3.5, and ADR-0059 settles what
  runs after a limit stops a call; ADR-0100 adds a limit on output
- **Date:** 2026-11-24
- **Context:** Hosts run scripts they didn't write, such as game mods and user plugins. A script
  must not reach files, processes, or the host's memory unless the host allows it, and must not
  hang the host or exhaust its memory.
- **Decision:**
  - A host picks each state's libraries from an allowlist. `io`, `os`, `debug`, `package`,
    `string.dump`, and loading precompiled chunks are off unless the host turns them on.
  - The VM enforces limits on memory, instructions run, call depth, and the size of strings and
    tables. It counts work inside long library calls too, such as `string.rep` and `string.find`.
  - A limit stops the script and returns an error to the host, which `pcall` can't catch.
  - [`specs/sandbox.md`](specs/sandbox.md) gives the details.
- **Consequences:**
  - Good: a host can run untrusted code without an operating system sandbox, and a hostile script
    can only end with an error.
  - Bad: counting work inside library calls adds a cost to them.
  - Bad: a limit that `pcall` can't catch is a difference from PUC-Rio Lua, where running out of
    memory raises a catchable error. It applies only to limits the host sets.
- **Alternatives considered:**
  - Rely on the operating system, such as separate processes or seccomp: strong, but heavy for
    hosts that run many small scripts, and not portable.
  - Let `pcall` catch limit errors: a script could catch the error and keep running.
- **Revisit when:** the owner accepts or changes this record, which M3.5 needs first.

## ADR-0015 — Support editors through language and debug servers of Lunite's own

- **Status:** Proposed
- **Date:** 2026-11-24
- **Context:** Auto complete and debugging happen in editors. The Language Server Protocol (LSP)
  and the Debug Adapter Protocol (DAP) let one server work with many editors, such as Neovim,
  Helix, Emacs, Zed, and Visual Studio Code. Both protocols exchange JSON messages. ADR-0002 rules
  out JSON and protocol crates.
- **Decision:** `lunite lsp` and `lunite dap` serve the two protocols over standard input and
  output. They are built on `lunite-json`, which parses and writes JSON and frames protocol
  messages. A host that embeds Lunite can also serve the debug protocol over a local TCP
  connection, so a developer can debug scripts inside a running host.
- **Consequences:**
  - Good: every editor with a built-in LSP or DAP client works with no plugin.
  - Bad: Visual Studio Code needs an extension to start a language server, and its usual client
    library is a third-party npm package, so a VS Code extension waits for a decision (see the
    roadmap's backlog).
- **Alternatives considered:**
  - Editor-specific plugins: one per editor, each in another language.
- **Revisit when:** the owner decides to publish a VS Code extension.

## ADR-0016 — Configure the tools with a data-only Lua file

- **Status:** Superseded by ADR-0038, which replaces this file with the `[lints]` and `[tools]`
  tables of the TOML package manifest, `Lunite.toml`, as the owner chose on 2026-11-25 and
  accepted on 2026-12-19; under ADR-0082, `Lunite.toml` holds those two tables alone
- **Date:** 2026-11-24
- **Context:** The linter, formatter, type checker, and SAST tool (static application security
  testing, which finds security problems in source code without running it) need per-project
  settings. TOML, the format Cargo uses, would need a parser of Lunite's own (ADR-0002). Lua
  tools such as luacheck already use Lua files for settings, and Lunite has a Lua parser.
- **Decision:** The tools read `.lunite.lua` at the project root. Its one statement is
  `return { ... }`, built only from table constructors, strings, numbers, and booleans. The tools
  parse it and never run it, so it can't execute code.
  [`specs/diagnostics.md`](specs/diagnostics.md) lists the settings.
- **Consequences:**
  - Good: no second parser, and Lua users read the file as Lua.
  - Bad: the file can't compute values, such as a path built from an environment variable.
- **Alternatives considered:**
  - TOML: familiar from Cargo, but it needs its own parser.
  - A Lua file that runs in a sandbox: it could compute values, but running a configuration file
    is a security risk in a security tool.
- **Revisit when:** users ask for a computed setting that a static table can't express.

## ADR-0017 — Provide no Lua C API

- **Status:** Proposed
- **Date:** 2026-11-24
- **Context:** PUC-Rio Lua is embedded in C programs through its C API (`lua.h`), and C modules for
  it are built against that API. Supporting it would mean `extern "C"` functions that take raw
  pointers from C code, which needs `unsafe`, and a stack-based interface that doesn't fit
  reference counting.
- **Decision:** Lunite has a Rust embedding API only, in the `lunite` crate. C modules built
  for PUC-Rio Lua don't load, `package.loadlib` returns an error, and `package.cpath` has no
  searcher.
- **Consequences:**
  - Good: no `unsafe` code at the host boundary, and an API that can hold Rust's guarantees.
  - Bad: C and C++ hosts can't embed Lunite, and Lua libraries written in C, such as LuaSocket
    and LuaFileSystem, don't load.
- **Alternatives considered:**
  - The full Lua C API: the whole C ecosystem, at the cost of `unsafe` code at every call.
- **Revisit when:** a C or C++ host asks to embed Lunite.

## ADR-0018 — Free loops with a deterministic collector on top of reference counting

- **Status:** Accepted; ADR-0021 adds that bytes count by fixed charges, alike on every target,
  and that a collection's finalizers run in the call that ran it
- **Date:** 2026-11-24
- **Context:** ADR-0003 freed memory by reference counting alone and left reference loops in memory
  until their state was dropped. Lua code makes loops often: `Class.__index = Class`, trees with
  parent pointers, doubly linked lists, and coroutines that refer to themselves. A long-running
  host, such as a game or a server that keeps one state for hours, would grow without bound. On
  2026-11-24 the owner asked for a deterministic garbage collector instead. Here, deterministic
  means the collector runs at points the program itself fixes, never on a timer or on another
  thread, so the same run frees the same values in the same order every time. That matters for
  tests, for replays, and for games that keep several machines in lockstep.
- **Decision** (the owner chose reference counting plus a loop collector, run by allocation count
  and on request, the first of two options for each, on 2026-11-24):
  - Every value is still reference counted, and is freed as soon as its count reaches zero.
  - A loop collector frees the values that only loops keep alive. It uses trial deletion, the
    synchronous cycle collection of Bacon and Rajan's "Concurrent Cycle Collection in Reference
    Counted Systems" (2001). A value whose count drops to a number above zero may now be part of an
    unreachable loop, so it becomes a candidate. The collector subtracts the references among the
    candidates and everything they reach, restores whatever something outside still points to, and
    frees the rest.
  - The collector needs no list of roots: registers, the registry, and values the host holds all
    keep counts, so whatever they reach survives.
  - It runs only at safe points, at two kinds of time: when the bytes allocated since its last run
    pass a threshold the host sets, and when a script calls `collectgarbage()` or the host calls
    `Lua::collect`. `collectgarbage("stop")` turns the automatic runs off.
  - Given the same script, inputs, host calls, options, and hash seed, every collection runs after
    the same instruction, and frees and finalizes the same values in the same order. This holds
    interpreted and with the JIT, because only Lua heap bytes count toward the threshold.
  - A local function's references to itself still compile to "the running function", and classes
    (ADR-0007) still need no self-reference, so the commonest loops never reach the collector.
  - [`specs/memory.md`](specs/memory.md) gives the details.
- **Consequences:**
  - Good: loops are freed, so long-running hosts stay within a steady amount of memory.
  - Good: `collectgarbage()` frees what scripts expect it to free, so fewer scripts differ from
    PUC-Rio Lua 5.5.1, and weak tables, ephemerons included, behave as §2.5.4 of the manual says.
  - Good: most values are still freed the moment their last reference goes, and every free happens
    at a point the program fixes.
  - Good: the heap stays safe Rust (ADR-0011), and the JIT needs no write barriers, the extra code a
    tracing collector adds to every store.
  - Bad: a collection pauses the script for time that grows with the number of candidates and the
    values they reach. A host that can't accept that turns automatic runs off and collects between
    frames.
  - Bad: every decrement that leaves a count above zero records a candidate, on top of the cost of
    counting (M6.8 measures both).
  - Bad: values outside loops are still freed earlier than PUC-Rio frees them, so a script that
    observes `__gc` or weak tables without calling `collectgarbage()` can differ; those scripts go
    in `tests/extensions/`.
  - Follow-up: M2.12 builds the collector; M3.1 adds `Lua::collect` and the collector's options;
    M3.5 runs a collection before a memory limit stops a script; M17.8 checks that the JIT
    collects at the same points as the interpreter.
- **Alternatives considered:**
  - A tracing collector with no reference counting, like PUC-Rio's, scheduled by allocation count:
    the closest match to PUC-Rio's `__gc` timing, but nothing is freed the moment its last reference
    goes, and the VM and the JIT need write barriers.
  - A collector that runs only on request: the host chooses every pause, but loops grow until it
    asks.
  - Reference counting alone (ADR-0003): no pauses, but loops stay until the state is dropped.
- **Revisit when:** a host measures a collection pause above the budget in
  [`00-overview.md`](00-overview.md#budgets) that scheduling collections can't avoid, or M6.8 shows
  counting and candidate tracking together cost more than a third of the interpreter's run time.

## ADR-0019 — Print object IDs, never memory addresses

- **Status:** Accepted
- **Date:** 2026-11-24
- **Context:** PUC-Rio Lua prints an object's memory address wherever it names an object:
  `tostring({})` gives something like `table: 0x5581f1a3c2a0`, and `string.format("%p", t)` and
  `debug.upvalueid` expose addresses too. An address tells a script where the host's memory is.
  That weakens address space layout randomization (ASLR), the operating system's defense of placing
  memory at unpredictable addresses, and helps an attacker exploit any memory bug in the host.
  Addresses also change from run to run, so output that contains one can't repeat, which breaks the
  determinism ADR-0018 promises and keeps such output out of tests. Lunite's values are handles
  into arenas, not pointers (ADR-0011, proposed), so it has no reason to print addresses at all.
- **Decision** (the owner chose IDs instead of addresses on 2026-11-24):
  - Every object that Lua code can name, such as a table, a function, a thread, a userdata, or a
    string, gets a per-state ID: a positive integer from a counter that starts at 1, assigned the
    first time something asks for the object's ID.
  - An ID is never reused in its state, even after its object is freed.
  - `tostring` and `print` show the ID where PUC-Rio shows an address, as in `table: #42`.
    `string.format("%p")` prints the ID, and `debug.upvalueid` returns an upvalue's ID as an
    integer. The debugger shows the same IDs.
  - No output Lunite produces contains a memory address.
  - [`specs/memory.md`](specs/memory.md#object-ids) says how IDs are assigned, and
    [`specs/stdlib.md`](specs/stdlib.md#object-ids-in-output) gives the exact formats.
- **Consequences:**
  - Good: a script learns nothing about the host's memory layout from anything it prints or
    computes.
  - Good: with a fixed hash seed, output that names objects repeats exactly, interpreted and
    compiled, so tests can check it.
  - Good: two objects never print alike within a state, while PUC-Rio can reuse an address after
    collecting the first object.
  - Bad: this is an intended difference from PUC-Rio Lua 5.5.1. Code that parses hexadecimal out of
    `tostring`'s result, or expects `debug.upvalueid` to return a light userdata, behaves
    differently.
  - Bad: each object that has been given an ID costs an entry in a side table until it is freed.
  - Follow-up: M2.17 assigns IDs and prints them from `tostring`, M3.8 from `%p`, M3.16 for file
    handles, M3.19 from `debug.upvalueid`, and M16.3 in the debugger.
- **Alternatives considered:**
  - Print addresses, as PUC-Rio does: compatible, but it leaks the memory layout and never repeats.
  - Print the handle's slot index and generation: no address, but it reveals how the heap is laid
    out, and the same slot prints alike once its generation wraps.
  - Print the ID in hexadecimal with a `0x` prefix: code that parses addresses keeps working, but
    the output would pass for an address and mislead readers.
- **Revisit when:** a widely used Lua library breaks on Lunite because it parses `tostring`'s
  output.

## ADR-0020 — Bound the probe steps of table operations, and hash reference keys by handle

- **Status:** Accepted; on 2026-11-24 the owner chose counting over a cap for the bound, which
  [`specs/vm.md`](specs/vm.md#tables) records; ADR-0043 extends the counting to the string intern
  table
- **Date:** 2026-11-24
- **Context:**
  - A table's hash part uses open addressing on the state's hash seed
    ([`specs/vm.md`](specs/vm.md#tables)). Keys chosen to land on the same slots make each lookup
    walk a long chain, checking one slot per probe step, so inserting n of them takes on the order
    of n² probe steps. This attack is called hash flooding.
  - By default the seed comes from the standard library's `RandomState`, so a script can't predict
    collisions ([`specs/sandbox.md`](specs/sandbox.md#isolation)). A host that needs runs to repeat
    fixes the seed with `Options::hash_seed` ([`specs/lunite.md`](specs/lunite.md)), and then
    the defense is gone: under a seed known in advance, a script, or data that a script uses as
    keys, can make one table operation run for seconds.
  - The instruction limit counts bytecode instructions and the work units inside library calls, but
    not the probe steps inside one instruction ([`specs/sandbox.md`](specs/sandbox.md#limits)), so
    it never sees that stall.
  - The specs don't say how a table, a function, a thread, or a userdata used as a key is hashed.
    PUC-Rio Lua hashes them by address, so the order in which `pairs` visits them changes between
    runs whatever the seed. ADR-0018 and ADR-0019 promise runs that repeat exactly under a fixed
    hash seed.
  - [Nadir](https://github.com/jabbott-iii/Nadir), a game engine that embeds Lunite, needs both.
    Its ADR-0080 sets each state's seed from the game's seed, so that recordings replay, and asks
    Lunite to bound probe steps and to hash reference keys by handle.
- **Decision** (the owner chose both points on 2026-11-24, with Nadir's ADR-0080):
  - **Bounded probes.** No set of keys, under any seed, makes one table operation run long. Either
    each probe step past the first counts as one work unit against the instruction limit, as
    library work already does, or a probe's steps are capped, with a fallback that keeps lookups
    bounded when keys share a full hash. M2.4 decides which before work starts, and records it in
    [`specs/vm.md`](specs/vm.md#tables).
  - **Reference keys hashed by handle.** A table, a function, a thread, or a userdata used as a key
    is hashed from its handle (its slot and generation, [`specs/memory.md`](specs/memory.md)) mixed
    with the state's seed, never from an address. Slots are reused in a fixed order (ADR-0018), so
    the same script, inputs, host calls, options, and seed give the same handles and the same
    `pairs` order.
- **Consequences:**
  - Good: under a fixed seed, `pairs` visits every kind of key in the same order in every run, so a
    host that replays runs, or keeps machines in lockstep, can use `Options::hash_seed`.
  - Good: a host that fixes the seed doesn't open itself to hash flooding.
  - Bad: counting gives no bound to a host that sets no instruction limit, and stops a script that
    PUC-Rio would run slowly to its end; a cap needs a fallback structure, more memory, and more
    code in every table operation.
  - Bad: the order of reference keys depends on how the state reused its slots, so a script that
    allocates differently gets another order, as strings do under another seed.
  - Follow-up: M2.3 takes a seed from its caller; M2.4 hashes reference keys by handle, builds the
    bound, and decides between counting and a cap; M3.1 passes `Options::hash_seed` through; M3.5
    tests the bound against a crafted set of keys if M2.4 chose counting.
- **Alternatives considered:**
  - Leave probes unbounded and rely on the random seed: a host that fixes the seed loses the
    defense.
  - Hash reference keys by their object IDs (ADR-0019): stable, but every key would need an ID and
    its entry in the side table.
  - Tables that keep their keys in the order they were added, as Python's dictionaries do: a stable
    order whatever the seed, but a larger redesign of tables. Nadir chose a fixed seed instead.
- **Revisit when:** a host reports a table operation that runs long under a fixed seed, or M6.8's
  benchmarks show that the bound slows table lookups.

## ADR-0021 — Count instructions per call, finalizers included, and bytes alike on all targets

- **Status:** Accepted; on 2026-11-24 the owner accepted the agent's proposal for meeting both
  requirements. ADR-0109 adds that the memory limit also counts the slots a state keeps, and that a
  state asks the system for at most 3 times its limit
- **Date:** 2026-11-24
- **Context:**
  - [Nadir](https://github.com/jabbott-iii/Nadir), a game engine that embeds Lunite, keeps
    finalizers and weak tables in its scripts (its ADR-0081, which the owner accepted on
    2026-11-24). It turns the loop collector's automatic runs off and calls `Lua::collect` at the
    end of each game tick, after every script has run, so each loop's finalizer runs at one known
    point. It asks two things of Lunite:
    - the finalizers that `Lua::collect` runs count against that call's instruction budget, so one
      that loops forever stops there and costs no other script;
    - a state's allocated bytes count the same on all six of Nadir's targets (x86-64 and AArch64,
      on Windows, macOS, and Linux), so the memory limit, and the collection that runs before it
      stops a script, fall at the same point on each. Nadir checks that a recorded game replays to
      the same state on Linux, Windows, and macOS.
  - [`specs/sandbox.md`](specs/sandbox.md#limits) doesn't say whether the instruction limit counts
    each call from the host or the state's whole life. Nadir's ADR-0079 asks for a budget for each
    call (its requirement 5).
  - Finalizers run at the safe points of whatever call is running
    ([`specs/memory.md`](specs/memory.md#finalizers)). If a limit stopped `Lua::collect` partway
    through the finalizers its collection queued, the rest would run in the host's next call, in a
    script that has nothing to do with them.
  - The memory spec counts every allocation the state makes, but promises the same collections only
    on the same target. Sizes taken from Rust can differ by target: the standard library's
    `HashMap` allocates a few more bytes on x86-64, where it scans its control bytes 16 at a time
    with SSE2, than on AArch64, where it scans 8; Rust promises no layout for its own types; and
    how far a `Vec` grows is a detail of the standard library that can change between releases.
- **Decision** (the owner chose the two requirements on 2026-11-24, with Nadir's ADR-0081, and
  accepted the agent's proposal below for meeting them the same day):
  - **The instruction limit counts per call.** Its count starts at zero each time the host calls
    into a state that is running nothing: `exec`, `eval`, a call of a Lua function or a resume from
    Rust, and `Lua::collect`. Everything the call runs counts against it, including the finalizers
    that run during it and the Lua code that the host's Rust functions call in turn. The host can
    change the limits between calls, so a collection can have a budget other than its scripts'. The
    memory limit still counts the bytes the state holds, across calls.
  - **A collection's finalizers run in the call that ran it,** whether `Lua::collect`,
    `collectgarbage`, the schedule by allocation count, or the run before a memory error started
    it. If a limit stops that call first, the rest stay queued in their order and run at the start
    of the next collection, before its own. They never run at another call's safe point, and
    `Lua::collect` returns the limit error.
  - **Bytes count by fixed charges.** The memory spec sets a charge for each kind of object and for
    each element of each kind of buffer, such as 16 bytes for each slot of a table's array part.
    The count never comes from `size_of`, `Vec::capacity`, or the allocator. Lunite sizes every
    buffer by its own growth rules and reserves exactly that capacity, and the tables that index
    objects, such as the string intern table and the object-ID side table, charge a fixed amount
    for each entry. The same allocations therefore count the same bytes on every target and with
    every allocator, so the schedule by allocation count, the memory limit, the collection before
    it, and `collectgarbage("count")` fall at the same points everywhere.
  - **Stored collection logs.** The collection log records the counted bytes at each collection,
    and the conformance runner compares each script's log with the one stored for it, so a target
    that counts differently fails.
- **Consequences:**
  - Good: a host that collects at a point of its choosing knows where every loop's finalizer runs
    and what it may cost, and a finalizer that loops forever stops at that collection's limit.
  - Good: with a fixed hash seed, a run repeats on every target, not only on one, which hosts that
    replay runs or keep machines in lockstep need.
  - Good: a host bounds each call without tracking what earlier calls used.
  - Bad: no limit covers a state's total work across calls; a host that wants one keeps its own
    total.
  - Bad: the finalizers a stopped collection left wait for the next collection, and hold their
    objects' memory until then; with automatic runs off, that is the host's next `Lua::collect`.
  - Bad: the count models the memory rather than measuring it. It leaves out the allocator's own
    overhead and the free slots an arena keeps for reuse, and each charge must stay no smaller than
    the type it stands for, which a test checks.
  - Bad: every change to what Lunite allocates, or to a charge, changes the stored logs, which
    are recorded again and reviewed in the same change, and a host's recordings from an earlier
    release may diverge.
  - Follow-up: M2.2 builds the charges and records them in the memory spec; M2.12 stores the
    collection logs and compares them; M3.1 makes `Lua::collect` a call like any other and lets the
    host change the limits between calls; M3.5 counts the instruction limit per call, keeps a
    stopped collection's remaining finalizers for the next one, and decides under what limit the
    finalizers that run when a state is dropped run; each target that joins
    [`03-platforms.md`](03-platforms.md) compares the stored logs.
- **Alternatives considered:**
  - One limit for the state's whole life, which the host raises before each call: the host must
    know what each call used, and a collection's finalizers share whatever budget the calls before
    them left.
  - A stopped collection's remaining finalizers run at the next safe point, as other pending
    finalizers do: they would run, and be charged, in a call that has nothing to do with them.
  - Count what the allocator returns, or `size_of` and `Vec::capacity`: closer to the real memory,
    but it differs by target, allocator, and Rust release, so runs would repeat on one target only.
  - Promise the same count on one target only, as the memory spec did: each of Nadir's targets
    would collect at its own points, and its recordings wouldn't replay on the others.
- **Revisit when:** a host measures a state whose real memory is more than twice its counted bytes,
  or needs a limit on a state's total work across calls.

## ADR-0022 — Put the JIT behind an optional `jit` feature of `lunite`, off by default

- **Status:** Accepted; on 2026-11-24 the owner chose the agent's recommendation, an optional
  feature off by default. Keeping `JitMode` in both builds, refused without the feature, is the
  agent's detail within it; ADR-0102 turns the JIT on by default only in a trusted state
- **Date:** 2026-11-24
- **Context:**
  - The `lunite` crate, the one a host adds, depends on `lunite-jit`
    ([`01-architecture.md`](01-architecture.md#crate-map)). `lunite-jit` is the only crate with
    `unsafe` code (ADR-0013, proposed: only its memory and entry modules), maps executable memory,
    and has a backend for Linux on x86-64 only (ADR-0012, proposed: a method JIT with tiers).
    `lunite-vm` already doesn't depend on it: the VM defines a `Tier` trait for compiled code,
    and `lunite` plugs the JIT in.
  - Every host therefore links the JIT's code, even one that sets `JitMode::Off`.
    [Nadir](https://github.com/jabbott-iii/Nadir), a game engine that embeds Lunite, takes a
    Lunite crate as its own code only if the crate forbids `unsafe`, and asks that the JIT be a
    crate of its own or a feature off by default (its ADR-0079, requirement 10). Its dependency
    check fails on any package in its `Cargo.lock` that it doesn't allow, so as planned it can't
    depend on `lunite`.
  - Cargo leaves an optional dependency that no crate turns on out of a host's `Cargo.lock`, but
    lists a dependency gated to one target on every machine. Inside a workspace, it turns a feature
    on for every crate built in the same run once one crate asks for it: `cargo test --workspace`
    builds a crate with a feature that a sibling turns on, and `cargo test -p <crate>` builds it
    without. Both were checked on 2026-11-24 in a scratch workspace.
- **Decision** (the owner chose an optional feature, off by default, on 2026-11-24, over a run-time
  switch, a crate the host adds, a dependency gated by target, and hosts using the inner crates):
  - **An optional feature.** `lunite-jit` is an optional dependency of `lunite`, turned on by
    its `jit` feature (`jit = ["dep:lunite-jit"]`), which is off by default. Without it, a host's
    build contains no `lunite-jit`, and no Lunite code with `unsafe`.
  - **The same API in both builds.** `JitMode` and `Options::jit` exist with or without the
    feature, so turning it on, as any crate in a host's tree can, changes no host's code. Without
    the feature, the default mode is `JitMode::Off`, and `Lua::new` refuses `JitMode::On` and
    `JitMode::Forced` with an error that names the feature, so a host that asks for the JIT without
    it finds out when it creates the state.
  - **Who turns it on.** `lunite-cli`, so the `lunite` command runs with the JIT, and any host
    that asks with `features = ["jit"]`. The conformance runner's forced pass and the
    `differential` fuzz target need it too.
  - **Both builds checked.** CI lints, tests, and covers `lunite` with the feature on, in the
    workspace run, and off, with `-p lunite`, and checks that
    `cargo tree -p lunite --edges normal` lists no `lunite-jit`.
- **Consequences:**
  - Good: a host gets no `unsafe` code and no executable memory unless it asks, as the
    architecture's first principle, memory safety first, wants. Nadir's requirement 10 is met.
  - Good: without the feature, `lunite` is portable Rust, so a new target needs CI jobs for the
    interpreter, not a JIT backend.
  - Good: the `Tier` trait stays between `lunite-vm` and `lunite`, and the embedding API is
    the same in both builds.
  - Bad: a host that adds `lunite` and reads nothing else runs at the interpreter's speed, not
    the JIT's.
  - Bad: asking for the JIT without the feature fails when the state is created, not when the host
    compiles.
  - Bad: `lunite` has two builds to lint, test, and cover, and its code that plugs the JIT in
    sits behind `#[cfg(feature = "jit")]`.
  - Follow-up: M17.4 adds the feature, `JitMode` in both builds, and the checks of both builds;
    M17.5 to M17.7 run their forced-mode checks with it on; M17.8 turns the feature on in
    `lunite-cli` and the fuzzer.
- **Alternatives considered:**
  - Keep the dependency, and let hosts turn the JIT off with `JitMode::Off`: every host still links
    the JIT's code, and Nadir's dependency check rejects it.
  - The same feature, on by default: most hosts get the JIT without asking, and Nadir could still
    leave it out with `default-features = false`, but every other host gets `unsafe` code by
    default.
  - A crate the host adds and passes to `Options`: no feature, but the `Tier` trait becomes a public
    interface of `lunite-vm`, and hosts keep two crates at matching versions.
  - A dependency for Linux on x86-64 only: Cargo still lists it in every host's `Cargo.lock`, and
    hosts on that target link it.
  - Hosts use `lunite-vm`, `lunite-compiler`, and `lunite-stdlib` directly: those APIs are
    internal, and each host would rewrite what `lunite` wires together.
- **Revisit when:** a host reports running without the JIT because it missed the feature, or the
  `Tier` trait has to become public for another reason.

## ADR-0023 — Make Lunite a language of its own, with Python's operators and 0-based indexes

- **Status:** Accepted; ADR-0025 adds f-strings, locals by default, lists, tuples, sets, and
  Python's truth, ADR-0086 applies the strict checks to every chunk, ADR-0092 answers its
  question about the `.lua` extension, ADR-0093 ends likeness to Python as a goal, and ADR-0094
  replaces its syntax, but not its indexes, ranges, or results on numbers
- **Date:** 2026-11-24
- **Context:**
  - ADR-0004 made Lunite's language a superset of Lua 5.5, so every valid Lua 5.5 script runs
    unchanged, and ADR-0005 added `++` and compound assignment as C, Java, and JavaScript write
    them. On 2026-11-24 the owner asked instead for operators that follow Python's, for simplicity,
    and for indexes that start at 0 instead of 1.
  - Neither change fits a superset, which can add only syntax that is an error in Lua 5.5 today.
    Lua already gives `^` (power), `..` (concatenation), `~=` (not equal), and binary `~` (XOR)
    meanings of their own, and a Lua script that reads `t[1]` expects a list's first element.
  - Asked the same day how far the change should go, the owner chose a language of its own over two
    other options: a mode that each chunk turns on, and Python's spellings only where Lua leaves
    them unused, such as `!=` and `**`, which would keep indexes 1-based.
  - The owner then chose, for each detail that choice raised: `+` joins strings, and no operator
    converts between strings and numbers; `#` stays the length operator; Python's `in`, `not in`,
    `is`, `is not`, chained comparisons, and conditional expressions join the language; a range
    excludes its end, as Python's `range` does; operators on numbers give Python's results; and
    library functions stop converting their arguments too.
  - PUC-Rio Lua 5.5.1 is the reference for what Lunite shares with Lua 5.5 (ADR-0001), and 26
    documents relied on running the same script on both.
- **Decision** (the owner chose the first of three options for the scope, and one option for each
  of six details, on 2026-11-24):
  - **A language of its own.** Lunite's language derives from Lua 5.5. It keeps Lua's statements,
    values, tables, metatables, closures, coroutines, and standard library, apart from the changes
    below. It no longer promises to run Lua 5.5 scripts unchanged, and has no mode that does.
    Strict mode stays off unless a chunk or its host turns it on, as ADR-0004 decided.
  - **Python's operators.** Operators take Python's spellings, precedence, and associativity. `**`
    raises to a power, `!=` tests inequality, `^` is bitwise XOR, and `+` also joins two strings.
    `not` binds more loosely than a comparison, so `not a == b` means `not (a == b)`. Lua's `..`,
    `~=`, and binary `~` are gone, and with `..` its metamethod `__concat`; unary `~` stays bitwise
    NOT, and `#` stays the length operator.
  - **Python's additions.** `k in t` is true when table `t` has the key `k`, or when string `t`
    contains the string `k`, and `not in` is its negation. `a is b` is true when both sides are the
    same object, as `rawequal(a, b)` tests, and `is not` is its negation. Comparisons chain:
    `a < b < c` means `a < b and b < c`, with `b` evaluated once. `x if c else y` is a conditional
    expression.
  - **Compound assignment as in Python.** `+=`, `-=`, `*=`, `/=`, `//=`, `%=`, `**=`, `&=`, `|=`,
    `^=`, `<<=`, and `>>=` stay statements with one target, as ADR-0005 made them. `++` and `..=`
    are gone.
  - **No implicit conversion.** Neither an operator nor a library function converts between strings
    and numbers: `"10" + 1` and `string.rep("x", "3")` raise errors. `tostring` and `tonumber`
    convert.
  - **Python's results on numbers.** Integers stay 64-bit and wrap around on overflow, as in
    Lua 5.5. An integer raised to a non-negative integer power gives an integer, `>>` keeps the
    sign, a negative shift count raises an error, and division by zero with `/`, `//`, or `%` raises
    an error, for integers and floats alike.
  - **Indexes from 0, and ranges without their end.** Table constructors, `#`, `ipairs`, `select`,
    varargs, and every library position count from 0, and a negative position counts back from the
    end, with -1 the last. A range covers its start but not its end: `for i = 0, n do` runs n times,
    and `string.sub(s, 0, 3)` gives the first three bytes.
  - [`specs/language.md`](specs/language.md) gives the grammar and the meanings, and
    [`specs/stdlib.md`](specs/stdlib.md) the positions each library function takes. ADR-0024
    settles the details these choices leave open.
- **Consequences:**
  - Good: a reader who knows Python reads Lunite's expressions, indexes, and ranges without
    learning Lua's spellings, and a loop over a list needs no `- 1`.
  - Good: `"10" + 1` raises an error instead of giving 11, so a string that holds a number can't
    change a sum unnoticed.
  - Good: `x if c else y` gives `x` even when `x` is `false` or `nil`, where Lua's idiom
    `c and x or y` gives `y`.
  - Bad: a Lua 5.5 script runs unchanged only if it uses none of the changed operators, indexes, or
    ranges. Existing Lua code and libraries need porting, and Lua tools such as lua-language-server,
    StyLua, and luacheck misread Lunite files.
  - Bad: `in` tests a table's keys, as Python's `in` does for a dictionary, so `3 in {1, 2, 3}` is
    false: that table's keys are 0, 1, and 2. A Python programmer who reads the table as a list
    expects true.
  - Bad: PUC-Rio Lua can't run Lunite's conformance scripts. Each becomes a pair: a Lua 5.5
    reference script that PUC-Rio runs to record the expected output, and its Lunite twin, which
    must print the same ([`04-quality.md`](04-quality.md#conformance-scripts)). Behavior with no
    Lua 5.5 counterpart is checked against output written from the spec.
  - Bad: code ported from Lua that squares with `x ^ 2` now computes an XOR, with no error when `x`
    is an integer. A porting rule of the linter reports it (M13.2).
  - Bad: the `if` of a conditional expression can follow an expression at a place where an `if`
    statement can also start, so the parser decides by the token after the condition
    ([`specs/language.md`](specs/language.md#conditional-expressions)).
  - Follow-up: M1.2 and M1.5 lex and parse the new operators; M2.4 numbers tables from 0; M2.7 and
    M2.8 compile chained comparisons, conditional expressions, and half-open `for` loops; M2.10
    builds the operators' results and records their messages; M2.17 and M3's library tasks move the
    libraries to 0-based, half-open positions with no conversion; two tasks of M8 build Python's
    compound assignment; M13.2 adds the porting rules; the owner decides whether Lunite files keep
    the `.lua` extension.
- **Alternatives considered:**
  - A mode that each chunk turns on, with Lua 5.5 as the default: existing scripts keep running,
    but every table passed between the two modes needs its integer keys shifted, in the VM, the JIT,
    and every library function.
  - Python's spellings only where Lua leaves them unused, such as `!=` and `**`: the superset holds,
    but indexes stay 1-based, `^` stays power, and `..` stays.
- **Revisit when:** a host needs to run Lua 5.5 code it can't port, such as a library it doesn't
  maintain.

## ADR-0024 — Settle what Python's operators and 0-based indexes leave open

- **Status:** Accepted; ADR-0025 replaces its rule for truth with Python's
- **Date:** 2026-11-24
- **Context:** ADR-0023 records the owner's choices: Python's operators, indexes from 0, ranges
  without their end, and no implicit conversion. Writing them into the language spec raised
  questions those choices don't answer. Python and Lua disagree about which values are false.
  Python's `in` works through a method that Lua's values don't have. Python never accepts a float
  where it needs an integer, while Lua 5.5 accepts `3.0`. Some numbers in Lua count things that
  aren't positions, such as lines and stack levels. The agent proposed these answers on
  2026-11-24, and the owner accepted them the same day.
- **Decision** (the owner accepted the agent's proposal on 2026-11-24):
  - **Truth stays Lua's.** Only `nil` and `false` are false. `0`, `""`, and an empty table are
    true, unlike in Python.
  - **Membership.** `k in v` calls `v`'s `__contains` metamethod, a new one, when `v` has it, and
    converts the result to a boolean. Otherwise it is true when `v` is a table and `rawget(v, k)`
    isn't `nil`, so `__index` isn't consulted, or when `v` and `k` are both strings and `k` occurs
    in `v` as plain text, not as a pattern. Any other pair raises an error.
  - **`is` is a reserved word,** so `a is b` can't also read as `a` followed by a statement that
    starts with a variable named `is`.
  - **Unary `+`** returns a number unchanged and raises an error for any other value. It has no
    metamethod.
  - **No float stands in for an integer.** A bitwise operand, a shift count, and a library
    parameter that takes an integer reject a float, even one with an integer value such as `3.0`,
    as Python does; `math.tointeger` and `math.floor` convert. A float key with an integer value,
    such as `2.0`, still names the same field as `2`, as in Lua and in Python's dictionaries.
  - **What still counts from 1:** line and column numbers; argument numbers in messages, such as
    `bad argument #1`; stack levels in `error` and `debug.getinfo`; pattern capture numbers, where
    `%1` is the first capture and `%0` the whole match, as Python's `re` numbers its groups; and the
    month, day, and weekday fields of `os.date` and `os.time`, which are calendar values, not
    positions.
  - **`arg` keeps Lua's layout,** which Python's `sys.argv` shares: `arg[0]` is the script, and
    `arg[1]` the first argument.
  - **`debug` numbers locals and upvalues from 0,** in `getlocal`, `setlocal`, `getupvalue`,
    `setupvalue`, `upvalueid`, and `upvaluejoin`. A negative number still names a vararg, with -1
    the first.
  - **`math.random(0)`** still returns an integer whose bits are all random, because the empty
    range it would otherwise name has no use.
  - **`lunite run` reads `LUNITE_INIT`** instead of `LUA_INIT_5_5` and `LUA_INIT`, which hold
    Lua 5.5 code for `lua`.
  - **Not adopted from Python:** `@` (matrix multiplication), `:=` (assignment inside an
    expression), slices such as `t[0:3]`, `lambda`, and `await`. Lunite has no matrices, its
    assignments are statements, `:` already calls methods, `function` already makes an anonymous
    function, and coroutines already suspend.
- **Consequences:**
  - Good: ported Lua code keeps every `if`, `while`, `and`, and `or` working as before.
  - Good: `in` works on tables, strings, and a host's userdata, and needs no `__index` call that
    could raise an error, such as a class instance's for an undeclared field.
  - Bad: a Python programmer expects `0` and `""` to be false, but `if count then` runs its block
    when `count` is 0.
  - Bad: `string.rep("x", n / 2)` raises an error, because `/` gives a float; ported code writes
    `n // 2`.
  - Bad: a Lua script that names a variable `is` must rename it.
  - Follow-up: M1.5 reserves `is`; M2.10 builds `in`, `is`, unary `+`, and the integer checks of the
    bitwise operators; M2.17 rejects floats for integer parameters; M3.12 keeps `math.random(0)`;
    M3.19 numbers locals and upvalues from 0; M3.23 reads `LUNITE_INIT`.
- **Alternatives considered:**
  - Python's truth, where `0`, `""`, and empty containers are false: familiar to Python
    programmers, but it changes every condition in ported code, and a table would be false when
    empty whether it serves as a list or a dictionary.
  - `in` that follows `__index`: it would see inherited fields, but it would also run code, and
    raise an error for a class instance's undeclared field.
  - `is` as a contextual keyword: old names keep working, but `a is (b)` would read both as an
    identity test and as `a` followed by the call `is(b)`.
  - Floats with integer values accepted as integers, as in Lua 5.5: fewer porting changes, but
    `3.0 | 1` would work where Python raises an error, against the owner's choice of Python's
    results.
  - Reading `LUA_INIT`, as `lua` does: a user's Lua 5.5 startup code would fail to parse.
- **Revisit when:** users report bugs from expecting `0` or `""` to be false, as in Python, or a
  host needs `in` to see fields that `__index` provides.

## ADR-0025 — Add f-strings, function-wide locals, lists, tuples, and sets, and Python's truth

- **Status:** Accepted; the owner also accepted ADR-0026, which settles its details, on 2026-11-24,
  ADR-0086 makes reading a name that nothing declares a compile error, and ADR-0094 makes every
  string interpolate and drops `local`
- **Date:** 2026-11-24
- **Context:**
  - ADR-0023 made Lunite a language of its own, with Python's operators and 0-based indexes, and
    ADR-0024 kept Lua's rule for truth, where only `nil` and `false` are false. On 2026-11-24 the
    owner asked for four more of Python's features: formatted string literals (f-strings),
    local-by-default scoping, dedicated collection types, and Python's truth.
  - Lua makes a name global when code assigns it without declaring it, so a typo in an assignment
    creates a global that every chunk sees. Lua 5.5's `global` declarations can turn that off, but
    only by declaring every global name a chunk uses.
  - Lua has one structured type, the table, which serves as list, dictionary, record, object,
    module, and metatable. A table can't hold `nil` as a list element, its length is unclear when
    it has holes, it can't be a key by value, and nothing marks one as a set.
  - Asked the same day, the owner chose lists, tuples, and sets beside tables over two other
    options: Python's four types in place of tables, and lists and sets only. For scoping, the
    owner chose locals that reach the whole function, as in Python, over locals that reach the
    rest of their block, as Lua's `local` does.
- **Decision** (the owner chose the four features, the first of three options for collections, and
  the first of two for scoping, on 2026-11-24):
  - **f-strings.** `f"..."` is a formatted string literal, as in Python:
    `f"{name} has {n:>3} items"` evaluates each field in braces, formats it, and joins the parts
    into one string. A field takes Python's conversions `!s` and `!r`, the `=` that writes the
    expression's text before its value, and Python's format specification mini-language after `:`.
  - **Locals by default, for the whole function.** Assigning a name anywhere in a function makes it
    a local of that whole function, unless the function declares it `global` or `nonlocal`, as in
    Python. Reading such a local before any assignment raises an error, and no assignment creates
    a global unless a `global` declaration says so. `local` stays, for a local that lasts to the
    end of its block and can take `<const>` or `<close>`. Reading a name that no scope declares
    reads a global, as in Lua and Python.
  - **Lists, tuples, and sets beside tables.** `[1, 2]` makes a list, `(1, 2)` a tuple, and
    `set(...)` a set, each a type of its own. A list is a sequence that can change, a tuple one
    that can't, and a set holds distinct values in no order. `in` tests a list's or a tuple's
    values, so `3 in [1, 2, 3]` is true. Tables stay, as dictionaries, records, modules, and
    metatables.
  - **Python's truth.** `nil`, `false`, `0`, `0.0`, `""`, and empty collections are false, and other
    values are true, as in Python. This replaces ADR-0024's rule.
  - [`specs/language.md`](specs/language.md) gives the syntax and the meanings. ADR-0026 (proposed)
    settles the details these choices leave open.
- **Consequences:**
  - Good: `f"{x} of {n}"` replaces `string.format("%s of %d", x, n)`, and the `tostring` calls that
    `+` needs, since `+` converts nothing (ADR-0023).
  - Good: a typo in an assignment makes a local, not a global that other chunks see, and a function
    changes a global only where it declares one.
  - Good: a list holds `nil` and has an exact length, `in` finds a value in it, and a tuple can be a
    key by value, as in Python.
  - Good: Python programmers read `if items then` and `x or default` as they expect.
  - Bad: Lua code that assigns a global, or an outer function's local, from inside a function now
    makes a local there. A counter closure needs `nonlocal n`, and a function that sets a global
    needs `global name`. A porting rule of the linter reports an assignment that hides an outer
    local (M13.2).
  - Bad: a function-wide local is one variable for the whole call, so closures made in a loop share
    it, as in Python. An explicit `local` inside the loop gives each pass its own.
  - Bad: `x = x or default` now replaces a 0 or an empty string too, and `if count then` skips its
    block when `count` is 0. Ported Lua code that relied on 0 and `""` being true changes meaning
    without an error.
  - Bad: `f"..."` used to call a function named `f` with a string; that call is now written
    `f("...")` or `f "..."`.
  - Bad: `[[` still starts a long string, so a list whose first element is a list is written
    `[ [1, 2] ]`, with a space, which the formatter writes for it (M13.4).
  - Bad: the heap has three new kinds of object, each with a fixed charge (ADR-0021), and every
    truth test checks a value's type and, for a table, its count of entries.
  - Follow-up: M1.2 lexes f-strings; M1.5 parses list and tuple literals and f-string fields; M2.4
    counts each table's entries; M2.5 resolves names by the new scoping; M2.13 builds lists,
    tuples, and sets; M2.10 builds Python's truth and the collections' operators; M3.8 formats
    f-string fields; M3.11 adds the `list`, `tuple`, and `set` libraries; M13.2 adds the porting
    rules; M13.4 spaces nested lists.
- **Alternatives considered:**
  - Python's four types, with tables gone: closest to Python, but metatables, modules, and `_ENV`
    would need new designs, and so would every Lua idiom built on tables.
  - Lists and sets only: smaller, but a pair of values couldn't be a key by value.
  - Locals that reach the rest of their block, as Lua's `local` does: simpler to compile, but
    `if c then x = 1 else x = 2 end print(x)` would read a global `x`.
  - Lua's truth, which ADR-0024 kept: ported Lua code keeps its meaning, but Python programmers'
    expectations don't hold.
- **Revisit when:** a host reports porting bugs from the scoping or truth rules that no linter rule
  could catch, or needs tables to compare by value.

## ADR-0026 — Settle what f-strings, function-wide locals, collections, and truth leave open

- **Status:** Accepted; ADR-0044 settles what its declarations and self-recursion leave open, and
  ADR-0063 what the collection libraries leave open, and ADR-0086 makes reading a name that nothing
  declares a compile error
- **Date:** 2026-11-24
- **Context:** ADR-0025 records the owner's choices. Writing them into the language spec raised
  questions they don't answer. Python's f-strings use `:` for a format spec, where Lunite also
  uses `:` to call a method. Python's `global` statement covers one function, while Lua 5.5's
  `global` declarations also cover the functions nested in them. Python's lists, tuples, and sets
  live in a language without Lua's multiple results, metatables, or long strings. Python's truth
  rule has no case for a table, which is both a dictionary and an object. The agent proposed these
  answers on 2026-11-24, and the owner accepted them the same day.
- **Decision** (the owner accepted the agent's proposal on 2026-11-24):
  - **f-strings:**
    - The prefix is a lowercase `f` touching the opening `"`, `'`, or long bracket, as in
      `f[[...]]`; `f "x"`, with a space, is still a call.
    - `{{` and `}}` stand for `{` and `}`, and the text between fields keeps its string form's
      escapes.
    - At the top level of a field's expression, `!s` or `!r` before `:` or `}` is a conversion, and
      `:` starts the format spec unless a name and `(` follow it, which make a method call:
      `{p:length()}` calls `length`, and `{x:>8}` formats `x`. A spec may hold fields of its own,
      as in `{x:>{width}}`.
    - Without a spec, a field writes `tostring` of its value. `!r` writes a string as
      `string.format("%q")` does and any other value as `tostring` does, and `=` uses `!r` unless
      the field gives a conversion or a spec.
    - A table, userdata, or class instance with a `__format` metamethod is formatted by
      `__format(value, spec)`, which must return a string. A spec on any other value that isn't a
      number or a string raises an error.
    - The base function `format(value, spec)` formats one value as a field does, as Python's
      `format` does.
  - **Scoping:**
    - A `global` or `nonlocal` declaration covers the whole function it is in and every function
      nested in it, and must come before the function's first use of the name. A use before it is a
      compile error.
    - `nonlocal x` names the `x` of the nearest enclosing function that has one, the main chunk
      included; naming none is a compile error. `nonlocal` is a keyword only at the start of a
      statement and followed by a name.
    - `global *` makes every name that the function and its nested functions assign, and don't
      otherwise declare, a global, which restores Lua's rule for porting. `global <const> *` makes
      them read-only globals, so assigning one is a compile error.
    - Lua 5.5's implicit `global *` at the start of every chunk is gone, and so is its rule that a
      `global` declaration ends it. Reading an undeclared name is always a global read, and strict
      mode is the way to forbid it.
    - Reading a local before its function assigns it raises `local 'x' read before assignment`.
    - The rule that a self-recursive local function holds no reference to itself (ADR-0018) also
      covers a function-wide local assigned a function once, such as `function f() ... end` at a
      chunk's top level.
  - **Collections:**
    - A list or a tuple holds any value, `nil` included. Its index is an integer from `-#c` to
      `#c - 1`, and any other index raises an error, as Python's `IndexError` does. A list grows
      through its methods, such as `xs:append(v)`, never by assigning past its end.
    - `==` compares lists, tuples, and sets by value. `<`, `<=`, `>`, and `>=` compare lists and
      tuples element by element, and sets as subsets. `+` joins two lists or two tuples, `*` with an
      integer repeats one, and `|`, `&`, `-`, and `^` give the union, intersection, difference, and
      symmetric difference of two sets.
    - A tuple whose elements can all be keys hashes by value. A list or a set used as a table key or
      a set element raises an error, as Python's `unhashable type` does. Tables, functions,
      threads, and userdata still hash by handle (ADR-0020).
    - Each type has one metatable, as strings share theirs, whose `__index` is its library, so
      `xs:append(v)` calls `list.append`. `setmetatable` on a collection raises an error.
    - A generic `for` over a list, tuple, or set visits its values: `for v in xs do`. A set visits
      its members in an order the hash seed fixes, as a table's keys are.
    - The base functions `list(c)`, `tuple(c)`, and `set(c)` build a collection from another one or
      from a table's sequence, and an empty one with no argument.
    - The last expression in a list or tuple literal expands to all its results, as in a table
      constructor, so `[...]` collects the varargs.
    - Multiple results stay Lua's: `return a, b` returns two values, not a tuple, and `a, b = t`
      assigns the tuple to `a`; `t:unpack()` gives its elements as results.
    - `(x)` stays a parenthesized expression; `(x,)` is a tuple of one, and `()` the empty tuple.
    - `[[` always starts a long string.
    - A host's `Vec` converts to and from a list, and a `HashSet` to and from a set.
    - `tostring` of a collection writes its elements as `!r` does, as in `[1, "a"]`, `(1,)`, and
      `set([1, 2])`, so the text reads back as an equal value when its elements do. A collection
      that holds itself writes `...` where it repeats.
    - `string.join(sep, c)` joins the strings in a collection, so `(", "):join(xs)` works as
      Python's `", ".join(xs)` does.
  - **Truth:**
    - A table with no entries and no metatable is false, as an empty Python dictionary is. A table
      or userdata whose metatable has `__bool` is false when `__bool` returns `false`, and `__bool`
      must return a boolean. Every other table, userdata, and class instance is true.
    - `-0.0` is false and `nan` is true, as in Python.
    - The results of `__eq`, `__lt`, `__le`, and `__contains`, `table.sort`'s comparator, and
      `assert` use the new truth. Library functions that take `nil` or `false` to mean "no value",
      such as `string.gsub` with a replacement function and `load` with a reader, keep testing for
      exactly those two.
- **Consequences:**
  - Good: `{obj:name()}` works in an f-string, and so do the method calls Lua code already writes.
  - Good: `global *` at the top of a ported chunk keeps its assignments global, so a port can move
    to local scoping one function at a time.
  - Good: an object built as an empty table with a metatable stays true, as Python objects are.
  - Bad: an f-string format spec can't start with a name followed by `(`; none of Python's does.
  - Bad: `[ [1, 2] ]` needs its space, and `a, b = (1, 2)` doesn't unpack, unlike Python.
  - Bad: a truth test on a table reads its metatable as well as its count of entries.
  - Follow-up: M1.2 lexes the `f` prefix; M1.5 parses fields and collection literals; M2.5 builds
    the declarations and the error for a read before assignment; M2.10 builds truth with `__bool`;
    M2.13 builds the collections' operators, hashing, and metatables; M3.8 builds `__format` and
    `format`; M3.11 builds the `list`, `tuple`, and `set` libraries; M3.1 converts `Vec` and
    `HashSet`.
- **Alternatives considered:**
  - `:` always starting the format spec, as in Python: simpler, but `{p:length()}` would fail.
  - `global` covering one function, as Python's does: a ported chunk would need a declaration in
    every function that sets a global.
  - Lists that grow when code assigns `xs[#xs]`, as tables do: familiar from Lua, but Python raises
    an error there, and `append` says what it does.
  - Every empty table false, metatable or not: closer to Python's dictionaries, but an object built
    as an empty table with a metatable would be false.
  - `__bool` falling back to `__len`, as Python's `__bool__` falls back to `__len__`: one more
    lookup on every truth test of a table with a metatable.
  - A set literal `{1, 2}`, as Python writes it: `{1, 2}` already builds a table.
- **Revisit when:** a format spec that Python accepts fails in an f-string because of the
  method-call rule, or a host needs an empty table with a metatable to be false.

## ADR-0027 — Support Linux, Windows, macOS, Android, iOS, and the web

- **Status:** Accepted; the owner also accepted ADR-0028, which settles its details, on 2026-11-24;
  ADR-0077 builds the `aarch64-linux-android` tests in CI without running them, and ADR-0091 builds
  the JIT after the first release, which runs scripts interpreted
- **Date:** 2026-11-24
- **Context:**
  - [`03-platforms.md`](03-platforms.md) planned four targets in order: Linux on x86-64 first, then
    Linux on AArch64, macOS on AArch64, and Windows on x86-64, all three in the backlog until the
    first release. The platform that `.claude/rules/dependencies.md` defines included only Linux on
    x86-64. ADR-0021 already promises that bytes count alike on the six targets
    [Nadir](https://github.com/jabbott-iii/Nadir) builds for: x86-64 and AArch64 on Windows, macOS,
    and Linux.
  - On 2026-11-24 the owner asked for a plan to support Windows, macOS, Linux, Android, iOS, and
    the web.
  - An iOS app can't make memory executable without an entitlement Apple doesn't give ordinary
    apps, and a browser runs WebAssembly, not native machine code, so neither can run what
    Lunite's JIT writes.
  - Rust's `f64::sin`, `f64::exp`, and similar methods call each platform's math library, and those
    libraries can differ in a result's last bit. A script that uses `math.sin` can then print
    different digits on two targets, and a run recorded on one can replay differently on another.
  - Rust's test harness doesn't run in a browser, and the programs that run WebAssembly outside
    one, such as Node.js and Wasmtime, are third party (ADR-0002).
  - Asked the same day, the owner chose a JIT wherever the platform allows one, all six platforms
    by the first release, a browser test harness of Lunite's own, and math functions of
    Lunite's own that give the same bits everywhere.
- **Decision** (the owner chose the first of the options for each of four questions on
  2026-11-24):
  - **Six platforms.** Lunite runs on Linux, Windows, macOS, Android, iOS, and the web
    (WebAssembly in a browser), on the Rust targets [`03-platforms.md`](03-platforms.md) lists.
    The platform in `.claude/rules/dependencies.md` widens to each one's own tools: Microsoft's
    compiler tools and SDK for Windows, Apple's Xcode for macOS and iOS, Google's Android SDK and
    NDK, and the browsers that run WebAssembly.
  - **A JIT wherever allowed.** An x86-64 backend and an AArch64 backend give a JIT on Linux,
    Windows, macOS, and Android. iOS and the web run the interpreter only.
  - **All six by the first release.** The interpreter builds and passes its tests on every
    platform in CI from M3 on. A new milestone, M18, after M17, adds the AArch64 backend and the
    executable memory of Windows, macOS, and Android, and the first release (M10) ships all six.
  - **A browser test harness of Lunite's own.** An `xtask` command builds the tests to
    WebAssembly, serves them from a local server written with the standard library, and runs them
    in the headless browser on the CI runner. The browser is the web platform itself, so the
    harness adds no third-party code.
  - **The same math everywhere.** Lunite computes the functions that IEEE 754, the
    floating-point standard, doesn't define exactly, such as `math.sin`, `math.exp`, `math.log`,
    and `**` on floats, with code of its own, so every target gives the same bits.
  - [`03-platforms.md`](03-platforms.md) gives the targets, what each needs, and the invariants
    each passes. ADR-0028 (proposed) settles the details.
- **Consequences:**
  - Good: a host on any of the six embeds the same crate, and a recorded run replays on every
    target, which Nadir's replays across Linux, Windows, and macOS need.
  - Good: testing the interpreter on every platform from M3 on finds platform bugs while the code
    is young.
  - Good: hosts on iOS and the web, where no JIT can run, still get the whole language, its
    limits, and the same results.
  - Bad: a second JIT backend, for AArch64, and executable memory for three more operating
    systems, each with `unsafe` code under ADR-0013 (proposed).
  - Bad: CI builds and tests eleven Rust targets, including an Android emulator and an iOS
    simulator, which costs runner time on every pull request.
  - Bad: a math library of Lunite's own, whose last bit can differ from the C library's that
    PUC-Rio uses, so conformance scripts print math results with fewer digits than a float holds.
  - Bad: iOS and web hosts run only interpreted, far from the JIT's budgets.
  - Follow-up: M2.6 builds the math functions; M3.15 lets a host give a clock and a hash seed
    where the standard library has none; M3.25 builds the test runners for Android, iOS, and the
    web; M3.26 runs CI on every target; M18 builds the AArch64 backend and the executable memory of
    each operating system; M19's optimizing tier targets both backends; this change widens the
    platform in `.claude/rules/dependencies.md`.
- **Alternatives considered:**
  - A JIT on desktop only: less `unsafe` code, but Android hosts, many of them games, would lose
    it.
  - A WebAssembly JIT for the web: hot code would compile there too, at the cost of a third
    backend.
  - Desktop first, or Linux first, with the rest after the first release: less work before M10,
    but platform bugs would surface late, in code written without them in mind.
  - A WebAssembly runtime such as Node.js or Wasmtime: less code to write, but an exception to
    ADR-0002 (no third-party code).
  - The platform's math: no work, but outputs and replays would differ by target.
- **Revisit when:** a platform starts or stops letting apps make memory executable, or a host needs
  a platform beyond these six.

## ADR-0028 — Settle the targets, host services, math, and tests of the six platforms

- **Status:** Accepted; ADR-0053 limits the rule that tests at a nesting limit also run on a 256 KB
  stack to the parser and the compiler, since a native function's plain calls nest in Rust; ADR-0067
  gives the clock's shape, as a `Clock` trait, and the fixed seed's value, 0; ADR-0076 leaves the
  three scripts that open files out of the web run
- **Date:** 2026-11-24
- **Context:** ADR-0027 records the owner's choices. Writing them into
  [`03-platforms.md`](03-platforms.md) raised questions they don't answer: which processors each
  platform gets, what the JIT does where the operating system refuses executable memory, what a
  browser lacks that the standard library expects, how processors differ in the bits of a NaN (a
  float that isn't a number), and how tests and coverage run on platforms with no test harness.
  The agent proposed these answers on 2026-11-24, and the owner accepted them the same day.
- **Decision** (the owner accepted the agent's proposal on 2026-11-24):
  - **Targets.** Linux on `x86_64-unknown-linux-gnu` and `aarch64-unknown-linux-gnu`; Windows on
    `x86_64-pc-windows-msvc` and `aarch64-pc-windows-msvc`; macOS on `aarch64-apple-darwin` and
    `x86_64-apple-darwin`; Android on `aarch64-linux-android` and `x86_64-linux-android`, which
    emulators and Chromebooks run; iOS on `aarch64-apple-ios`, with `aarch64-apple-ios-sim` for the
    simulator; and the web on `wasm32-unknown-unknown`. The library targets all eleven; the
    `lunite` command, the language server, and the debug adapter target Linux, Windows, and
    macOS.
  - **The JIT where it can't run.** On iOS and the web, `lunite-jit` compiles to nothing, so a
    host can turn the `jit` feature on for every target. There the default mode is `JitMode::Off`,
    and `Lua::new` refuses `On` and `Forced` with an error that names the target, as ADR-0022's
    refusal names the missing feature.
  - **The JIT where the system refuses.** Where the operating system refuses executable memory at
    run time, such as macOS for a hardened host without the `com.apple.security.cs.allow-jit`
    entitlement, a state in `JitMode::On` runs interpreted, and the host can ask the state whether
    its JIT is running. `JitMode::Forced` returns the error instead.
  - **Executable memory.** `mmap` and `mprotect` on Linux and Android; `VirtualAlloc`,
    `VirtualProtect`, `FlushInstructionCache`, and unwind tables registered with
    `RtlAddFunctionTable` on Windows; `mmap` with `MAP_JIT`, `pthread_jit_write_protect_np` on
    AArch64, and `sys_icache_invalidate` on macOS; and on Linux and Android for AArch64, the cache
    maintenance instructions, through inline assembly in `jit::memory`. ADR-0013 (proposed) lists
    them with its invariants.
  - **Services a browser lacks.** On `wasm32-unknown-unknown` the standard library has no clock
    and no source of randomness. `Options::clock` gives a state its wall clock and its processor
    clock; without one there, `os.time`, `os.clock`, and `os.date` with no time are absent.
    `Options::hash_seed` gives the seed; without one there, the state uses a fixed seed, and a host
    that runs untrusted scripts sets an instruction limit, which bounds hash flooding (ADR-0020).
    `io` and file-based `require` exist there only through a host's loader.
  - **Math.** A new crate, `lunite-math`, holds the functions, so constant folding, the VM's
    `**`, the JIT, and the `math` library share one implementation. Each result is within one unit
    in the last place of the exact value, and is computed with only addition, subtraction,
    multiplication, division, and square root, which IEEE 754 defines exactly, never with fused
    multiply-add or a platform's library. A stored file of inputs and result bits is checked on
    every target.
  - **NaN.** Every NaN prints as `nan`, as Python prints it, because processors give a new NaN
    different signs: x86-64 sets the sign bit in `math.huge - math.huge`, and AArch64 doesn't.
    `string.pack` still writes a NaN's bits as the processor made them, the one place they can
    differ.
  - **Tests.**
    - Rust's tests run natively on Linux, Windows, and macOS, on both processors. An x86-64 macOS
      build runs under Rosetta 2, Apple's translator, on an AArch64 runner if GitHub offers no
      Intel one.
    - On Android, `xtask` links the tests with the NDK's linker and runs them in the Android
      emulator through `adb`. On iOS, it runs them in the simulator through `xcrun simctl spawn`.
      The owner runs both on a device before each release.
    - On the web, the harness runs the conformance and extension scripts, the saved fuzz inputs,
      and the stored collection logs through `lunite`'s API. Rust's own unit tests, which its
      test harness can't run in a browser, run natively.
    - Coverage is measured on Linux, Windows, and macOS, and the floor holds on each, so code only
      one operating system compiles is covered there.
    - The hostile-input tests at the nesting limit also run on a thread with a 256 KB stack, so the
      parser and compiler fit the smaller stacks of mobile threads and browsers.
    - The file access policy's hostile-input tests include Windows paths: drive letters,
      backslashes, `..\`, and `\\?\` prefixes.
- **Consequences:**
  - Good: a host that builds for every target with one feature set and the default mode gets the
    JIT wherever one exists, with no code of its own per target.
  - Good: a hardened macOS host without the entitlement still runs, interpreted.
  - Good: a web host supplies the two services a browser lacks, and nothing else changes.
  - Bad: `JitMode::On` no longer guarantees compiled code; a host that needs it checks the state.
  - Bad: `string.pack` can still tell processors apart through a NaN's bits.
  - Bad: within one unit in the last place, not correctly rounded, so Lunite's math can differ
    from another correct library in the last bit.
  - Follow-up: M2.6 builds `lunite-math` and its stored results; M3.15 adds `Options::clock`;
    M3.8 prints NaN as `nan`; M3.25 builds the runners; M18.2 builds the executable memory of each
    operating system; M18.5 builds the fallback and the question the host asks.
- **Alternatives considered:**
  - Refusing `JitMode::On` where the system refuses executable memory: a host learns at once, but
    a hardened macOS host without the entitlement couldn't run at all.
  - Printing `-nan` and `nan` from the sign, as PUC-Rio does: matches PUC-Rio on each processor,
    but the same script would print differently on two targets.
  - Correctly rounded math, the closest float to the exact value every time: it would match every
    other correct library, but it takes longer to write and to run.
  - `wasm32-wasip1`, the WebAssembly System Interface, for the web: Rust's test harness runs there,
    but browsers don't provide it, and running it needs a third-party runtime.
- **Revisit when:** a host asks for `JitMode::On` to fail instead of falling back to the
  interpreter, or a target's math results differ from the stored bits.

## ADR-0029 — Show runtime errors with their source line, a caret, and a hint

- **Status:** Accepted; ADR-0056 settles which span an error gets, when the VM gathers a hint's
  data, and how `lunite::Error` carries them; ADR-0083 adds hints for Python's syntax and names
- **Date:** 2026-11-24
- **Context:**
  - The owner wants Lunite to stay easy to learn. On 2026-11-24 the owner asked the agent to
    draft this record as one of five improvements, and accepted it the same day.
  - A runtime error keeps PUC-Rio Lua 5.5.1's wording where Lunite shares the error, because
    scripts match on it ([`specs/vm.md`](specs/vm.md#errors)), and it names only a line:
    `game.lua:12: attempt to call a nil value (global 'pirnt')`.
  - Python 3.10 added "Did you mean" suggestions for misspelled names, and Python 3.11 prints the
    failing line with carets under the expression. Rust's compiler shows errors the same way, with
    hints. A learner who sees the expression and a likely fix spends less time on the error.
  - The tools' diagnostics already carry spans, labels, and notes
    ([`specs/diagnostics.md`](specs/diagnostics.md#the-diagnostic)), but runtime errors don't.
- **Decision** (the owner accepted the agent's proposal on 2026-11-24):
  - Each instruction's debug information records the byte span of the expression it came from, not
    only its line.
  - A runtime error's message stays exactly as it is, so `pcall` and scripts see no change. Beside
    it, `lunite::Error` carries the span and, where Lunite can work one out, a hint.
  - Lunite works out a hint only once an error reaches the host, never while the script runs:
    - for a name or field that isn't defined, the closest visible one within two edits, as in
      "did you mean `print`?";
    - for a local read before assignment, where an enclosing function has the same name,
      "add `nonlocal count`";
    - for `+` between a string and a number, "convert with `tostring(n)`, or use an f-string";
    - for indexing `nil` through `self` in a method called with `.`, "call it with `:`";
    - for a list index out of range, the list's length.
  - The `lunite` command and the debugger print a runtime error in the diagnostics' text format:
    the message, the file, line, and column, the source line with carets under the span, and the
    hint. `debug.traceback` keeps PUC-Rio's format.
- **Consequences:**
  - Good: a learner sees where an error happened and often how to fix it, and no script sees a
    different message.
  - Good: hints cost nothing until an error reaches the host.
  - Bad: debug information grows by a span for each instruction, in memory and in precompiled
    chunks.
  - Bad: each hint is code that must stay right, because a wrong hint misleads; each has a test.
  - Follow-up: M2.15 records the spans and builds the hints; M2.20 prints them in `lunite run`;
    M16.3 shows them in the debugger.
- **Alternatives considered:**
  - The hint inside the message string: every tool would show it, but scripts that match messages
    would break, and so would the comparison with PUC-Rio's wording.
  - Carets from line numbers alone: no new debug data, but a caret couldn't point inside a line.
- **Revisit when:** a user reports a hint that sent them the wrong way, or the spans make the
  conformance scripts' precompiled chunks more than a quarter larger.

## ADR-0030 — Give every state finite limits by default

- **Status:** Accepted; ADR-0075 adds the files `Options::trusted()` reaches, a new heap's limits,
  and the form of a limit's error; ADR-0099 makes `lunite run` use the defaults; ADR-0100 adds a
  limit on output, and lets a host stop a script by the clock
- **Date:** 2026-11-24
- **Context:**
  - Without a host limit, a state has no memory, instruction, or source-size limit
    ([`specs/sandbox.md`](specs/sandbox.md#limits)). The libraries already default to a safe set:
    `io`, `debug`, `package`, and most of `os` are off. ADR-0014 (proposed) makes the VM the
    sandbox, and ADR-0021 counts the instruction limit for each call from the host.
  - A host that forgets to set limits runs untrusted scripts with no bound: `while true do end`
    hangs it, and a table that keeps growing exhausts its memory.
  - On 2026-11-24 the owner asked the agent to draft this record as one of five improvements, and
    accepted it the same day.
- **Decision** (the owner accepted the agent's proposal on 2026-11-24):
  - `Options::default()` sets finite limits: 256 MB of memory, 1,000,000,000 instructions for each
    call from the host, and 16 MB for one chunk's source. Call depth and nesting keep their limits.
  - `Options::trusted()` grants every library and sets no limits, for a host that runs only its
    own scripts. `Limits::none()` turns the limits off and leaves the libraries as they are.
  - A limit error names the limit and the setting that raises it, such as
    `instruction limit of 1000000000 reached in one call (Limits::instructions)`.
  - `lunite run` uses `Options::trusted()`, because a person runs their own scripts there, and
    `lunite run --sandbox` uses the defaults.
  - M6.8's benchmarks check that no benchmark script reaches a default limit, and the numbers are
    revisited with those measurements.
- **Consequences:**
  - Good: a host that forgets the limits still bounds every script, so a hostile one ends with an
    error instead of a hang.
  - Good: a host reads the defaults in one place and raises the one it needs.
  - Bad: a host that embeds its own long-running scripts with the defaults gets a limit error, and
    must choose `Options::trusted()` or a higher limit.
  - Bad: the instruction counter runs by default; M6.8 measures what it costs.
  - Follow-up: M3.22 sets the defaults, `Options::trusted()`, and the messages.
- **Alternatives considered:**
  - No limits by default, as today: no surprise for trusted code, but every forgetful host is open.
  - `Options` with no default, so every host must choose: nothing is forgotten, but every example
    needs a page of settings.
  - A time limit: easy to understand, but wall-clock time differs between runs and machines, which
    the determinism of ADR-0018 forbids.
- **Revisit when:** a benchmark script, or a host's ordinary script, reaches a default limit.

## ADR-0031 — Specialize instructions in place in the interpreter

- **Status:** Accepted; ADR-0114 has M17.3 build it only once the owner accepts the JIT
- **Date:** 2026-11-24
- **Context:**
  - iOS and the web run only the interpreter (ADR-0027), and everywhere else so does every function
    the JIT hasn't compiled. A generic instruction such as `ADD` checks its operands' types each
    time it runs: integers, floats, strings, collections, or a metamethod.
  - CPython 3.11's specializing adaptive interpreter rewrites an instruction, once it has seen the
    same types, into a version for those types, and rewrites it back when they change. It was the
    largest part of a release that its notes say ran about 25% faster on average.
  - The baseline JIT needs to know which types each instruction saw
    ([`specs/jit.md`](specs/jit.md#baseline-tier)).
  - On 2026-11-24 the owner asked the agent to draft this record as one of five improvements, and
    accepted it the same day.
- **Decision** (the owner accepted the agent's proposal on 2026-11-24):
  - A prototype's code starts generic. After an instruction runs a fixed number of times with the
    same kinds of operands, the interpreter rewrites its opcode in place to a specialized form,
    such as an integer add, a float add, a read of a class instance's field slot, or a table read
    that remembers where a constant string key was found.
  - A specialized instruction checks its assumption first. When the check fails, it does the
    generic work, and after a fixed number of failures it rewrites itself back.
  - The specialized and generic forms give the same results, raise the same errors, and count the
    same work units (ADR-0020, ADR-0021), so limits stop a script at the same point either way.
    The counts are fixed numbers, so the same run rewrites the same instructions at the same
    moments every time.
  - Specialized opcodes exist only inside a state. `string.dump` writes the generic forms, and the
    verifier (ADR-0010) rejects a specialized opcode in a loaded chunk.
  - The baseline JIT reads the specialized opcodes as its record of the types each instruction
    saw.
  - Rewriting is safe Rust: the code is a vector of words in the prototype's arena slot.
- **Consequences:**
  - Good: every platform runs faster, iOS and the web most of all, since they have no JIT.
  - Good: the JIT gets its type feedback with no second mechanism.
  - Bad: many more opcodes, each specialized form tested against its generic one.
  - Bad: a prototype's code changes as it runs, so sharing compiled prototypes between states, which
    the backlog holds, needs a copy of the code in each state.
  - Follow-up: M17.3 builds it and measures it with M6.8's benchmarks; the differential tests also
    compare a run that specializes with one that doesn't.
- **Alternatives considered:**
  - A fast generic interpreter only: simpler, but every check runs every time.
  - Specializing at compile time from type annotations: free at run time, but most code has no
    annotations, and the VM never trusts them (ADR-0006).
  - A side table of caches without rewriting the opcode: the code stays fixed, but each
    instruction pays an extra lookup to find its cache.
- **Revisit when:** M17.3 measures the interpreted benchmarks less than 10% faster, or a bug traces
  to a specialized form that disagrees with its generic one.

## ADR-0032 — Grow strings and lists in place when only one place holds them

- **Status:** Accepted
- **Date:** 2026-11-24
- **Context:**
  - Strings can't change, and `+` joins two strings into a new one (ADR-0023), so `s += part` in a
    loop copies the whole string each time, and building a string from n parts takes time that
    grows with n². `xs = xs + [v]` copies a list the same way. The linter warns about it, and
    f-strings and `string.join` avoid it, but learners write the loop first.
  - CPython appends to a string in place when nothing else refers to it. Lunite counts
    references (ADR-0018), so it knows the same fact at no extra cost.
  - On 2026-11-24 the owner asked the agent to draft this record as one of five improvements, and
    accepted it the same day.
- **Decision** (the owner accepted the agent's proposal on 2026-11-24):
  - When the left operand of `+` is a string or a list that only the register receiving the result
    holds, as in `s = s + t` or `s += t` on a local, the VM appends to it in place instead of
    copying it. A string of 40 bytes or fewer, which the state interns, and any value with another
    reference, are copied as before.
  - The result equals what a copy would give, and nothing else can see the change, because nothing
    else refers to the value.
  - The buffer grows by Lunite's own rule and its bytes count by the fixed charges of ADR-0021.
    The JIT applies the same rule, so collections fall at the same points interpreted and
    compiled.
  - An append in place drops the string's cached hash.
  - `+=` keeps its meaning, `v = v + e`, so on a list that another variable also holds it makes a
    new list, unlike Python's `+=`, which extends the shared one.
- **Consequences:**
  - Good: the loop that learners write first runs in time that grows with n, not n².
  - Good: no new syntax and no new function.
  - Bad: the speed depends on whether a value is shared, so the same loop over a string that a
    table also holds stays slow; the lint rule stays for those cases.
  - Bad: the interpreter and the JIT must agree on the rule exactly, which the differential tests
    check.
  - Follow-up: M8.1 builds it in the VM, with a benchmark in `benches/lua/` that checks the time
    grows linearly; M17.5 and M18.3 apply it in compiled code.
- **Alternatives considered:**
  - Ropes, strings kept as trees of pieces: fast joins in every case, but every other string
    operation gets slower and more complex.
  - Python's in-place `+=` on lists: familiar to Python programmers, but a change to one variable
    would show through every other that holds the list, which `+=` on strings and numbers never
    does.
  - The lint rule alone: no VM change, but the slow loop stays the one learners write first.
- **Revisit when:** a benchmark shows the check for a single owner slowing `+` on shared strings, or
  a host reports a loop that stays slow because its string is shared.

## ADR-0033 — Start an interactive prompt from `lunite` with no arguments, in M3

- **Status:** Accepted
- **Date:** 2026-11-24
- **Context:**
  - The backlog holds "an interactive prompt for `lunite` with no arguments, as `lua` has",
    waiting for a user to ask. Python and Lua both start a prompt when run with no arguments, and
    learners try expressions there before they write a file.
  - With locals by default (ADR-0025), each line typed at a prompt is a chunk of its own, so every
    name a line assigns would be gone on the next line.
  - Arrow-key history and line editing need the terminal's raw mode, which takes `tcsetattr` or
    `SetConsoleMode`, and so `unsafe` code outside the JIT, which ADR-0013 (proposed) forbids.
  - On 2026-11-24 the owner asked the agent to draft this record as one of five improvements, and
    accepted it the same day.
- **Decision** (the owner accepted the agent's proposal on 2026-11-24):
  - `lunite` with no arguments starts a prompt when standard input is a terminal, which
    `std::io::IsTerminal` tells. Otherwise it runs standard input as a script, as `lua -` does.
  - A line that parses as an expression prints its value as an f-string's `!r` would write it, as
    Python's prompt does. A chunk that isn't finished continues on the next line, after a `...`
    prompt.
  - Each line compiles as if `global *` (ADR-0026) covered its top level, into a table for the
    session that falls back to the real globals, so `x = 1` on one line and `x` on the next work.
    Functions defined at the prompt keep local scoping inside.
  - Errors print as ADR-0029 shows them.
  - Line editing is the terminal's own until a way to set raw mode without `unsafe` code exists,
    which the backlog tracks.
  - The prompt uses `Options::trusted()` (ADR-0030), and `--sandbox` gives the defaults.
- **Consequences:**
  - Good: a learner tries code at once, and names persist between lines as in Python's prompt.
  - Bad: no arrow-key history at first; a user who wants it runs the prompt under a line-editing
    tool of their own.
  - Bad: a line at the prompt assigns into the session's table, while the same line in a file makes
    a local of its chunk.
  - Follow-up: M3.24 builds it; the backlog row for the prompt becomes one for line editing.
- **Alternatives considered:**
  - Keep the prompt in the backlog: no work now, but learners have nowhere to try code.
  - Each line's names lost, as Lua's prompt loses `local x`: simplest, but almost useless with
    locals by default.
  - Raw mode with `unsafe` code in `lunite-cli`: history from the start, but a second crate with
    `unsafe`, which ADR-0013 rules out.
- **Revisit when:** the standard library gains a way to set the terminal's raw mode, or a user
  reports being misled because a line behaves differently at the prompt than in a file.

## ADR-0034 — Give the host's handles no lifetime, and check their state when used

- **Status:** Accepted
- **Date:** 2026-11-24
- **Context:**
  - Every handle a host holds, such as `Value<'lua>`, `Table<'lua>`, or `Function<'lua>`, carries
    its state's lifetime, so using one after its state is dropped doesn't compile
    ([`specs/lunite.md`](specs/lunite.md)). A host that keeps a value across calls stores it
    in the state's registry and keeps the key instead.
  - Game hosts keep script callbacks in their own structures, such as an entity's `on_hit`
    handler. A lifetime parameter then spreads to every type that holds one, or the host goes
    through registry keys for each.
  - mlua, the most used Rust binding to Lua, dropped its `'lua` lifetime in version 0.10 for this
    reason, and checks a handle's state when it is used.
  - Lunite's handles are already checked: a handle names a slot and its generation (ADR-0011),
    and using a value with the wrong state already returns an error.
  - On 2026-11-24 the owner asked the agent to draft this record as one of four improvements to
    embedding, and accepted it the same day.
- **Decision** (the owner accepted the agent's proposal on 2026-11-24):
  - `Value`, `Table`, `Function`, `Thread`, `UserDataRef`, `LuaString`, `List`, `Tuple`, and `Set`
    have no lifetime parameter. Each holds its object's handle, a counted reference that keeps the
    object alive, and a weak link to its state, built on the standard library's `Rc` and `Weak`.
  - Using a handle checks that its state still exists and is the state it is used with. If the
    state is gone, the call returns `Error::StateDropped`; if it is another state, the error it
    returns today. Dropping a handle after its state is gone does nothing.
  - The registry stays, for hosts that want keys, but a host no longer needs it to keep a value.
- **Consequences:**
  - Good: a host's types hold Lunite values with no lifetime parameters, and a callback lives in
    an entity as any other field does.
  - Good: examples and documentation lose most of their lifetime annotations, which new Rust
    users find hard.
  - Bad: using a value after its state is dropped is an error at run time instead of a compile
    error, so one invariant of [`specs/lunite.md`](specs/lunite.md) changes.
  - Bad: each handle carries a link to its state, and each use checks it.
  - Bad: a handle kept inside a userdata's Rust data is a reference the loop collector can't see,
    so a loop through it lives until the state is dropped. A userdata's user values, which the
    collector sees, are the way to hold Lua values in one.
  - Follow-up: M2.18 builds the minimal API's handles this way, and M3.1 the rest.
- **Alternatives considered:**
  - Keep the lifetimes: the compiler catches every use after drop, at the cost of lifetimes in
    every host type.
  - Both, a handle with a lifetime and an owned one for storing: the strongest checks where a host
    wants them, but two of every type to learn.
  - Registry keys only: no new type, but every stored value becomes a lookup.
- **Revisit when:** a host reports a bug that a lifetime would have caught at compile time, or the
  check on each use shows above 2% of a host call's time in M6.8's benchmarks.

## ADR-0035 — Describe the host's API once, for its bindings, its declarations, and strict mode

- **Status:** Accepted; ADR-0088 takes the declared names from a chunk's environment, where an
  installed `Api` puts its names, not from the `Api`
- **Date:** 2026-11-24
- **Context:**
  - A host registers each function with `lua.globals().set(name, lua.create_function(...))`
    ([`specs/lunite.md`](specs/lunite.md)). The type checker and the language server learn the
    host's API only from declaration files written by hand
    ([`specs/types.md`](specs/types.md#declarations)), which drift from the Rust code they
    describe.
  - `lunite.md` leaves open how a host lists the globals it registers, so that strict mode and
    the type checker know them, and M8.3 must decide it.
  - On 2026-11-24 the owner asked the agent to draft this record as one of four improvements to
    embedding, and accepted it the same day.
- **Decision** (the owner accepted the agent's proposal on 2026-11-24):
  - A host describes the functions, constants, modules, and userdata types it gives scripts with an
    `Api` builder: each one's name, doc comment, and, for a function, its parameter names.
  - The types come from the Rust signature. A `TypeInfo` trait, which every `FromLua` and `IntoLua`
    type implements, gives each Rust type its Lunite type: `String` is `string`, `i64` is
    `integer`, `Vec<T>` is `list<T>`, and `Option<T>` is `T?`.
  - `lua.install(&api)` registers the bindings, and `api.declarations()` writes the same API as a
    declaration file, in the syntax M12.6 settles, which `lunite check`, the linter, and the
    language server read through `declarations` in `.lunite.lua`.
  - Strict mode takes the names an installed `Api` defines as the host's globals, which answers
    the open question in `lunite.md`.
  - `create_function` stays, for functions a host makes on the fly.
- **Consequences:**
  - Good: one description gives the bindings, the documentation on hover, completion, type
    checks, and strict mode's list of names.
  - Good: a host's tests can compare `api.declarations()` with the file it ships, so the two never
    drift.
  - Bad: a second way to register functions beside `create_function`.
  - Bad: a host function's types are only as precise as its Rust signature; a function that takes
    a `Value` shows as `any` unless the host says more.
  - Follow-up: M3.3 builds `Api`, `TypeInfo`, and `install`; M12.7 writes declarations from an
    `Api`; M8.3 reads the names.
- **Alternatives considered:**
  - Declaration files by hand: nothing to build, but they drift from the code.
  - An attribute macro such as `#[lunite::export]` on Rust functions: the tidiest syntax, but a
    procedural macro needs a Rust parser, which Lunite would have to write itself (ADR-0002).
  - Reading the host's doc comments from rustdoc's JSON output: no builder, but that output needs a
    nightly compiler.
- **Revisit when:** hosts often describe a function as `any` because its Rust signature can't say
  more, or Lunite gets a Rust parser of its own that a macro could use.

## ADR-0036 — Let a host add modules that `require` finds, without granting `package`

- **Status:** Accepted; ADR-0038 and ADR-0081 add the modules of script crates, which `require`
  finds after the host's; ADR-0071 settles the host's modules' cache and the error of a module not
  found
- **Date:** 2026-11-24
- **Context:**
  - `package` and `require` are off by default, and a host grants them with a module loader of its
    own ([`specs/sandbox.md`](specs/sandbox.md#libraries)). A sandboxed state that wants a `game`
    API therefore gets a global, and the globals of every API share one namespace.
  - Python and Lua programs organize code in modules, and a host often wants to ship scripts of its
    own inside its binary, which matters most on iOS, Android, and the web, where scripts may have
    no file system to load from.
  - On 2026-11-24 the owner asked the agent to draft this record as one of four improvements to
    embedding, and accepted it the same day.
- **Decision** (the owner accepted the agent's proposal on 2026-11-24):
  - `require` exists in every state. Without `package`, it finds only the modules the host added;
    with `package`, it searches those first and then `package`'s searchers.
  - `Lua::add_module(name, value)` registers a value, usually a table or one an `Api` built
    (ADR-0035), as the module `name`.
  - `Lua::add_source_module(name, source)` registers Lunite source that `require` compiles and
    runs on first use, as it does a file, so a host can ship scripts with `include_str!`.
  - A module loads once per state. Without `package`, scripts can't read or replace the cache of
    loaded modules, because `package.loaded` doesn't exist.
  - An unknown name raises `module 'x' not found`, with a hint naming the closest added module
    (ADR-0029).
- **Consequences:**
  - Good: APIs live in modules instead of globals, and a script says what it uses with
    `local game = require("game")`.
  - Good: a host bundles its scripts in its binary, on every platform.
  - Bad: `require` exists in sandboxed states, so a script can test which module names its host
    added.
  - Bad: two places modules come from when `package` is granted, which the order above settles.
  - Follow-up: M3.18 builds host modules, after M3.17.
- **Alternatives considered:**
  - Globals only, as today: nothing to build, but every API shares one namespace.
  - `package` with a loader the host writes, which already works: no new API, but every host
    writes the same loader, and granting `package` grants its searchers too.
  - An `import` statement, as Python has: familiar, but new syntax for what `require` already does.
- **Revisit when:** a host asks to hide which modules it added, or to load modules from somewhere
  `add_module` and `package` don't reach.

## ADR-0037 — Let scripts wait on the host, and let a budget pause a script instead of stopping it

- **Status:** Accepted; ADR-0066 settles what it left open: tasks run only from the host, a dropped
  task closes at the state's next operation, and a pause holds a task's whole chain of coroutines;
  ADR-0107 lets a comparison pause partway, and other work inside an instruction pass the budget
- **Date:** 2026-11-24
- **Context:**
  - Game and server scripts often wait: `wait(1.0)` until a later frame, or `await_input()` until
    the player acts. Lua's coroutines can yield, but a Rust function can't make the coroutine that
    called it yield ([`specs/vm.md`](specs/vm.md#coroutines)).
  - The instruction limit counts each call from the host (ADR-0021), and reaching it stops the
    script with an error that `pcall` can't catch (ADR-0014, proposed). A host that wants to spread
    a long script over several frames can't pause it.
  - On 2026-11-24 the owner asked the agent to draft this record as one of four improvements to
    embedding, and accepted it the same day.
- **Decision** (the owner accepted the agent's proposal on 2026-11-24):
  - **Host functions that yield.** A Rust function can return `Yield(values)`, which suspends the
    coroutine that called it with those values, as `coroutine.yield` would. Called outside a
    coroutine, it raises `attempt to yield from outside a coroutine`, as Lua's yield does.
  - **Tasks.** `Lua::spawn(function, args)` starts a function in a new coroutine and returns a
    `Task`. `Task::resume(values)` runs it until it yields, returns, or fails, and gives
    `Poll::Yielded(values)`, `Poll::Done(values)`, or `Poll::Failed(error)`. A host keeps tasks
    wherever it likes (ADR-0034), and dropping one closes its coroutine, running its
    pending `<close>` variables.
  - **Pause on budget.** A task spawned with `pause_on_limit` pauses instead of failing when a call
    runs out of instructions inside it, and `resume` gives `Poll::OutOfBudget`. The next `resume`
    continues it at the next instruction, with that call's fresh budget. A pause falls only between
    instructions: a library call that runs out partway, such as a long `string.rep`, still stops
    the task with the limit error, and so does the memory limit.
  - Compiled code hands the last instructions before the limit to the interpreter, so a task
    pauses at the same instruction interpreted and compiled, and the same run pauses at the same
    points every time (ADR-0018).
- **Consequences:**
  - Good: the `wait()` pattern that game scripts use works, with the host deciding when each task
    goes on.
  - Good: a host can run a long script a slice per frame, with no change to the script.
  - Bad: a paused script may stop between any two instructions, so state it shares with other
    scripts can be half updated; a host turns pausing on only for tasks that can bear it.
  - Bad: a task the host never resumes or drops holds its memory, until the state is dropped.
  - Follow-up: M3.14 builds yielding host functions, tasks, and pausing in the interpreter; M17.7
    and M18.3 pause compiled code at the same instruction.
- **Alternatives considered:**
  - Rust `async` functions as host functions: idiomatic Rust, but they need an executor, which
    Lunite would write itself, and every host would have to drive it.
  - Waiting written in Lua with `coroutine.wrap`: no API, but every host's scripts would carry the
    same scheduler code.
  - A thread for each script: real parallelism, but a state runs on one thread at a time, and
    threads would end the determinism of ADR-0018.
- **Revisit when:** a host needs a pause inside a long library call, or reports a script that a
  pause left half updated in a way pausing between instructions should prevent.

## ADR-0038 — Organize scripts into packages and modules, as Cargo organizes Rust code

- **Status:** Superseded in part by ADR-0081, which makes a package a Rust crate with Cargo's own
  manifest, lock file, and workspaces, in place of `Lunite.toml`'s. Its rules for modules, exports,
  namespaces, and the cache stay, as the owner chose on 2026-12-21, and ADR-0092 ends the modules'
  files in `.lit`. The owner had accepted it on 2026-12-19
- **Date:** 2026-11-25
- **Context:**
  - Lua finds a module by trying the patterns in `package.path`, such as `./?.lua`. Any file can
    `require` any other file those patterns reach, every module name shares one namespace, and
    nothing records a library's version. Lunite keeps that model: hosts add modules by name
    (ADR-0036), and the tools read `package.path` patterns from `.lunite.lua` (ADR-0016,
    proposed: a data-only configuration file).
  - Cargo, Rust's build tool, organizes code in packages. Each has a manifest, `Cargo.toml`, that
    names it, gives its version, and lists its dependencies, and a library crate whose modules are
    files under `src/`. A crate reaches only the crates its manifest lists, and a module is private
    unless it is marked `pub`. Rust programmers, who write every host, already know this model.
  - A package manager reads manifests that other people wrote, so it reads hostile input. npm's
    install scripts and Cargo's build scripts run a package's own code while it is installed or
    built, which is how many attacks on package registries work.
  - On 2026-11-25 the owner asked for a module system based on Cargo, so that package management,
    dependency management, and the architecture of a project are clear and modular. The agent's
    first draft used data-only Lua files, ADR-0016's format; the same day, the owner asked for
    TOML files used the way Cargo uses them instead.
- **Decision** (the owner chose TOML files, as Cargo uses them, on 2026-11-25):
  - **Packages.** A package is a folder whose manifest, `Lunite.toml`, has a `[package]` table
    with its name and its version. Its modules are the files under `src/`: `src/init.lua` is the
    root module, as `src/lib.rs` is a Rust library's, and the name `a.b` names `src/a/b.lua` or
    `src/a/b/init.lua`. `src/main.lua` is the package's program, which no module can require.
  - **TOML files, as Cargo's are.** The manifest is TOML 1.0.0 with Cargo's tables, such as
    `[package]`, `[dependencies]`, `[dev-dependencies]`, `[workspace]`, and `[lints]`, Cargo's
    kebab-case keys, and Cargo's workspace inheritance with `workspace = true`. The lock file
    (ADR-0039) and the package commands' `config.toml` files are TOML too. A TOML crate of
    Lunite's own, `lunite-toml`, reads, edits, and writes them (ADR-0002). Unknown keys are
    errors.
  - **Tool settings in the manifest.** `[lints]` holds each diagnostic code's severity, and
    `[tools]` the other settings ADR-0016 put in `.lunite.lua`, which goes away. A manifest with
    no `[package]` table holds settings for loose scripts or lists a workspace's members.
  - **Namespaces.** In a package, the first part of a name in `require` must be the package's own
    name, the name of a dependency its manifest lists, or a module the host added. A package sees
    no other package, as a Rust crate sees only the crates its manifest names. Two packages that
    depend on incompatible versions of one package each get the version they asked for.
  - **Exports.** A package's root module is public. Its other modules are private unless the
    manifest's `exports` lists them, and requiring a private module of another package raises
    `module 'x' is private to package 'y'`.
  - **One cache per state.** Each module loads once per state for each package version, in a
    cache that scripts can't read or replace.
  - **Workspaces.** A manifest with `workspace.members` makes a workspace, whose packages share
    one lock file (ADR-0039) and depend on each other by path.
  - **No package code runs to build or install it**: no build scripts and no install hooks.
  - **Hosts and tools.** The `lunite` crate installs the resolved packages in a state, reading
    their files through a loader the host supplies, and the analysis tools resolve every `require`
    through the same module graph. A new crate, `lunite-package`, holds the formats and the
    graph. [`specs/package.md`](specs/package.md) and [`specs/toml.md`](specs/toml.md) give the
    details.
- **Consequences:**
  - Good: each package says in one file what it is, what it uses, and what it offers, and the
    module graph matches the dependency graph, so a reader can see a project's architecture from
    its manifests.
  - Good: a Rust programmer reads a manifest, a lock file, and a config file at a glance, and any
    TOML library, in any language, can read them, so editors, CI scripts, and update bots need no
    Lua parser.
  - Good: private modules can change without breaking any dependent.
  - Good: installing or building a package runs none of its code, and a script can't swap another
    package's modules, even with `package` granted.
  - Good: a host bundles its packages in its binary and runs the same layout on every platform.
  - Bad: Lua code laid out for `package.path` needs a manifest and a `src/` folder to become a
    package; it still runs as loose scripts without one.
  - Bad: the manifest is a public interface, so a released key keeps its meaning, and a key
    renamed or removed is a breaking change.
  - Bad: Lunite writes, tests, and fuzzes a TOML parser and an editable TOML document of its
    own, beside its Lua parser (M4.1).
  - Bad: a name in `require` means different modules in different packages, so a tool must read
    the manifest to know what a `require` loads.
  - Bad: `.lunite.lua` goes away before any tool reads it, and with it ADR-0016's data-only
    Lua file.
  - Follow-up: M4.1 builds `lunite-toml`, the rest of M4 builds packages, and M12.3 reads the
    manifest and links files through the module graph.
- **Alternatives considered:**
  - Lua's `package.path` only, as today: nothing to build, but every file can reach every other,
    module names collide, and no file records a version.
  - LuaRocks rockspecs, Lua's existing package format: familiar to Lua users, but a rockspec is a
    Lua program that runs when it is read, many rocks build C modules that ADR-0017 (no Lua C API)
    rules out, and their code targets Lua's operators and 1-based indexes, not Lunite's
    (ADR-0023).
  - A data-only Lua manifest, in ADR-0016's format, which the agent drafted first: no second
    parser, and Lua users read it as Lua, but other tools need a Lua parser to read it, and it
    looks like nothing Cargo's users know. The owner chose TOML on 2026-11-25.
  - A manifest beside `.lunite.lua`: no change to ADR-0016, but two files with overlapping jobs.
  - Every module public, as in Lua: nothing to declare, but every file in a package becomes part of
    its interface.
  - An `import` statement: new syntax for what `require` does, which ADR-0036 also turned down.
- **Revisit when:** a package needs code that runs when it is built, or users ask for module names
  relative to the requiring module, such as `require(".lexer")`.

## ADR-0039 — Get dependencies from paths and Git, and pin them in a lock file, as Cargo does

- **Status:** Superseded by ADR-0081, before it was accepted: Cargo gets the dependencies and pins
  them
- **Date:** 2026-11-25
- **Context:**
  - Packages (ADR-0038) depend on other packages. Cargo gets them from a registry (crates.io), from
    Git, or from a folder, picks the newest version that meets each Semantic Versioning (SemVer)
    requirement, and records each choice in `Cargo.lock`, with a checksum for each download.
  - Downloading from a registry over HTTPS needs a client for Transport Layer Security (TLS), the
    protocol that encrypts HTTPS. The standard library has none, and
    `.claude/rules/dependencies.md` treats homemade cryptography as impossible to write safely
    here, so Lunite can't download over HTTPS itself without an exception to ADR-0002 (no
    third-party code). A checksum of each download needs a cryptographic hash, which runs into the
    same rule.
  - Git is part of the platform. It fetches over HTTPS and SSH, and it names each object by a hash
    of its contents, so a full commit hash pins every file under that commit.
  - A dependency's manifest and repository come from someone else. A manifest can name a path
    outside its repository, a URL that Git runs as a command (`ext::`), or a URL that Git reads as
    one of its options; a repository can hold symbolic links and submodules aimed outside its
    folder.
  - On 2026-11-25 the owner asked for dependency management based on Cargo.
- **Decision:**
  - **Sources.** A dependency comes from a folder (`path`) or a Git repository (`git`), at a tag,
    a branch, a full commit hash, or the newest version tag that meets a `version` requirement.
    `lunite` runs the `git` command to fetch, and holds no network code of its own.
  - **Versions.** Packages use SemVer 2.0.0, and requirements are written as Cargo writes them:
    `"1.4"` means at least 1.4.0 and below 2.0.0, and `"0.4"` at least 0.4.0 and below 0.5.0.
  - **Resolution.** For each package and each series of compatible versions, the resolver picks
    the newest version that meets every requirement in the graph. It backtracks when a later
    requirement rules out a choice, up to a step limit, and otherwise reports the conflicting
    requirements and the manifests that made them.
  - **The lock file.** `Lunite.lock`, at the root of a package or workspace, is TOML in the
    shape of `Cargo.lock`: a format `version`, then one `[[package]]` table for each package, with
    its name, version, dependencies, and, for Git, a `source` such as
    `git+<url>?tag=<tag>#<commit>` that ends in the full commit hash. It is sorted, and the same
    resolution writes the same bytes. `--locked` fails a command that would change it, and
    `--offline` starts no network operation.
  - **Config files.** `.lunite/config.toml` in a project's folder or a folder above it, and
    `config.toml` in the cache folder, hold settings for the package commands, nearer files first
    and flags over both, as Cargo's `config.toml` files do. They hold `[net] offline` and
    `[source] vendor`, and no key that names a program, so a project someone else wrote can't make
    `lunite` run one.
  - **Integrity from Git.** The commit hash in the lock file is the check that the code is the code
    that was resolved. Lunite writes no checksum of its own, so it needs no hash function.
  - **Hostile repositories.** Lunite starts `git` with no shell and with only the `https`,
    `ssh`, and `file` protocols allowed, writes `--` before every URL and ref, turns on Git's
    object checks, and never asks Git to check out files. It reads each commit's files through
    Git and writes them itself: only regular files, never a link, a submodule, or a path that
    leaves the package's folder. A path dependency inside a Git dependency must stay in its
    repository.
  - **One cache per user**, in `LUNITE_HOME` or `.lunite` in the home folder, as Cargo keeps
    `~/.cargo`, shared by every project on the machine.
  - **Commands.** `lunite new`, `init`, `add`, `remove`, `fetch`, `update`, `tree`, and
    `vendor`. `add` and `remove` edit the manifest through `lunite-toml`'s document, so its
    comments and layout stay, as with `cargo add`. `vendor` prints the `[source]` lines that make
    later commands read the vendored copies, as `cargo vendor` does.
  - **A registry later.** A registry that finds packages by name is planned as a Git repository
    that records each version's Git URL and commit, so it needs no new transport. Running a public
    one waits in the backlog.
  - **Scope.** This record covers the packages that a project's scripts depend on. Lunite's own
    Rust crates still follow ADR-0002.
- **Consequences:**
  - Good: Lunite has no network or cryptography code; Git does both, and the lock file's commit
    hashes pin every file.
  - Good: every run of a project uses the same code, and CI with `--locked` fails on a stale lock
    file.
  - Good: a hostile repository can't run a command, write outside its folder, or leave a link on
    the disk.
  - Bad: Git dependencies need Git installed; path dependencies don't.
  - Bad: without a registry, a dependency is named by its URL, and a moved repository breaks every
    manifest that names it.
  - Bad: a tag's owner can move it to another commit. A locked build keeps its commit, but the
    next `lunite update` follows the tag.
  - Bad: path and vendored dependencies have no hash to check, because there is no commit.
  - Follow-up: M4's other tasks build versions, resolution, the lock file, fetching, and vendoring;
    the backlog holds the registry, checksums, and HTTPS downloads.
- **Alternatives considered:**
  - A registry over HTTPS now, as crates.io is: what Cargo users know, but it needs a TLS client
    from a third party (ADR-0002).
  - LuaRocks as a source: many existing packages, but rockspecs run code, many rocks build C
    modules (ADR-0017), and their code targets Lua, not Lunite (ADR-0023).
  - Minimal version selection, as Go's modules use: it picks the oldest version that meets every
    requirement, so it never backtracks and repeats without a lock file, but a project gets a
    dependency's fixes only when someone raises a requirement, and Cargo's users expect the newest
    compatible version.
  - Vendoring only, with no fetching: no Git needed, but every update is a copy by hand.
  - A checksum of Lunite's own over each package's files: a check for path and vendored
    sources too, but it needs a cryptographic hash written here.
- **Revisit when:** the standard library gains TLS or a cryptographic hash, a user needs a
  dependency that Git can't fetch, or a public registry for Lunite packages is wanted.

## ADR-0040 — Call a Lunite package a crater

- **Status:** Superseded by ADR-0081, under which a Lunite package is a Rust crate and is called one
- **Date:** 2026-11-25
- **Context:**
  - ADR-0038 (packages and modules, as Cargo has, proposed) calls Lunite's unit of code a
    package: a folder whose manifest, `Lunite.toml`, names it, gives its version, and lists its
    dependencies. It is Lunite's counterpart of what Rust users call a crate, the name crates.io
    gives each package it lists.
  - The documents use "crate" for the Rust crates of this workspace, such as `lunite-syntax`,
    as Cargo and crates.io do, and "package" for Lunite's unit.
  - On 2026-11-25, the owner asked that the documents note that Lunite's crates will be called
    craters, and chose, when asked, Lunite's packages over the workspace's Rust crates as the
    thing renamed.
- **Decision** (the owner's choice on 2026-11-25): Lunite's package, the folder that a
  `Lunite.toml` with a `[package]` table describes, will be called a crater, as Rust users call
  a package a crate. The Rust crates of this workspace keep the name crate, as Cargo gives it.
  Until the rename, the documents say "package" and note the coming name where they define the
  term.
- **Consequences:**
  - Good: the name sets Lunite's unit apart from the Rust crates of the workspace, so a sentence
    that mentions both can't be misread.
  - Bad: a Rust programmer must learn one more word for a familiar idea.
  - Bad: until the rename, the documents use "package" for what will be a crater.
  - Follow-up: M4.2, which builds the manifest and waits on ADR-0038's acceptance, settles with the
    owner which names change with the term: the `[package]` table and its keys, the commands, the
    messages such as `module 'x' is private to package 'y'`, and the name of `lunite-package`.
- **Alternatives considered:**
  - Keep "package", ADR-0038's word: one less term, but the owner chose crater.
  - Call the workspace's Rust crates craters: the owner chose the packages instead, and Cargo,
    crates.io, and `Cargo.toml` would still call those crates.
- **Revisit when:** M4.2 settles which names in the manifest, the commands, and the messages
  change, or a user's issue shows the name confused with Rust's crates.

## ADR-0041 — Bound the parser at 197 levels of nesting everywhere, and the lexer by a host's limit

- **Status:** Accepted
- **Date:** 2026-11-26
- **Context:**
  - `docs/specs/sandbox.md` asks for a source-size limit, 16 MB by default and none under
    `Options::trusted()`, and a nesting limit at PUC-Rio Lua 5.5.1's, both enforced by
    `lunite-syntax` (M1.8). The crate had no type for a host's options.
  - PUC-Rio counts a level of nesting each time `lparser.c` calls `enterlevel`, and stops at 200
    nested C calls with `C stack overflow`. The levels a parse gets depend on the calls around it:
    measured on 2026-11-26, a file that `lua` runs nests 198 levels, a chunk that `load` reads from
    a script 197, and one that `load` reads inside `pcall` 196.
  - Lunite's parser calls itself for each level, in Rust, so a deeper limit risks a call stack
    that overflows, which ends the process. At 197 levels, a debug build needs at most 208 KB of
    stack.
  - PUC-Rio's `llex.c` gives `chunk has too many lines` at line 2^31 − 1 and `lexical element too
    long` about 2.9 GB into one token on a 32-bit target. Both need a source of gigabytes, which no
    test can build.
- **Decision** (the owner chose each of these on 2026-11-26, from the options M1.8 put):
  - The parser reads at most 197 levels of nesting everywhere, counted where `lparser.c` calls
    `enterlevel`, plus one for each conditional expression's `else` value. No host can raise it.
  - `lex` takes a `Limits`, whose `source_len` is 16 MB by default and `MAX_SOURCE_LEN` under
    `Limits::trusted()`, and refuses a longer source before it reads a byte.
  - The lexer gives neither `chunk has too many lines` nor `lexical element too long`: its lines
    are `u32` values and it keeps no buffer for a token, so it reads every source up to
    `MAX_SOURCE_LEN` bytes correctly.
- **Consequences:**
  - Good: no source can overflow the parser's call stack, and `load` from a script stops at the
    same depth, with the same message, as on PUC-Rio.
  - Good: one argument carries the source limit to the lexer, which the embedding API and the
    tools each fill from their own options.
  - Bad: a file nested 198 levels deep, which `lua` runs, doesn't load in Lunite, and a chunk
    that `load` reads inside `pcall` may nest one level deeper than on PUC-Rio.
  - Bad: a source of more than 2^31 − 2 lines, possible only under `Limits::trusted()`, loads,
    where PUC-Rio refuses it.
  - Follow-up: M1.11 cuts the memory that reading a source takes, which can reach gigabytes for
    16 MB of dense code, and decides how a state's memory limit counts it.
- **Alternatives considered:**
  - A host setting for the depth, capped at 197: more to the API for a limit that a host rarely
    needs to lower.
  - Counting the calls around the parse, as PUC-Rio does: Lunite's calls differ from PUC-Rio's,
    so the counts would still differ, and a fixed count is simpler to test.
  - A second lexing function for limited sources, `lex` unchanged: two entry points, and the
    default one would have no sandbox limit.
  - Lowering `MAX_SOURCE_LEN` below 2 GB, so neither lexer error can arise: it would refuse a
    single-line source of 3 GB, which 64-bit PUC-Rio loads.
- **Revisit when:** a target's tests overflow a 256 KB stack at the limit, or a script that runs
  on PUC-Rio fails in Lunite because of the nesting limit.

## ADR-0042 — Read a source in at most 176 bytes per byte, counted by a state's memory limit

- **Status:** Accepted
- **Date:** 2026-11-29
- **Context:**
  - M1.8 found that reading 16 MB of dense code takes gigabytes, and M1.11 asked how much memory
    reading a source may take for each of its bytes, and how a state's memory limit counts it. On
    2026-11-29, a scratch program that counts every allocation measured the peak of lexing,
    parsing, and building the compact tree for 16 MB of input, in a release build, on the x86-64
    Linux development machine (an Intel Core i7-11800H). For lines of `x = f(a, "s") + t.k[1] * 2`,
    the peak was 5.5 GiB, 353 bytes for each byte of source; for expressions nested to the limit,
    438 bytes per byte; and for statements as short as `f(a)` repeated, 880 bytes per byte, or
    13.75 GiB.
  - Most of it was events, which the parser keeps in two lists at the end of a parse, its own and
    the one `parse` returns. Each event of both lists took 64 bytes, because an `Event::Error` holds
    a whole `ParseError`, and 16 MB of dense code makes 31.7 million of them. The 10.6 million
    tokens took 32 bytes each, in lists that grow to twice the length they need.
  - ADR-0030 (finite limits by default) gives a state 256 MB of memory and 16 MB for one chunk's
    source by default. The memory limit doesn't count what reading a source takes, so a sandboxed
    script that calls `load` on 16 MB of dense code makes the host allocate gigabytes.
  - ADR-0021 (bytes counted alike on all targets) counts a state's bytes by fixed charges for each
    kind of object and for each element of each buffer, with each buffer sized by Lunite's own
    growth rule, so the count is the same on every target. M2.2 sets those charges, and M3.5
    enforces the memory limit.
  - On 2026-11-29 the agent put three budgets to the owner: 160 bytes per byte, from changes to
    how the parser stores its events, which a prototype measured at 116 bytes per byte for dense
    code and 143 for nesting at the limit; 112 bytes per byte, which also makes `Event::Start`
    carry the parser's links so the parser keeps one list; and 16 bytes per byte, which fits 16 MB
    into the default 256 MB and needs a compiler path with no token or event list. It also put
    three ways to count the memory: fixed charges as each list grows, a charge of the source's
    length times the budget before reading, or no count. The owner chose 160 bytes per byte and
    fixed charges.
  - The prototype had measured only dense code and nesting. With its changes, statements of one
    token per byte read at up to 197 bytes per byte, as `a=b;` repeated does, and the owner chose
    to keep 160 and cut more. After more cuts, among them tokens of 28 bytes and a compact tree's
    builder that keeps no block's statements among its items, no expression for an assignment's
    targets, and items of 24 bytes rather than 40, every input measured read within 148 bytes per
    byte but one: `f{}` repeated, at 165. There, the tokens, the 16-byte events that `parse`
    returns, and the tree's statements and expressions, all public types, alone take 163 bytes
    per byte. The owner then set the budget at 176 bytes per byte.
- **Decision** (the owner chose the first way to count on 2026-11-29, that a task of its own
  builds the charges, and the budget of 176 bytes per byte after the measurements above):
  - Reading a source into a compact tree, which is lexing it, parsing it, and building the tree,
    takes at most 176 bytes of heap at its peak for each byte of source, measured on the x86-64
    Linux development machine, so 16 MB takes at most 2.75 GiB. M1.11 meets it for every input it
    measured, and records the measurements in [`specs/syntax.md`](specs/syntax.md#limits).
  - A state's memory limit counts that memory by fixed charges, as ADR-0021 counts the heap.
    `lunite-syntax` charges a fixed amount for each element of each list it reads a source
    into, with each list sized by its own growth rule, against a budget of bytes in `Limits`, and
    refuses a source with an error of its own when a charge would pass the budget. The VM passes
    the bytes its state has left, and reports the refusal as its memory limit error.
  - M3.4 builds the budget and the charges, after M2.2 sets the memory spec's charges and growth
    rule, and before M3.5 enforces the memory limit.
- **Consequences:**
  - Good: 16 MB of every source measured reads in at most 2.6 GiB, where it took up to 13.75 GiB,
    and 16 MB of dense code in 1.3 GiB, 84 bytes per byte.
  - Good: from M3.4, a sandboxed script can't make the host allocate past its state's memory
    limit by calling `load`, and the count is the same on every target.
  - Bad: an `Event::Error` holds a `Box<ParseError>`, so code that matches a `ParseError` inside the
    event changes. No crate is published yet.
  - Bad: at 176 bytes per byte, a state with the default 256 MB can load at most about 1.5 MB of
    the densest code, where PUC-Rio, which compiles as it parses, loads far more. A host that loads
    large generated sources must raise its memory limit.
  - Bad: code that exists only to save memory: the parser keeps each of its own events in one
    word, with the kind of event in two bits of it, and the compact tree's builder counts the
    events before it builds, keeps a block's statements apart, and splits its items into forms
    of at most 24 bytes.
  - Follow-up: M3.4 builds the budget and the charges, M3.5 counts them in the memory limit, and
    M2.18's `Lua::load` passes the budget with the source limit. The backlog holds an `Event` of
    2 bytes, which would halve the memory of reading most sources.
- **Alternatives considered:**
  - 160 bytes per byte, the owner's first choice: `f{}` repeated reads at 165. Keeping it needs an
    `Event` of 2 bytes: `parse` would return its errors in a list of their own, and
    `Event::Token` would name no span, since the events name the tokens in order. That changes
    `parse`, `source_errors`, `diagnostics`, and about 40 callers, and was estimated at about
    110 bytes per byte at worst, not measured.
  - 112 bytes per byte: `Event::Start` would carry the links that the parser now keeps in a list
    of nodes, so the parser would keep one list of events, and both tree builders would follow the
    links. It is a larger change to the public `Event` type, estimated at 88–100 bytes per byte
    for dense code and not prototyped.
  - 16 bytes per byte, so that 16 MB fits the default memory limit: the compiler's path would keep
    no list of tokens or events, and would build the compact tree as it reads. It is a redesign of
    the parser's output, which ADR-0009 (one parser for the compiler and the tools) would have to
    allow.
  - A charge of the source's length times the budget before reading: simpler, but every source
    pays the densest code's cost, so a state with 256 MB couldn't load a 2 MB comment.
  - No count: the simplest, but a sandboxed script could make the host allocate 2.75 GiB past its
    memory limit with `load`.
- **Revisit when:** a source is found that reads past 176 bytes per byte, or a host can't load a
  source it needs because its memory limit refuses the reading.

## ADR-0043 — Hash strings with SipHash-1-3 of Lunite's own, and count intern table probes

- **Status:** Accepted
- **Date:** 2026-11-30
- **Context:**
  - M2.3 builds strings, the intern table that keeps one copy of each string of 40 bytes or fewer,
    and each state's hash seed. [`specs/vm.md`](specs/vm.md#strings) says the seed is random by
    default "so a script can't choose keys that collide", and ADR-0020 (reference keys hashed by
    handle, and probe steps bounded) says a fixed seed gives the same `pairs` order in every run.
    No document named the hash function.
  - A random seed keeps a script from choosing keys that collide only if the hash is a keyed
    pseudorandom function: one whose output no one can predict without its key. Weaker hashes have
    collisions that hold under every seed: Aumasson, Bernstein, and Boßlet showed them for
    MurmurHash and CityHash in "Hash-flooding DoS reloaded" (2012). SipHash, by Aumasson and
    Bernstein, was designed for this job. Rust's `HashMap` and CPython 3.12's string hash use
    SipHash-1-3, which runs one round for each 8-byte block of input and three to finish.
  - The hash must give the same bits on every target and with every Rust release, because a fixed
    seed must give the same `pairs` order everywhere (ADR-0020, and ADR-0021: bytes counted alike
    on all targets). The standard library's `DefaultHasher` computes SipHash-1-3 in Rust 1.100.0,
    but its documentation says its algorithm may change between releases. Its `SipHasher` computes
    SipHash-2-4, the paper's version, and is fixed, but deprecated since Rust 1.13.
  - `.claude/rules/dependencies.md` treats homemade cryptography as a security hole. SipHash is a
    keyed pseudorandom function, but here its only job is to keep scripts from choosing colliding
    keys: a bug in it would weaken that defense, and would expose no secret.
  - Interning probes a hash table keyed by the same hash. Under a seed a script knows, the script
    can make many short strings fall on one walk of that table, as ADR-0020 says it can for a Lua
    table, but ADR-0020 counts probe steps only for tables.
  - On 2026-11-30 the agent put four hashes to the owner: SipHash-1-3 of Lunite's own, whose
    rounds run as SipHash-2-4 in tests against the standard library's; the same code running
    SipHash-2-4 in production; the standard library's deprecated `SipHasher`; and PUC-Rio Lua's
    seeded shift-and-add hash. It also asked whether the intern table's probe steps should count
    as work units, as a table's do.
- **Decision** (the owner chose the first hash, and to count intern probes in M2.4, on
  2026-11-30):
  - Strings hash with SipHash-1-3, written in `lunite-vm`. A state's 64-bit seed expands into
    SipHash's 128-bit key as the first two outputs of SplitMix64 started from the seed. Tests run
    the same code as SipHash-2-4 against the standard library's `SipHasher` and the SipHash paper's
    test vector, check SipHash-1-3 against the hashes CPython 3.12 gives, and pin the hashes of a
    few strings under fixed seeds, so that any change to them fails.
  - Each probe step past the first in the intern table counts as one work unit, as a table's does
    under ADR-0020. M2.4, which builds that count for tables, builds it for the intern table too,
    and M3.5 enforces the instruction limit on both.
- **Consequences:**
  - Good: under a random seed, a script can't tell which strings collide, in the intern table or
    in a Lua table. Under a fixed seed, every target and every Rust release gives the same hashes,
    so the same `pairs` order.
  - Good: the hash uses no deprecated API, and the tests check it against two implementations
    written by others.
  - Bad: about 60 lines of hashing code of the project's own, checked by tests against references
    rather than reviewed by cryptographers. A bug would weaken the defense against crafted
    collisions.
  - Bad: the seed has 64 bits, so the key holds 64 bits of randomness, not 128.
  - Bad: how SipHash-1-3's speed compares with PUC-Rio's hash isn't measured yet.
  - Follow-up: M2.4 counts the intern table's probe steps with a table's; M3.5 enforces the limit
    on both and tests it against crafted strings; M3.15 passes a host's seed through; M6.8's
    benchmark scripts, which time Lunite against PUC-Rio, show what the hash costs in scripts
    that make strings.
- **Alternatives considered:**
  - SipHash-2-4 of the project's own: every hash in production checked directly against the
    standard library's, but 1.5 to 1.8 times the rounds of SipHash-1-3 for a string of 40 bytes
    or fewer.
  - The standard library's `SipHasher`: no hashing code of the project's own, but a deprecated API,
    and SipHash-2-4.
  - The standard library's `DefaultHasher`: SipHash-1-3 today, but unspecified, so a host built
    with another Rust release could get another `pairs` order under the same seed.
  - PUC-Rio Lua's hash, seeded: no pseudorandom function, so a random seed might not keep a script
    from finding collisions, which would leave only ADR-0020's counting.
  - Leave the intern table's probes uncounted: under a seed a script knows, making strings could
    be made to run long.
- **Revisit when:** M6.8's benchmarks show string hashing among the costs that keep a budget out of
  reach, or someone publishes a way to find SipHash-1-3 collisions without its key.

## ADR-0044 — Settle what name resolution leaves open about declarations and self-recursion

- **Status:** Accepted
- **Date:** 2026-11-30
- **Context:**
  - M2.5 builds the compiler's name resolution by ADR-0025 (locals by default, for the whole
    function) and ADR-0026 (the details of its four features). Building it raised questions that
    neither record answers.
  - ADR-0026 says a `global` or `nonlocal` declaration "must come before the function's first use
    of the name". It doesn't say whether a use inside a nested function counts. Python, whose
    `global` and `nonlocal` Lunite follows, counts only the function's own body.
  - Lua 5.5 allows a second declaration of a name that says otherwise, such as `global x` and then
    `global x <const>`, because its declarations last to the end of their block. Lunite's reach
    the whole function, so two that disagree can't both hold. Nor does either record say what a
    `nonlocal` declaration names when an enclosing function declares the name `global`.
  - ADR-0026 says `global *` "restores Lua's rule for porting", without saying what an assignment
    under it does to a name that an enclosing function's variable binds.
  - ADR-0026 lets a function-wide local assigned a function once compile to `SELF`, the running
    closure. But a function-wide local is one variable for the whole call, so a definition in a
    loop, or after a label that a `goto` jumps back to, assigns it again in the same call, and
    `SELF` would then give a different closure from the one the variable holds.
  - [`specs/compiler.md`](specs/compiler.md#self-recursion) said a closure nested in a
    self-recursive function "captures it as an ordinary upvalue of the outer closure". Read as an
    upvalue of the function for its own name, that would make the loop that `SELF` exists to avoid
    (ADR-0018: a deterministic loop collector on top of reference counting).
  - On 2026-11-30 the agent asked the owner three questions, which the owner answered then: what
    M2.5 ships as the compiler's first public API, since no code generator exists until M2.7; the
    wording of the two errors Lunite's scoping adds; and how the compiler finds the line PUC-Rio
    names for an assignment to a `<const>` variable, and the token its limit errors quote.
- **Decision** (the owner chose the first answer to each of the three questions on 2026-11-30, and
  accepted the rest, the agent's proposal, on 2026-12-01):
  - The compiler's first public API is `resolve`, which gives a `Resolution`: what each name means,
    each function's function-wide locals, and each function's upvalues. The code generator of M2.7
    and M2.8 reads it. `resolve` takes the source and its tokens as well as the compact tree.
  - Lunite's two scoping errors read `no enclosing variable for nonlocal 'x'` and
    `global 'x' declared after its use on line N` (or `nonlocal ...`), in the style of PUC-Rio's
    `label 'x' already defined on line N`.
  - A declaration is an error after any appearance of its name as a variable in the function's own
    body: a read, an assignment, a function statement's name, a local, a loop's variable, or a
    parameter. A use inside a nested function doesn't count, so two `global function`s can call
    each other whichever comes first.
  - A declaration that disagrees with the function's first declaration of the name is the same
    error, naming the first one's line: `global` and `nonlocal`, or `global` with and without
    `<const>`, where `global function` counts as `global` without. One that agrees is allowed, so
    `global x = 1` twice still raises Lua 5.5's `global 'x' already defined` when it runs.
  - A `nonlocal` declaration looks for its variable from the enclosing function out, and stops at
    one that declares the name `global`: that is `no enclosing variable`, as in Python.
  - Under `global *`, an assignment to a name that nothing else declares follows Lua's rule: it
    assigns the variable in scope, in its own function or one around it, or else a global, which
    `global <const> *` makes read-only.
  - A function-wide local compiles to `SELF` in its function's body only when its one assignment is
    a function, made in the function that owns the local, where it can run at most once in a call:
    in no loop, and after no label in a block still open.
  - A closure nested in a self-recursive function gets that function from an upvalue whose source
    is the running closure of the function around it, which the code generator loads with `SELF`.
    No closure holds a reference to itself.
- **Consequences:**
  - Good: the rules for declarations are Python's where Python has one, so they read as Python
    programmers expect, and no rule makes a whole function's meaning depend on the order of two
    declarations.
  - Good: a ported chunk under `global *` assigns the locals it assigned in Lua 5.5.
  - Good: `SELF` never changes what a script computes, and a self-recursive function and the
    closures inside it make no loop.
  - Good: the errors Lunite shares with Lua 5.5 give PUC-Rio's message and line, which the
    tokens make possible for the limit errors that quote the next token.
  - Bad: `global x` then `global x <const>`, which Lua 5.5 accepts, is a compile error.
  - Bad: a `function f()` in a loop keeps an upvalue for `f`, so its closure refers to itself and
    the loop collector frees it.
  - Bad: the compiler's API takes three inputs where the compact tree alone would do for most of
    the work.
  - Follow-up: M2.7 and M2.8 build the code generator from the resolution, load `SELF` for the
    nested closures that capture it, and emit `CHECKASSIGNED` where a read needs it; M2.18 runs
    `tests/conformance/compile_errors.lua` and the extension scripts of the scoping rules; M13.2's
    porting rules can point at the declarations these rules refuse.
- **Alternatives considered:**
  - For the API, the owner was offered a `compile` function that emitted prototypes only for the
    statements the tests need, with an error for every other statement until M2.7 and M2.8.
  - For the wording, Python's: `no binding for nonlocal 'x' found` and
    `name 'x' is used prior to global declaration`.
  - For the line, a field in each assignment target of the compact tree with the offset of the
    token after it, which would add to the 176 bytes of memory that each byte of source may take
    (ADR-0042), or the target's own line, which differs from PUC-Rio's when a line break comes
    before the `=`.
  - Counting uses in nested functions too: closer to the words of ADR-0026, but it would refuse
    global functions that call each other.
  - Letting a later declaration win, as Lua 5.5's do: a name would mean one thing in part of a
    function and another in the rest, which ADR-0026's function-wide declarations rule out.
  - Making `global *` cover only the names its own function assigns, or turn every name global:
    the first breaks ported chunks that assign a global in a nested function; the second makes a
    ported chunk's assignments miss the locals of the functions around them.
  - An ordinary upvalue for nested closures: simpler, but it makes the loop `SELF` exists to avoid.
- **Revisit when:** a port of a Lua 5.5 program meets one of the declarations these rules refuse,
  or M2.18's conformance scripts show a compile error whose message or line differs from
  PUC-Rio's.

## ADR-0045 — Ship a partial `compile` in M2.7, check folding with an evaluator in the test, and fold joins up to 40 bytes

- **Status:** Accepted
- **Date:** 2026-12-01
- **Context:**
  - M2.7 builds the compiler's code generator for expressions, its register allocation, and
    constant folding ([`specs/compiler.md`](specs/compiler.md#registers-and-expressions)). M2.8
    compiles the statements that control flow: `if`, `while`, `repeat`, both `for` loops, `goto`,
    labels, `break`, and `<close>` variables. An expression can't be compiled on its own: it sits in
    a statement, and a function expression holds a body of statements, so M2.7 must compile some
    statements too. ADR-0044 (the rules for declarations and self-recursion that name resolution
    settled) made `resolve` the compiler's first public API, after the owner turned down a
    `compile` that emitted prototypes for part of the language, because no code generator existed
    yet.
  - M2.7's `Accept` line says folded and unfolded constant expressions give the same values, at
    overflow, division by zero, and `**` of integers. Nothing runs bytecode until the interpreter
    loop of M2.9 and the operators of M2.10.
  - [`specs/compiler.md`](specs/compiler.md#registers-and-expressions) folds `+` on string
    constants, which PUC-Rio Lua 5.5.1 never does for its `..`. With no limit on the result, a
    `<const>` local can join another with itself, `local b <const> = a + a`, so each line doubles a
    string, and 30 lines of source build gigabytes while the chunk compiles. A chain such as
    `"a" + "a" + "a"` copies the whole string at each step, so its cost grows with the square of its
    length.
  - On 2026-12-01 the agent asked the owner three questions: what M2.7 ships as the code
    generator's API, how M2.7 checks folding before anything runs bytecode, and what limit string
    folding takes.
- **Decision** (the owner chose the first answer to each of the three questions on 2026-12-01):
  - M2.7 ships a public `compile`, which takes a chunk's source, tokens, and compact tree and
    returns its main `Prototype`. It compiles every expression, and the statements that only
    evaluate and store values: `local`, `global`, assignment, calls, `return`, `do`, and the three
    function statements. Each statement that M2.8 builds returns an error of a kind of its own until
    then, and M2.8 removes that kind.
  - A property test compiles each generated constant expression twice: as written, which folds,
    and with each literal read from a local that isn't `<const>`, which can't fold. A small
    evaluator in the test, written from [`specs/language.md`](specs/language.md#meanings) apart
    from the folder, runs the code that didn't fold, and the test compares the values or errors.
    M2.10 runs the same comparison through the VM's operators.
  - `+` on two string constants folds only when the joined string is 40 bytes or fewer, the length
    of the short strings that the VM interns ([`specs/vm.md`](specs/vm.md#strings)). A longer join
    runs when the code runs.
- **Consequences:**
  - Good: the tests drive the entry point that `load` will call, and read the prototypes it
    returns, so M2.8 adds statements to working code instead of moving tests.
  - Good: the folder is checked against code that computes the same values another way before the
    VM exists, and M2.10 checks it again against the VM.
  - Good: folding a string costs at most 40 bytes for each `+` in the source, however `<const>`
    locals combine.
  - Bad: until M2.8, `compile` refuses chunks that use the statements M2.8 builds, and its error
    enum has a kind that M2.8 removes. No crate is published, so the removal breaks no one.
  - Bad: the evaluator in the test is a second model of the arithmetic, which can share a misreading
    of the spec with the folder; M2.10's run through the VM catches that.
  - Bad: a join longer than 40 bytes of two constants runs each time its code runs.
  - Follow-up: M2.8 builds the rest of the statements and removes the error kind; M2.10 reruns the
    folding comparison through the VM.
- **Alternatives considered:**
  - For the API, building every statement in M2.7 as well, which merges M2.8 into it; or keeping
    `compile` inside the crate until M2.8, with unit tests in `src/`.
  - For the check, moving the comparison with run time to M2.10, with M2.7 checking the folder only
    against a model of each expression's value.
  - For strings, folding no joins, as PUC-Rio folds no `..`.
- **Revisit when:** M2.10's run of the folding comparison through the VM finds a value that the
  evaluator in the test and the folder agreed on and the VM doesn't, or M6.8's benchmarks show
  joins of constants longer than 40 bytes among the costs that keep a budget out of reach.

## ADR-0046 — Run every instruction but the operators in M2.9, with native functions that can't call back

- **Status:** Accepted
- **Date:** 2026-12-01
- **Context:**
  - M2.9 builds the interpreter loop, frames, calls, returns, multiple results, varargs, named
    vararg tables, and proper tail calls ([`specs/vm.md`](specs/vm.md#the-interpreter)). Later
    tasks build the rest of what the instructions mean: M2.10 the operators and the tests of truth,
    M2.11 metamethods, M2.14 errors as values with their positions and variable names, and M2.13
    lists and tuples. The loop must do something with every opcode before those tasks land.
  - M2.9's first `Accept` line asks that 10,000,000 tail calls in a loop use the stack of one. A
    Lua loop that counts down needs `-` and a comparison, which M2.10 builds.
  - [`specs/vm.md`](specs/vm.md#the-interpreter) says the interpreter calls native functions, the
    ones written in Rust, but no task names building them, and M2.17's base library needs them.
  - ADR-0045 (a partial `compile` in M2.7) settled the same kind of split for the compiler, with an
    error of a kind of its own for each statement M2.8 built.
  - On 2026-12-01 the agent asked the owner two questions: what M2.9's loop does with the
    instructions later tasks own, and how much of native functions M2.9 builds.
- **Decision** (the owner chose the first answer to each question on 2026-12-01):
  - M2.9's interpreter runs every instruction but the operators, from `ADD` to `LEN`; the tests,
    from `EQ` to `TESTSET`, and `NOT`; the f-string instructions `REPR`, `FORMAT`, and `JOIN`; and
    the list instructions `NEWLIST`, `APPEND`, and `TUPLE`. Each of those raises
    `Error::NotRunYet`, which names its opcode, until M2.10 or M2.13 builds it; M2.13 removes the
    kind. Tables are read and written without metamethods, so indexing a value that isn't a table
    or calling one that isn't a function raises PUC-Rio Lua 5.5.1's message without the variable's
    name, and a `<close>` variable takes only `nil` and `false`.
  - M2.9 builds native functions as calls that run to their end: a `NativeFunction` is a Rust
    `fn` that gets a `NativeCall`, which holds its arguments and the heap, and pushes its results.
    It can't call back into Lua until M2.14 and M2.16 settle how `pcall` calls a function and how a
    coroutine yields across a native call. The test of tail calls counts down with a native
    function.
- **Consequences:**
  - Good: each later task adds meanings to a loop that already runs every other instruction, and
    its tests already have a way to run code.
  - Good: the test of tail calls runs with M2.9 alone.
  - Good: a native function never runs the interpreter inside itself, so nested calls never use
    the Rust stack, and no limit on nested native calls is needed until natives can call back.
  - Bad: until M2.10, a script can't compute, compare, or branch on a value, so M2.9's tests reach
    their results with loops, tables, and native functions.
  - Bad: the native function API changes when M2.14 and M2.16 let natives call Lua. No crate is
    published, so the change breaks no one.
  - Follow-up: M2.10 runs the operators and the tests of truth, and M2.13 the list instructions,
    each removing its opcodes from the error; M2.11 adds metamethods to indexing, calls, and
    `<close>`; M2.14 adds positions and variable names to runtime errors; M2.14 and M2.16 let a
    native function call Lua.
- **Alternatives considered:**
  - For the instructions, running the number-only forms of the operators and tests in M2.9, which
    splits each operator between two tasks; or building every operator in M2.9, which merges M2.10
    into it.
  - For native functions, building none until M2.17, which leaves the test of tail calls needing
    the operators of M2.10.
- **Revisit when:** M2.14's `pcall` or M2.16's coroutines need a native function to call Lua in a
  way that `NativeCall` can't grow to allow.

## ADR-0047 — Check M2.10's scripts in the VM's tests, leave what needs later tasks to them, keep `**`'s IEEE results, and record the operators' messages

- **Status:** Accepted
- **Date:** 2026-12-02
- **Context:**
  - M2.10 builds the operators, truth, `in`, `is`, and number-to-string conversion
    ([`specs/language.md`](specs/language.md#meanings), [`specs/vm.md`](specs/vm.md#the-interpreter)).
    Its `Verify` line runs `cargo test -p lunite --test conformance`, the runner that M2.18
    builds, and its scripts print with `print`, which M2.17 builds. M2.18 depends on M2.17, and
    M2.17 on M2.10, M2.11, and M2.14, so M2.10 can't run its own `Verify` line. M1.6 and M2.4 met
    the same problem by checking their scripts in their own crate's tests until M2.18.
  - Three of M2.10's parts need later tasks. Truth calls `__bool` (ADR-0026: the details of truth),
    which needs metatables, which M2.11 builds. The f-string instruction `FORMAT` needs Python's
    format-spec language, which M3.8 builds with `format` and `__format`. `JOIN` writes `tostring`
    of each part and `REPR` a string quoted as `string.format("%q")` quotes it; `tostring` of a
    table, a function, or a native function prints an object ID (ADR-0019: objects print as IDs,
    never addresses), which M2.17 assigns, or calls `__tostring`, which M2.11 builds.
  - [`specs/math.md`](specs/math.md#accuracy-and-method) says the VM decides which of
    `lunite_math::pow`'s results raise an error, such as zero raised to a negative power, while
    [`specs/language.md`](specs/language.md#meanings) names division-by-zero errors only for `/`,
    `//`, and `%`. Python raises an error for `0.0 ** -1` and for a finite `**` whose result
    overflows; PUC-Rio Lua 5.5.1 gives `inf` for both.
  - ADR-0023 (Python's operators) asks M2.10 to record the operators' messages. On 2026-12-01,
    PUC-Rio Lua 5.5.1 gave these for errors that Lunite shares with it:
    `attempt to perform arithmetic on a nil value`; `attempt to add a 'string' with a 'number'` for
    `"abc" + 1`, from its string library; `attempt to divide by zero` for an integer `1 // 0`;
    `attempt to perform 'n%0'` for an integer `1 % 0`; `number has no integer representation` for
    `3.5 | 1`; and `attempt to compare number with nil` for `x > 1` when `x` is `nil`.
  - On 2026-12-01 the agent asked the owner four questions: how M2.10 checks its scripts, where the
    parts that need later tasks go, whether `**` raises errors, and which messages the operators
    give.
- **Decision** (the owner chose the first answer to each of the four questions on 2026-12-02):
  - **The scripts run in the VM's tests.** M2.10 adds `tests/conformance/arithmetic.lua` and
    `tests/conformance/tostring.lua`, with their twins and the twins' output recorded by PUC-Rio
    Lua 5.5.1, and `tests/extensions/operators.lua` and `tests/extensions/truth.lua`, with output
    written from the spec. A test in `crates/vm/tests/` compiles each script and runs it through
    `Vm`, with a `print` of the test's own that writes `nil`, booleans, numbers, and strings, and
    compares what it prints with the `.out` file byte for byte. M2.10's `Verify` line becomes
    `cargo test -p lunite-vm --locked`, and M2.18's runner takes the scripts over.
  - **Each part that needs a later task moves to it.** M2.10 builds truth for every value without a
    metatable, which is every value until M2.11, and `JOIN` and `REPR` for `nil`, booleans,
    numbers, and strings. `__bool` moves to M2.11, `FORMAT` to M3.8, and `JOIN` and `REPR` of every
    other value to M2.17. Until then each raises `Error::NotRunYet`, so M3.8, not M2.13, removes
    that kind. The question offered M2.17 as the task that removes it, but `FORMAT` moves to M3.8,
    which comes after M2.17.
  - **`**` keeps the results of IEEE 754.** No pair of numbers makes `**` raise an error: `0 ** -1`
    and `10.0 ** 400` are both `inf`, as `lunite_math::pow` gives them by Annex F of the C
    standard, and as PUC-Rio Lua 5.5.1 gives them.
  - **The operators' messages.** An error that Lua 5.5 also raises keeps PUC-Rio Lua 5.5.1's
    message, and the errors Lunite adds follow its style:

    | Expression | Message |
    | :- | :- |
    | `nil + 1`, `-{}` | `attempt to perform arithmetic on a nil value`, naming the first operand that isn't a number |
    | `"10" + 1`, `1 - "a"`, `-"a"` | `attempt to add a 'string' with a 'number'`, with the event and both operands' types, as PUC-Rio's string library words it |
    | `{} \| 1`, `"a" \| 1` | `attempt to perform bitwise operation on a table value`, naming the first operand that isn't a number |
    | `3.5 \| 1` | `number has no integer representation` |
    | `3.0 \| 1`, `~2.0` | `attempt to perform bitwise operation on a float value` |
    | `1 / 0`, `1 // 0`, `1.0 // 0.0` | `attempt to divide by zero` |
    | `1 % 0`, `1.0 % 0.0` | `attempt to perform 'n%0'` |
    | `1 << -1` | `attempt to shift by a negative count` |
    | `+"a"`, `+nil` | `attempt to perform arithmetic on a string value` |
    | `1 < "x"`, `{} < {}` | `attempt to compare number with string`, `attempt to compare two table values` |
    | `#nil` | `attempt to get length of a nil value` |
    | `1 in 2` | `attempt to test membership in a number value` |
    | `1 in "abc"` | `attempt to test membership of a number value in a string` |

- **Consequences:**
  - Good: M2.10 is checked and ticked in its own milestone's order, and M2.11 is unblocked.
  - Good: each part is built once, by the task that has what it needs, instead of as a stand-in
    that a later task replaces.
  - Good: `**` agrees with PUC-Rio Lua 5.5.1, so the twin of `arithmetic.lua` checks it, and a
    script never needs to guard a power against an error.
  - Good: a script that matches on a message Lua 5.5 shares gets PUC-Rio's text.
  - Bad: until M2.18, the scripts run with a `print` written in the test rather than the base
    library's, so a difference between the two shows up only then.
  - Bad: until M2.11, `__bool` has no effect, because no value has a metatable; until M2.17, an
    f-string field that holds a table or a function raises `Error::NotRunYet`; and until M3.8, so
    does a field with a spec.
  - Bad: `0 ** -1` gives `inf` where Python raises an error, so a Python programmer can miss a
    power of zero.
  - Bad: the message for `"10" + 1` names an addition, where the script may have meant to join
    strings.
  - Follow-up: M2.11 adds `__bool` and its cases to `tests/extensions/truth.lua`; M2.17 runs `JOIN`
    and `REPR` on every value; M3.8 runs `FORMAT` and removes `Error::NotRunYet`; M2.18's runner
    runs the four scripts; M2.14 adds the variable's name, such as `(local 'x')`, to each message.
- **Alternatives considered:**
  - For the checks, leaving M2.10 unticked until M2.18's runner runs its scripts, which blocks every
    later task of M2.
  - For the scope, moving every f-string instruction to M3.8, so that no f-string runs until then.
  - For `**`, Python's errors: zero raised to a negative power raises the division-by-zero error,
    and a finite power that overflows raises an overflow error.
  - For the messages, Python's wording for the errors Lua lacks, such as
    `unsupported operand type(s) for |: 'float' and 'int'` and `negative shift count`.
- **Revisit when:** a user reports a bug that Python's error for `0 ** -1` would have caught, or
  M2.18's runner prints something different from what the VM's tests printed for the same script.

## ADR-0048 — Check M2.11's scripts in the VM's tests, build the metamethods the VM reads, read `__mode` at `setmetatable`, and send warnings to a host sink

- **Status:** Accepted
- **Date:** 2026-12-02
- **Context:**
  - M2.11 builds metatables, metamethods, finalizers, and weak tables
    ([`specs/vm.md`](specs/vm.md#metamethods), [`specs/memory.md`](specs/memory.md)). Its `Verify`
    line runs `cargo test -p lunite --test conformance`, the runner that M2.18 builds after it,
    and its scripts need `print`, `setmetatable`, `collectgarbage`, and `pcall`, which M2.14 and
    M2.17 build. M2.10 met the same problem, and ADR-0047 (M2.10's scripts checked in the VM's
    tests) ran its scripts in `crates/vm/tests/scripts.rs` with a `print` of the test's own.
  - Some events of §2.4 of the manual are read only by library functions that don't exist yet:
    `__tostring` and `__name` by `tostring`, `__metatable` by `getmetatable` and `setmetatable`, and
    `__pairs` by `pairs`, all in M2.17, and `__format` by the f-string instruction `FORMAT`, which
    M3.8 builds (ADR-0047). `__close` gets the error object when an error closes a variable, and
    errors become Lua values in M2.14.
  - Reference counting must know, at each store into a table, whether the table holds the reference
    weakly, so that it counts it or not. PUC-Rio Lua 5.5.1 reads a table's `__mode` only when it
    collects, so a script there may set `__mode` in a metatable after `setmetatable` has given it
    to a table.
  - An error in a finalizer becomes a warning in Lua 5.5, which PUC-Rio Lua 5.5.1's `luaE_warnerror`
    words as `error in __gc (` and the error's message and `)`, and sends to the host's warning
    function. The standalone `lua` drops warnings until a script calls `warn("@on")`. Lunite had
    no warning system, and the memory spec has a state's finalizers run when the state is dropped,
    when nothing else of the state can reach the host.
  - On 2026-12-02 the agent asked the owner four questions: how M2.11 checks its scripts, which
    metamethods it builds, when `__mode` takes effect, and where warnings go.
- **Decision** (the owner chose the first answer to each of the four questions on 2026-12-02):
  - **The scripts run in the VM's tests.** `crates/vm/tests/scripts.rs` runs
    `tests/conformance/metamethods.lua` and the scripts in `tests/extensions/gc/` through `Vm`,
    with test-written `print`, `setmetatable`, `getmetatable`, `rawget`, `rawset`, `rawequal`, and
    `rawlen`, and a `collectgarbage` that does nothing but let the safe point after its call run the
    pending finalizers. The scripts call no `pcall`, so Rust tests in `crates/vm/tests/` check the
    errors that metamethods raise, and M2.14's `tests/conformance/errors.lua` prints them. M2.11's
    `Verify` line becomes `cargo test -p lunite-vm --locked`, and M2.18's runner takes the scripts
    over.
  - **M2.11 builds the events the VM reads.** These are the arithmetic and bitwise events,
    `__len`, `__eq`, `__lt`, `__le`, `__index`, `__newindex`, `__call`, `__close` when a block, a
    loop, or a return closes a variable, `__contains`, `__bool`, `__gc`, and `__mode`, with a
    metatable for each table and one for each other type, which the string library and
    `debug.setmetatable` will set. `__tostring`, `__name`, `__metatable`, and `__pairs` move to
    M2.17, with the functions that read them; `__format` stays with M3.8; and `__close` when an
    error closes a variable moves to M2.14.
  - **`__mode` takes effect at `setmetatable`.** A table's weak mode is read when `setmetatable`
    gives it a metatable, as an object is marked for finalization then (§2.5.3 of the manual). A
    later change to the metatable's `__mode` takes effect at the table's next `setmetatable`.
  - **Warnings go to a sink the host sets.** A state holds an optional warning sink, a Rust closure
    that gets each whole warning, such as `error in __gc (attempt to call a nil value)`. A state
    without one drops its warnings, as `lua` does until `warn("@on")`. Warnings raised while the
    state is dropped still reach the sink. M2.17's `warn` and M3.1's embedding API build on it.
- **Consequences:**
  - Good: M2.11 is checked and ticked in its milestone's order, and M2.12, M2.13, and M2.14 are
    unblocked.
  - Good: each event is built by the task that has what reads it, and no helper lands before
    anything calls it.
  - Good: a store into a table counts or skips its references in constant time, with no list of
    the tables that share a metatable.
  - Good: a host sees every warning, those of the finalizers that run when a state is dropped
    included, without draining a list.
  - Bad: until M2.18, the scripts run with test-written functions rather than the base library's,
    so a difference between the two shows up only then.
  - Bad: a script that sets `__mode` after `setmetatable` keeps a strong table, where PUC-Rio Lua
    5.5.1 makes it weak at its next collection. This is a new intended difference from PUC-Rio,
    which [`specs/memory.md`](specs/memory.md#weak-tables) records.
  - Bad: until M2.14, an error doesn't call `__close`, so a `<close>` variable stays open when an
    error leaves its block.
  - Bad: the `Vm` holds a boxed closure, so it implements `Debug` by hand.
  - Follow-up: M2.14 calls `__close` with the error object when an error leaves a block; M2.17
    builds `tostring` with `__tostring` and `__name`, `getmetatable` and `setmetatable` with
    `__metatable`, `pairs` with `__pairs`, and `warn` on the sink; M3.1 gives the sink to hosts
    through `lunite`; M2.18's runner runs the scripts.
- **Alternatives considered:**
  - For the checks, leaving M2.11 unticked until M2.18's runner runs its scripts, which blocks every
    later task of M2.
  - For the scope, building heap helpers for `__tostring`, `__name`, `__metatable`, and `__pairs`
    now, for M2.17 to wrap.
  - For `__mode`, converting every table that uses a metatable when a store changes its `__mode`,
    which matches PUC-Rio but keeps a list of tables for each metatable.
  - For warnings, a list the state keeps and the host drains, which loses the warnings raised while
    the state is dropped; or dropping them until M2.17.
- **Revisit when:** a user reports a script that sets `__mode` after `setmetatable` and expects a
  weak table, or a host needs warnings in a form a closure can't give.

## ADR-0049 — Check M2.12's scripts and collection logs in the VM's tests, follow §2.5.4 for every finalized object, and count the collector's lists

- **Status:** Accepted
- **Date:** 2026-12-02
- **Context:**
  - M2.12 builds the loop collector ([`specs/memory.md`](specs/memory.md#the-loop-collector)). Its
    `Verify` line runs `cargo test -p lunite --test conformance`, the runner that M2.18 builds,
    and M2.18 depends on M2.12, so the line can't pass before M2.12 is ticked. Its scripts need
    `collectgarbage`, which M2.17 builds, and it asks the runner to compare each script's collection
    log with a stored one. M2.10 and M2.11 met the same problem, and ADR-0047 and ADR-0048 (their
    scripts checked in the VM's tests) ran their scripts in `crates/vm/tests/scripts.rs`.
  - §2.5.4 of the Lua 5.5 manual says that resurrected objects, those being finalized and those
    only they reach, leave weak values before their finalizers run, and leave weak keys only at the
    next collection after. On 2026-12-02 a finalizer on PUC-Rio Lua 5.5.1 found its object gone from
    a table of weak values and still in a table of weak keys, after `collectgarbage()`. M2.11's
    counting kept a finalized object in both until it was freed, and left this case to M2.12.
  - The collector records each candidate in a list, and needs a list of the state's weak tables:
    the ephemeron rule of [`specs/memory.md`](specs/memory.md#weak-tables) keeps an entry's value
    alive only while its table and its key both are, which only a look at every table with weak
    keys finds, and a collection removes the dead entries of every weak table. The memory spec
    counts every allocation a state makes, so that the memory limit bounds it, and the VM's tests
    assert exact counts of bytes.
  - On 2026-12-02 the agent asked the owner three questions: how M2.12 checks its scripts and logs,
    which rule finalized objects follow in weak tables, and whether the collector's lists count.
- **Decision** (the owner chose the first answer to each of the three questions on 2026-12-02):
  - **The scripts and logs are checked in the VM's tests.** `crates/vm/tests/scripts.rs` runs
    `tests/conformance/gc.lua` and the new scripts in `tests/extensions/gc/` through `Vm`, with a
    test-written `collectgarbage` over the VM's operation for each option; M2.17 builds the library
    function, with its argument checks. The VM records collection logs. The logs of the conformance
    scripts the VM's tests run are stored in `tests/conformance/logs/`, each script runs twice with
    seed 0, and both runs must match the stored log; running the tests with
    `LUNITE_RECORD_LOGS=1` writes the logs again. M2.12's `Verify` line becomes
    `cargo test -p lunite-vm --locked`, and M2.18's runner takes the scripts and logs over and
    stores the logs of the other conformance scripts.
  - **Finalized objects follow §2.5.4, whatever queued them.** Before a finalizer runs, its object
    and every object only finalized objects reach leave every table of weak values; they leave
    tables of weak keys when they are freed. This holds for objects that counting queues and for
    those a collection queues. The finalizers that run when a state is dropped remove nothing, as
    `lua_close` removes nothing.
  - **The collector's lists count.** The list of candidates counts 16 bytes for each entry of its
    capacity, a value, and a collection frees it; the list of weak tables counts 8 bytes for each
    entry, a handle. The tests whose expected bytes change are listed with the change that makes
    them.
- **Consequences:**
  - Good: M2.12 is checked and ticked in its milestone's order, and M2.13 and M2.14 are unblocked.
  - Good: a stored log catches a change in what a script allocates, frees, or counts, from M2.12 on.
  - Good: a finalizer sees weak tables as it does on PUC-Rio Lua 5.5.1, so the intended difference
    that M2.11 recorded is gone.
  - Good: the memory limit bounds the lists that grow between collections.
  - Bad: until M2.18, the scripts run with test-written functions, and the logs hold the
    instructions of the test's own setup, so the runner records them again.
  - Bad: before each batch of finalizers, the VM looks at every entry of every table of weak values,
    and at what the finalized objects reach, which costs time when a state keeps large weak caches
    and finalizes often. A state with no table of weak values pays nothing.
  - Bad: a state's bytes include the list of candidates between collections, so a program that
    drops copies of its references counts more than it did after M2.11.
  - Follow-up: M2.17 builds `collectgarbage` on the VM's operations; M2.18's runner runs `gc.lua`
    and the gc extension scripts, compares the stored logs, and records the logs of the rest; M3.1
    gives hosts `Lua::collect` and the collector's options.
- **Alternatives considered:**
  - For the checks, moving the stored logs and their comparison to M2.18, which leaves the counted
    bytes unguarded until then.
  - For §2.5.4, keeping Lunite's rule, so a finalized object stays in weak keys and values until
    it is freed, as a new intended difference; or PUC-Rio's rule only for the objects a collection
    queues.
  - For the lists, not counting them, as the compiler's working memory isn't counted, which leaves
    them outside the memory limit.
- **Revisit when:** a host measures more time in the look at weak tables before finalizers than in
  the finalizers themselves, or M2.18's runner prints something different from what the VM's tests
  printed for the same script.

## ADR-0050 — Compare collections' elements with their metamethods, loop over collections in the `TFOR` instructions, hash tuples that hold `nil`, and use Python's messages

- **Status:** Accepted
- **Date:** 2026-12-02
- **Context:**
  - M2.13 builds lists, tuples, and sets (ADR-0025: lists, tuples, and sets beside tables; ADR-0026:
    the details of collections). The language spec says `in` tests a list's values with `==`, and
    that `==` and the orderings compare lists and tuples element by element. `==` of two different
    tables calls `__eq`, and an ordering of two tables calls `__lt` or `__le`, so a comparison of
    two lists whose elements are tables may call a metamethod for each pair. The interpreter runs a
    metamethod that is a Lua function in a frame of its own, never by recursion in Rust, so an
    instruction that needs several calls must keep its progress while each one runs.
  - `TFORLOOP` ends a generic `for` at the first `nil`, but a list or a tuple may hold `nil`, and the
    roadmap left M2.13 to settle how such a loop runs, in the `TFOR` instructions or in an
    instruction of its own (M2.1).
  - ADR-0026 says a tuple "whose elements can all be keys" hashes by value. `nil` and NaN can't be
    keys, so read literally, `(1, nil)` couldn't be a key, where Python's `(1, None)` can.
  - ADR-0026 says a bad index raises an error "as Python's `IndexError` does" and a list used as a
    key one "as Python's `unhashable type` does", without the messages.
  - On 2026-12-02 the agent asked the owner four questions, one for each point above, and named
    its defaults for the rest: lists and tuples share one arena, as the memory spec's table of
    arenas has it, and a set keeps its members in a table's hash structure; a float index with an
    integer value is accepted; a key that isn't a number goes through the collection's shared
    metatable, as a string's key does; `#` of a collection never calls `__len`; and
    `tests/extensions/collections.lua` runs in `crates/vm/tests/scripts.rs`, as ADR-0047 to
    ADR-0049 ran M2.10's, M2.11's, and M2.12's scripts. The owner kept those defaults. The agent
    had also named weak tables holding tuples weakly, and found afterward that it can't work: a
    table finds a tuple key by its value, so a hash part must read a key's hash to place a node,
    and a freed tuple's value is gone. Tuples are held strongly in weak tables instead, as strings
    are.
- **Decision** (the owner chose the first answer to each of the four questions on 2026-12-02):
  - **Elements compare with their metamethods.** `==`, `<`, `<=`, and `in` on lists and tuples
    compare each pair of elements as `==` and the orderings do, calling `__eq`, `__lt`, or `__le`
    for a pair of tables, as Python calls `__eq__`. A pair that is the same object is equal without
    a call. While a metamethod runs, the VM keeps the comparison's progress, and the instruction
    runs again when it returns, as a return runs again after a `__close`. Collections nested more
    than 200 deep in one comparison raise `C stack overflow`, which also stops a comparison of two
    lists that each hold themselves, as Python's recursion limit stops it.
  - **The `TFOR` instructions loop over collections.** For a list or a tuple, `TFORPREP` puts the
    position 0 in the loop's state register; `TFORCALL` puts the next element, `nil` included, in
    the first variable and `nil` in the others, and moves the position on, or puts `nil` there at
    the end; and `TFORLOOP` jumps back while the position isn't `nil`. A set steps as `next` steps
    through a table, from its first variable, since a set never holds `nil`. No opcode is added,
    and neither the compiler nor the chunk format changes.
  - **A tuple hashes by value unless it holds a list or a set.** `nil`, NaN, and every other value
    may be an element of a tuple used as a key or as a set member. A NaN element equals nothing, so
    a tuple that holds one finds only its own entry, as in Python. A tuple that holds a list or a
    set, at any depth, is unhashable. A set's members themselves still can't be `nil` or NaN.
  - **Python's messages.** A list's or a tuple's index outside `-#c` to `#c - 1` raises
    `list index out of range` or `tuple index out of range`, for a read and an assignment alike. A
    list, a set, or a tuple that holds one, used as a key or a set member, raises
    `unhashable type: 'list'` or `unhashable type: 'set'`, naming the type found. An assignment into
    a tuple or a set raises `attempt to index a tuple value` or `attempt to index a set value`, as
    any value with no `__newindex` does, and a float index without an integer value raises
    `number has no integer representation`.
- **Consequences:**
  - Good: `obj in xs` and `xs == ys` give what a Python programmer expects for objects with `__eq`,
    and no later task changes what they return.
  - Good: a loop over a collection costs no new instruction, no compiler change, and no new
    format, and a chunk compiled before M2.13 runs the same loops.
  - Good: argument tuples that hold `nil` can key a memo table.
  - Bad: the interpreter keeps a list of comparisons waiting for a metamethod, which an error must
    clean up as it unwinds frames, and a comparison whose elements have no metamethods pays a
    check of that list on each `==`, `<`, `<=`, and `in` of two collections.
  - Bad: `TFORCALL` and `TFORLOOP` look at the iterator's type on every pass, so a loop over a
    function pays for one more check each pass.
  - Bad: a weak table keeps a tuple alive as it keeps a string, so a tuple of objects in a weak
    table keeps those objects too.
  - Follow-up: M2.17 builds `type`, which names the three types, and the error of `setmetatable` on
    a collection; M2.14 makes the waiting comparisons unwind with `pcall`; M2.15 adds a hint with
    the length to the index error (ADR-0029); M3.11 builds the base functions `list`, `tuple`, and
    `set`, and the libraries the shared metatables name, whose `index`, `count`, and `remove`
    compare elements as `==` does.
- **Alternatives considered:**
  - For elements, comparing them without metamethods in M2.13 and calling them in a later task,
    which would change what scripts with `__eq` elements print when that task lands.
  - For loops, an opcode of its own from byte 93 on, which the compiler would have to emit for
    every generic `for`, since it can't know which values are collections.
  - For tuples, reading ADR-0026 literally, so a tuple that holds `nil` or NaN raises the
    unhashable error, as Python's never does for `None`.
  - For messages, wording in PUC-Rio's style, such as `table index is a list`.
  - For weak tables, holding tuples weakly, which needs each node to keep its key's hash after
    the key is freed, and a node has no room for it.
- **Revisit when:** a host measures the check of waiting comparisons in a profile of `==` or `in`,
  or a script needs a weak table to let go of a tuple key.

## ADR-0051 — Check M2.14's script in the VM's tests, run protected calls as frames of the one loop, keep runtime errors typed, and let `pcall` catch all but internal errors

- **Status:** Accepted; ADR-0069 adds a protected call of a native function's own arguments, where
  they lie, which `pcall` and `xpcall` make
- **Date:** 2026-12-02
- **Context:**
  - M2.14 builds errors as values, `pcall` and `xpcall`, `__close` when an error closes a variable,
    and the variable descriptions of PUC-Rio Lua 5.5.1's runtime messages, such as `(global 'x')`
    ([`specs/vm.md`](specs/vm.md#errors)). Its `Verify` line runs
    `cargo test -p lunite --test conformance`, the runner that M2.18 builds after it, and its
    script needs `pcall`, `error`, and `print`, which M2.17 builds. ADR-0047 to ADR-0050 met the
    same problem for M2.10, M2.11, M2.12, and M2.13 by running their scripts in
    `crates/vm/tests/scripts.rs`.
  - ADR-0046 (native functions that can't call back) left M2.14 to settle how `pcall` calls a
    function. The interpreter runs Lua calls and metamethods in one loop, without recursion in
    Rust, and the coroutine spec says a coroutine may yield across `pcall` and `xpcall` (M2.16).
    PUC-Rio's `lua_pcallk` takes a continuation for the same reason.
  - `lunite_vm::Error` holds a kind for each runtime error, which the VM's tests match on and
    which M2.15's hints need (ADR-0029: runtime errors with a source line, a caret, and a hint). In
    PUC-Rio every error is a Lua value, and a runtime error is the string of its message, with
    `chunk:line:` before it and the variable's description after it.
  - The sandbox spec says `pcall` can't catch a limit error, which M3.5 builds. `Error` also has
    internal errors, `StaleHandle` and `InvalidCode`, which only a bug in Lunite or code that
    breaks the bytecode's rules raises.
  - PUC-Rio Lua 5.5.1's source and its `lua`, read and run on 2026-12-02, gave the behavior the VM
    follows: a message handler runs where the error was raised, before any frame is left; an
    error in the handler calls it again with that error, and once 220 C calls are nested the error
    becomes `error in error handling`; a `nil` error object becomes `<no error object>` after the
    handler; `__close` gets the error object as its second argument, after the error has left the
    frames, and an error in it replaces the error object; an error a C function raises itself, such
    as `invalid key to 'next'`, has no `chunk:line:`; and the variable descriptions come from
    PUC-Rio's symbolic execution of the bytecode in `ldebug.c`.
  - On 2026-12-02 the agent asked the owner four questions: how M2.14 checks its script, how
    `pcall` calls a function, what error the host gets for a runtime error, and which errors
    `pcall` catches.
- **Decision** (the owner chose the first answer to each of the four questions on 2026-12-02):
  - **The script runs in the VM's tests.** `crates/vm/tests/scripts.rs` runs
    `tests/conformance/errors.lua` with test-written `pcall`, `xpcall`, `error`, and the base
    functions the earlier scripts use, compares what it prints with its twin's recorded output, and
    checks its stored collection log. M2.14's `Verify` line becomes
    `cargo test -p lunite-vm --locked`, and M2.18's runner takes the script over.
  - **A protected call is a frame of the one loop.** A native function can end its call by handing
    the VM a protected call of the values it pushed, with an optional message handler. The VM runs
    the callee as a frame of its loop, and an error unwinds only to the innermost protected call:
    the handler, if any, runs as a frame above the error before any frame is left, then the frames
    above the protected call are left, their open `<close>` variables are closed one at a time with
    the error's value, each as a frame of the loop, and the native's results become `false` and the
    error's value, or `true` and the callee's results when it returns. Each protected call counts
    as a nested call toward the limit of 200, as a C call does in PUC-Rio. `NativeFunction`'s type
    doesn't change; `NativeCall` gains the request, and a way to read the chunk and line of the
    functions that called it, which `error`'s level and the library's argument errors need. Plain
    calls from a native, which `assert` with `__bool`, `tostring` with `__tostring`, and
    `table.sort`'s comparator need, are left to the tasks that build those functions.
  - **Runtime errors stay typed.** An error that an instruction of a Lua function raises keeps its
    kind, wrapped in `Error::Runtime` with the chunk and line it was raised at and the variable or
    metamethod the message names. An error a native function returns gets no position unless the
    native wrote one, as PUC-Rio's C functions do. `error(v)` raises `Error::Value`, which holds a
    counted Lua value. The VM makes a kind's message string only when a script needs it as a value:
    for `pcall`'s result, a handler's argument, or `__close`'s second argument.
  - **`pcall` catches all but internal errors.** `pcall` and `xpcall` catch every runtime error,
    every error value, and `Error::OutOfMemory`, which becomes `not enough memory`. `StaleHandle`
    and `InvalidCode` pass through every protected call to the host, as M3.5's limit errors will.
  - The agent chose the rest, as PUC-Rio does it where Lua 5.5 has the same behavior: Lunite's
    own errors whose messages end with the type of an operand, such as
    `attempt to test membership in a number value`, name the operand's variable as PUC-Rio's type
    errors do; a message handler that isn't callable counts toward the 220 nested calls like one
    that raises an error; after a stack overflow the stack may hold 200 slots more for the handler
    and the `__close` calls, as PUC-Rio's `ERRORSTACKSIZE` allows; a `__close` that would be the
    201st nested call isn't called, and its protected call ends with `C stack overflow`; and an
    error whose message string the system refuses to allocate has the value `nil`, where PUC-Rio
    keeps a `not enough memory` string made in advance, which would change every state's bytes.
- **Consequences:**
  - Good: M2.14 is checked and ticked in its milestone's order, and M2.15, M2.16, and M2.17 are
    unblocked.
  - Good: nested `pcall`s, handlers, and `__close` calls use no native stack for Lua code, and
    M2.16 can let a coroutine yield across a protected call without rebuilding it.
  - Good: a host, a test, and M2.15 match on an error's kind and read its position from fields,
    never from a message's text, and no message string is made for an error that reaches the host.
  - Good: a script can't hide a bug in Lunite, or in hand-built bytecode, from the host.
  - Bad: the VM keeps a list of protected calls, which an error and a return must keep in step with
    the frames, and three more kinds of frame return.
  - Bad: `Error` holds a Lua value, so it is no longer `Eq`, and a host that drops an
    `Error::Value` without releasing its value leaks the value until the state is dropped.
  - Bad: the VM's tests that compared a runtime error with a kind now compare the error's kind,
    and new tests check positions and descriptions.
  - Follow-up: M2.16 lets a coroutine yield across a protected call; M2.17 builds `pcall`, `xpcall`,
    `error`, `assert`, and the argument errors on this API, and adds plain calls from natives if
    `assert` and `tostring` need them; M2.18's runner runs `errors.lua`; M2.15 adds the span and
    the hints to `Error::Runtime`; M3.1's `lunite::Error` carries the kind and the Lua value;
    M3.5 makes the limit errors pass through protected calls.
- **Alternatives considered:**
  - For the checks, leaving M2.14 unticked until M2.18's runner runs its script, which blocks every
    later task of M2.
  - For `pcall`, a `NativeCall::call` that runs a nested interpreter loop in Rust, up to 200 deep,
    which is smaller now but can't let a coroutine yield across it, so M2.16 would rebuild `pcall`.
  - For the error type, making each runtime error its message string when it is raised, as PUC-Rio
    does, which loses the kind for hosts and for M2.15's hints.
  - For what `pcall` catches, every error, internal ones included, which would let a script hide a
    bug from the host.
- **Revisit when:** M2.16's coroutines need a protected call to keep state that a frame of the loop
  can't hold, or a host reports a need to catch an internal error in a script.

## ADR-0052 — Publish every crate at 0.1.0 from a version tag, to reserve its name on crates.io

- **Status:** Accepted
- **Date:** 2026-12-02
- **Context:**
  - On 2026-12-02 the owner asked to publish Lunite's crates on crates.io at version 0.1.0, even
    the ones that hold no code, to reserve their names before someone else takes them. The owner
    also asked that a pushed tag start the publishing, and that `make release VERSION=v0.1.0` push
    the tag, as in the owner's Nadir project. crates.io gives a name to whoever publishes it
    first. That day its API answered 404 for each of the 22 names in the crate map, so all of them
    were free.
  - No crate set `version`, so Cargo gave each one 0.0.0 and refused to publish it. M10 planned the
    first publication: M10.1 the release document, M10.3 the READMEs and docs.rs settings, and
    M10.5 a workflow that runs dry runs on each tag without a token, while the owner publishes by
    hand.
  - `lunite-toml` and `lunite-package` weren't in the workspace: M4.1 and M4.2 add them
    once ADR-0038 (packages and modules, as Cargo has them) is accepted, and it is still proposed.
  - `rust.md` counts every published crate as public API, and `commits.md` makes a break in that
    API a breaking change, with a `BREAKING CHANGE:` trailer and a decision record. Six crates hold
    code: `lunite-syntax`, `-bytecode`, `-math`, `-compiler`, `-vm`, and `-cli`.
  - crates.io never takes the same version of a crate twice: a published version can't be changed,
    only yanked, which keeps new lock files from choosing it. It lets an account publish 5 new
    crates at once, and then one every 10 minutes.
  - ADR-0002 (no third-party code) allows only the actions of the `actions` and `github`
    organizations, so the usual publishing actions are out.
- **Decision** (the user chose the first option of each of three questions on 2026-12-02):
  - Every member of the workspace has the workspace's version, 0.1.0 now, and the 19 crates that
    the crate map marks for crates.io are published at it. The test tools, `lunite-testkit`,
    `lunite-fuzz`, `lunite-webtest`, and `xtask`, set `publish = false`, as the crate map
    keeps them off crates.io.
  - `lunite-toml` and `lunite-package` join the workspace now with only their crate docs, so
    their names are reserved too. M4.1 and M4.2 still build them once ADR-0038 is accepted.
  - Version 0.1.x only reserves the names. Each crate goes up with the code it holds at the tag,
    but for `rust.md` and `commits.md` its API counts as published only from M10's first release.
    Until then, a change to it isn't a breaking change and needs no record.
  - `.github/workflows/release.yml` runs on each pushed tag `v*`. Its `gate` job stops the run
    unless the tag is `v` and the workspace's version, the tag's commit is on `main`, and CI passed
    on that commit. Its `publish` job then runs `cargo publish --workspace --locked` with the token
    in the `crates-io` environment, which only `v*` tags may use.
  - The root `Makefile`'s `make release VERSION=v<version>` checks the version and `main` as the
    gate does, and that the remote doesn't have the tag yet, then tags `HEAD` and pushes the tag.
  - The agent chose the rest: the workflow and the `Makefile` follow Nadir's, with `python3` in
    place of `jq` and no GitHub release or container image. When crates.io refuses a new crate for
    coming too soon (status 429), or a crate is slow to show in its index, the job waits and tries
    again, up to 25 times, leaving out the crates already there. Each crate gets a `description`
    and the workspace's `repository`; READMEs, license files, keywords, and categories wait for
    M10.3.
- **Consequences:**
  - Good: no one else can publish a crate under any of the 19 names.
  - Good: the path that M10's releases will take exists and runs once before it matters, and it
    uses only `actions/checkout`, Cargo, and the runner's `curl` and `python3`.
  - Good: `cargo publish --workspace` packages every crate and builds each from its package before
    it uploads any, so a crate that won't build from crates.io stops the release with nothing
    published.
  - Bad: a token that can publish every crate is stored in GitHub. Only the `publish` job reads it,
    and only for a `v*` tag, but anyone who can push such a tag can start a release.
  - Bad: the 0.1.0 pages on crates.io show no README, and the packages name the MIT license without
    carrying its text. The six crates with code put an unfinished API on crates.io, which a user
    could depend on, and 0.1.0 can only be yanked, never changed.
  - Bad: the first run waits about 140 minutes, for crates.io's limit on new crates.
  - Bad: `lunite-toml` and `lunite-package` exist before ADR-0038 is accepted. If the owner
    rejects it, their names stay reserved with nothing to fill them.
  - Follow-up: the owner sets up the token and the environment and pushes the tag, as
    `docs/05-release.md` describes. M10.1 completes `docs/05-release.md`; M10.3 adds the READMEs,
    license files, and docs.rs settings; M10.5 adds the release checks that can run in CI to the
    workflow; and M4.1 and M4.2 build the two new crates.
- **Alternatives considered:**
  - Publishing by hand from the owner's machine: no secret in GitHub, but each release would
    depend on that machine's state, and the owner asked for a tag to start it.
  - Publishing packages the workflow makes, holding only a notice: no unfinished API on crates.io,
    but the workflow would serve this release alone, and M10 would build another.
  - Waiting for M4 to add `lunite-toml` and `lunite-package`: keeps the plan as written, but
    leaves two names open.
  - Publishing the test tools too: reserves three more names, but puts crates on crates.io that the
    crate map keeps off it.
  - Counting 0.1.0 as fully published: every change to the API of the six crates with code, until
    M10's first release, would need a breaking-change trailer and a record.
  - crates.io's trusted publishing, which trades the workflow's GitHub identity for a token that
    lasts minutes: no stored secret, but it is set up on an existing crate's settings page, so it
    can't publish a new crate, and the usual action for it, `rust-lang/crates-io-auth-action`, is
    third party.
- **Revisit when:** M10's first release ends the reservation, or the owner moves publishing to
  trusted publishing once the crates exist.

## ADR-0053 — Run coroutines as states the one loop switches between, and let native functions make plain calls

- **Status:** Accepted; ADR-0065 gives the main thread its object and adds the resumes of
  `coroutine.wrap`'s functions, and ADR-0110 makes the frames of plain calls smaller and says how
  much stack a thread needs for 200 of them
- **Date:** 2026-12-02
- **Context:**
  - M2.16 builds threads, `resume`, `yield`, and `close` inside the VM, and the rules for yielding
    across a native function's call ([`specs/vm.md`](specs/vm.md#coroutines)). Its second `Accept`
    line asks for PUC-Rio's error for a yield inside `table.sort`'s comparator. `table.sort` comes
    in M3.10, and a native function can't call Lua and go on afterward: ADR-0046 (native functions
    that can't call back) and ADR-0051 (protected calls as frames of the one loop) left these plain
    calls to the tasks that need them, which are M2.17's `assert` with `__bool` and `tostring`
    with `__tostring`, and M3.10's comparator.
  - The interpreter runs Lua calls, metamethods, and protected calls as frames of one loop, without
    recursion in Rust, so a coroutine can be suspended by saving its frames, with no native stack
    of its own. PUC-Rio Lua 5.5.1 lets a coroutine yield across `pcall`, `xpcall`, metamethods, and
    `__close` on a normal exit, and raises `attempt to yield across a C-call boundary` across any
    other call a C function makes, a message handler, a finalizer, and a `__close` that an error or
    `close` calls. Its main thread raises `attempt to yield from outside a coroutine`.
  - PUC-Rio Lua 5.5.1's source, read on 2026-12-02 in the Lua team's repository on GitHub, whose
    `lua.h` gives 5.5.1, gave the rest:
    `lua_resume` refuses a running or normal coroutine with `cannot resume non-suspended coroutine`
    and a finished one with `cannot resume dead coroutine`, and refuses with `C stack overflow` once
    the resumer has 200 C calls nested, counting the coroutine's calls from the resumer's count plus
    one; `coroutine.resume` adds `too many arguments to resume` and `too many results to resume`. A
    coroutine that an error stops keeps its frames, its open upvalues, and its pending `<close>`
    variables, and keeps a copy of the error, so that `coroutine.close` closes those variables with
    the error and returns `false` and the error. `close` of a suspended coroutine gives each
    `__close` a `nil` error, an error in a `__close` replaces the error for the rest, and
    `close` of the running coroutine closes it and ends it, so its `resume` returns `true`, or
    `false` and the error.
  - On 2026-12-02 the agent asked the owner how M2.16 meets the `table.sort` line: build plain calls
    from native functions now, or check the same error through the calls the VM already makes that
    can't yield and move the `table.sort` check to M3.10.
  - Built that way, a plain call ran a loop of the interpreter inside the native's call, which took
    2,704 bytes of stack for each level in a release build and 13,600 in a debug build on the
    x86-64 Linux development machine, so PUC-Rio's 200 levels need about 541 KB and 2.7 MB.
    ADR-0028 (the six platforms' tests) runs the tests at each nesting limit on a 256 KB stack too.
    The same day the agent asked the owner whether to keep the 200 levels and narrow that rule,
    shrink each level's stack first, lower the limit on plain calls, or switch to continuations.
- **Decision** (the owner chose the first answer to each question on 2026-12-02):
  - **Plain calls.** `NativeCall::call` calls a function with arguments and gives the native
    function its results, as `lua_call` does. It runs a loop of the interpreter inside the native's
    call, in Rust, counts as a nested C call toward the limit of 200, and a yield inside it raises
    `attempt to yield across a C-call boundary`. A test-written `sort` checks the `Accept` line.
  - **Stacks.** Plain calls keep PUC-Rio's limit of 200 levels. The rule of ADR-0028 that the tests
    at a nesting limit also run on a 256 KB stack covers the parser and the compiler, and a thread
    that runs a state needs about 600 KB of stack for 200 levels of plain calls in a release build;
    M3.26 checks that each target's threads hold them.
  - The agent chose the rest, as PUC-Rio does it where Lua 5.5 has the same behavior:
  - **Threads.** A thread is an object of the threads arena, `Value::Thread`, of type `thread`,
    which `Heap::create_thread` makes from a function. It holds its register stack, its frames,
    its open cells, its `<close>` variables, its protected calls, and its comparisons of
    collections in progress. The state holds the running thread's in its own fields, so the
    interpreter runs a coroutine exactly as it runs the main thread, and `resume` and `yield`
    exchange the two sets. The main thread has no object yet; M3.13 decides how
    `coroutine.running` names it.
  - **Requests.** As `pcall` ends its call with a protected call (ADR-0051), a native function ends
    its call with `NativeCall::resume`, `NativeCall::yield_values`, or `NativeCall::close_thread`.
    `resume` passes the values it pushed to the coroutine, and its results become `true` and the
    values the coroutine yields or returns, or `false` and the error. `yield_values` suspends the
    running coroutine with the values it pushed, and its results become the values of the next
    `resume`. `close_thread` closes a suspended or dead coroutine's pending `<close>` variables,
    and its results become `true`, or `false` and the error; closing the running coroutine ends it,
    and closing a normal one raises `cannot close a normal coroutine`.
  - **The yield rule.** Each thread counts the calls running on it that can't yield, as PUC-Rio's
    `nny` does: a host's call, a finalizer, a plain call, a message handler, and the `__close`
    calls of an error or a `close`. A yield raises its error unless the running thread is a
    coroutine and the count is 0.
  - **Upvalues.** An open cell names its thread with the slot, so a closure reads and writes a
    suspended coroutine's locals, and holds a counted reference to the coroutine, so the loop
    collector frees a coroutine only with the cells open on it.
  - **Errors.** An error that no protected call in a coroutine catches ends the coroutine: its
    `resume` returns `false` and the error's value, and the coroutine keeps it for `close`. An
    internal error passes through `resume` to the host, as through `pcall`, and leaves each
    coroutine it stopped dead.
  - **Plain calls that fail.** The frames that an error stops inside a plain call stay on the stack
    when `call` returns the error, so that the protected call that catches it, once the native
    function returns it, closes their `<close>` variables with the error, as PUC-Rio's `longjmp`
    leaves them for `lua_pcall`. A native function that drops the error instead has those frames
    left without their `__close` calls.
  - **One difference from PUC-Rio.** Closing the running coroutine while a host's call, a finalizer,
    or a plain call runs a loop of the interpreter inside it raises
    `attempt to yield across a C-call boundary`, where PUC-Rio Lua 5.5.1's `longjmp` leaves those C
    frames and closes it: a close can't leave the Rust frames of those loops.
- **Consequences:**
  - Good: a coroutine runs and yields in the one loop, across `pcall`, `xpcall`, and metamethods,
    with no native stack of its own, and a switch moves no values but the ones passed.
  - Good: M2.17's `assert` and `tostring`, and M3.10's `table.sort`, have the plain calls they need.
  - Bad: a plain call uses the Rust stack, up to 200 loops of the interpreter deep, which ADR-0046
    had avoided. On the x86-64 Linux development machine a level took 2,704 bytes in a release
    build and 13,600 in a debug build on 2026-12-02, so 200 levels take about 541 KB and 2.7 MB:
    more than the 512 KB that Apple's documentation gives an iOS secondary thread by default, so a
    host there runs a state on a thread it sizes, and more than a debug build's 2 MB test thread, so
    the VM's test of 200 levels runs on a thread of 16 MB.
  - Bad: a state's fields for the running thread are exchanged with a thread's on every `resume` and
    `yield`, and a thread's object counts 304 bytes, as many as the fields it holds. An open cell
    names its thread in the same 40-byte slot, with its slot cut to 32 bits.
  - Follow-up: M2.17 builds `assert` and `tostring` on plain calls; M3.10 builds `table.sort` on
    them; M3.13 builds the `coroutine` library, with `wrap`, `running`, `isyieldable`, and the main
    thread's value; M3.26 checks the stack that 200 levels of plain calls take on each target;
    M3.14 builds host functions that yield and tasks on the same switch.
- **Alternatives considered:**
  - For the `table.sort` line, checking the error through the calls the VM already makes that can't
    yield, and moving the `table.sort` check to M3.10: smaller, but M2.17 would still need plain
    calls.
  - For plain calls, a continuation that the native function gives the VM, as `lua_callk` takes:
    no Rust recursion, but every library function that calls Lua would be written as steps.
  - For threads, a register stack shared by every coroutine: coroutines suspend and resume in any
    order, so their slots can't stay in one stack.
  - For the stack that plain calls take, shrinking each level by moving the interpreter's handlers
    out of its loop before deciding, which is a refactor of the hot loop and may still not fit a
    debug build in 256 KB; a lower limit on plain calls than PUC-Rio's 200, which is a new
    difference for deeply nested sorts and `__tostring` chains; and continuations, as above.
- **Revisit when:** M3.14's host functions need to yield from inside a plain call, a benchmark
  shows the exchange of fields on `resume` and `yield` costs more than M6.8's budgets allow, or a
  target's threads can't hold 200 levels of plain calls (M3.26).

## ADR-0054 — Check M2.17's scripts in the standard library's tests, compile `load`'s text in the VM, move `dofile` and `loadfile` to M3.16, and call `__pairs` by a plain call

- **Status:** Accepted
- **Date:** 2026-12-03
- **Context:**
  - M2.17 builds the base library of [`specs/stdlib.md`](specs/stdlib.md#libraries), object IDs
    ([`specs/memory.md`](specs/memory.md#object-ids)), and their scripts. Its `Verify` line runs
    `cargo test -p lunite --test conformance`, the runner that M2.18 builds, and M2.18 depends on
    M2.17, so the runner can't exist first. ADR-0047 to ADR-0051 met the same problem for M2.10,
    M2.11, M2.12, M2.13, and M2.14 by running their scripts in `crates/vm/tests/scripts.rs`.
  - `load` compiles source text, with PUC-Rio Lua 5.5.1's message for the first syntax error,
    which `lunite-syntax` gives (M1.6) and `tests/conformance/syntax_errors.lua` prints. The
    crate map gives `lunite-stdlib` only `lunite-vm` and `lunite-math`, and plans a
    dependency of `lunite-vm` on `lunite-compiler`, drawn dashed, which no task had built.
  - `dofile` and `loadfile` read files. The sandbox spec gives them only to a state granted file
    access, whose policies M3.16 builds.
  - PUC-Rio's `pairs` calls `__pairs` with `lua_callk`, so a coroutine can yield inside it. A
    native function calls Lua only by a plain call, inside which a yield raises
    `attempt to yield across a C-call boundary` (ADR-0053: plain calls from native functions).
    PUC-Rio's `tostring`, `ipairs`, and `assert` call `__tostring`, `__index`, and Lunite's
    `__bool` through `lua_call`, where a yield raises the same error, so `pairs` is the one base
    function where a plain call differs.
  - PUC-Rio Lua 5.5.1's `lbaselib.c` and `lauxlib.c`, read on 2026-12-03, and its `lua`, run the
    same day, gave the behavior the base library follows: each argument check and its message,
    `tostring`'s text for each type, which writes `function: ` before the address of a Lua
    function and a C function alike, `select`'s and `ipairs`'s rules, `load`'s reader, and
    `collectgarbage`, which returns `fail` for every option inside a finalizer.
  - On 2026-12-03 the agent asked the owner four questions: how M2.17 checks its scripts, where
    `load`'s text is compiled, when `dofile` and `loadfile` are built, and how `pairs` calls
    `__pairs`.
- **Decision** (the owner chose the first answer to each of the four questions on 2026-12-03):
  - **The scripts run in the standard library's tests.** `crates/stdlib/tests/scripts.rs` runs
    `tests/conformance/base.lua`, `tests/extensions/object_ids.lua`, and
    `tests/extensions/positions.lua` with the base library, compares what each prints with its
    `.out` file, and checks `base.lua`'s stored collection log. M2.17's `Verify` line becomes
    `cargo test -p lunite-vm -p lunite-stdlib --locked`, and M2.18's runner takes the scripts
    over.
  - **The VM compiles `load`'s text.** `lunite-vm` depends on `lunite-compiler`, as the crate
    map plans, and on `lunite-syntax`, and loads a chunk of source text into a function with a
    chosen `_ENV`, or gives PUC-Rio's message for its first error. Base `load` calls it, and
    M2.18's `Lua::load` will.
  - **`dofile` and `loadfile` move to M3.16,** which builds them under the file access policy. M2.17
    builds every other base function.
  - **`pairs` calls `__pairs` by a plain call,** and keeps its first four results, as PUC-Rio does.
    A yield inside `__pairs` raises `attempt to yield across a C-call boundary`, where PUC-Rio
    Lua 5.5.1 lets it yield: an intended difference.
  - The agent chose the rest, as PUC-Rio does it where Lua 5.5 has the same behavior:
  - **Object IDs.** The heap keeps a side table from an object to its ID, and a flag in the top bit
    of the slot's `collector` field says that the object has an entry, so freeing the object
    removes it. The slot has no padding left, and a native function's 24-byte charge is its whole
    slot, so a field of its own would raise charges. The loop collector's entries stop below
    2^31, which no state reaches. Each entry counts 32 bytes. M2.17 gives IDs to the objects that
    `tostring` names: tables, Lua and native functions, and threads; M3.8 adds the rest for `%p`.
  - **`tostring`'s text.** `table: #1`, `function: #2` for Lua and native functions alike, and
    `thread: #3`, with the metatable's `__name` in place of the type when it is a string. A
    `__tostring` is called by a plain call, and its result must be a string or a number, as
    PUC-Rio's `luaL_tolstring` accepts one, or `'__tostring' must return a string` is raised.
    `JOIN` and `REPR` write the same text, calling `__tostring` the same way, except that `JOIN`
    writes a string's bytes, since the text between an f-string's fields is a string too.
  - **Output.** `print` writes its text through an output sink the host sets on the state, a piece
    at a time as PUC-Rio's `print` writes it, which drops the output when none is set, as the
    sandbox spec's default does. `warn` joins its arguments into one warning for the warning sink
    of ADR-0048, control messages such as `@on` included, which the host decides on, as PUC-Rio's
    warning function does.
  - **A registry.** A state has a registry, a table it makes the first time something asks for it,
    as PUC-Rio's `LUA_REGISTRYINDEX` holds library data. The base library keeps `_LOADED` there,
    with `_G` naming the table of globals, and the iteration functions that `pairs` and `ipairs`
    return, so that each call returns the same function, as PUC-Rio's C functions are. M3.17's
    `package.loaded` is `_LOADED`.
  - **Argument errors.** A base function's argument error is an error value, the message string
    that `luaL_argerror` writes, with the chunk and line of the Lua function that called it. The
    function's name is the one its call names, as PUC-Rio's `getfuncname` finds it, or else its
    key in a table of `_LOADED`, without `_G.`, or `?`. A float where an integer is expected raises
    `number has no integer representation` when it has no integer value, as in PUC-Rio, and
    `integer expected, got float` when it has one, such as `3.0`, which ADR-0024 rejects.
  - **`load`** reads text only until M3.20: a chunk that starts with the byte 27, as a precompiled
    chunk does, gives `attempt to load a binary chunk`, with the mode without its `b`. An error a
    reader function raises, or a piece that isn't a string, becomes `load`'s `nil` and message.
  - **Positions.** `select(i, ...)` gives the arguments from position i, counting from 0, and from
    the end for a negative i, and `ipairs` gives `t[0]`, `t[1]`, and so on, starting from the
    control value -1.
  - **Collections.** `pairs`, `ipairs`, `rawlen`, and `tostring` of a list, a tuple, or a set stay
    with M3.11, which builds the collection libraries; until then `tostring` of one raises
    `Error::NotRunYet`.
- **Consequences:**
  - Good: M2.17 is checked and ticked in its milestone's order, and M2.18, M3.10, M3.12, and M3.13
    are unblocked.
  - Good: one path compiles text for `load` and the host, with the state's limits and memory beside
    it for M3.5 and M3.4.
  - Good: no base function reads a file before the policy that guards files exists.
  - Good: a state that never prints an object, never names an argument error, and never calls
    `pairs` or `ipairs` counts the same bytes as before, so the stored collection logs of
    `crates/vm/tests/scripts.rs` don't change.
  - Bad: a coroutine can't yield inside `__pairs`. A host function that yields (M3.14) can't be
    called from one.
  - Bad: `lunite-vm` now builds the parser and the compiler, which a host that loads only
    precompiled chunks (M3.20) doesn't need.
  - Bad: the loop collector's table holds at most 2^31 − 2 entries, half what it held, which still
    needs more memory than any state has.
  - Follow-up: M2.18's runner runs `base.lua`, `object_ids.lua`, and `positions.lua`, and its
    `Lua::load` uses the VM's load of text; M3.8 gives IDs to strings and collections for `%p`;
    M3.16 builds `dofile` and `loadfile`; M3.17 builds `package.loaded` on `_LOADED`; M3.20 reads
    precompiled chunks; M3.11 builds `pairs`, `ipairs`, `rawlen`, and `tostring` of collections.
- **Alternatives considered:**
  - For the checks, leaving M2.17 unticked until M2.18's runner, which M2.18's dependence on M2.17
    rules out.
  - For `load`, a `lunite-stdlib` that depends on the compiler, which leaves the VM's planned
    dependency unbuilt and puts the limits of a source apart from the state's; or a compile hook
    that the host installs, one more API that every state must wire up.
  - For `dofile` and `loadfile`, reading files now with no policy, which M3.16 and M3.21 would
    restrict later.
  - For `__pairs`, a request that ends `pairs`' call by calling `__pairs` as a frame of the loop, so
    a yield works, but `pairs` returns all of `__pairs`'s results instead of four, and `error(m, 2)`
    inside it names `pairs`' caller.
  - For the iteration functions, a new native function from each call of `pairs` and `ipairs`,
    which allocates on every call, and makes `pairs({}) == next` false.
- **Revisit when:** a host reports a `__pairs` that needs to yield, a host needs a state without the
  compiler, or M3.8's `%p` needs IDs for objects whose slots can't hold the flag.

## ADR-0055 — Run every script through the embedding API with the real base library, build `set` ahead of M3.11, give hosts the collection log, and write warnings into the runner's output as `lua -W` does

- **Status:** Accepted; ADR-0057 adds `Chunk::args` to the minimal API, for `lunite run`, and
  ADR-0063 makes `set` the `set` library's table, which builds a set when called, and ADR-0092 has
  the runner read `.lua` in a twin's output as `.lit`
- **Date:** 2026-12-03
- **Context:**
  - M2.18 builds a minimal embedding API and the conformance runner,
    `crates/lunite/tests/conformance.rs`, as [`04-quality.md`](04-quality.md#conformance-scripts)
    describes. Until it existed, ADR-0047 to ADR-0051 (M2.10's to M2.14's scripts checked in the
    VM's tests) ran their scripts in `crates/vm/tests/scripts.rs`, with base functions written in
    the test, and ADR-0054 ran M2.17's in `crates/stdlib/tests/scripts.rs`, with the base library.
    The two files store the collection logs of six conformance scripts, and each log counts the
    bytes of its own test's setup, so only one setup can match a stored log.
  - On 2026-12-03 every script in `tests/conformance/` and `tests/extensions/`, run with the base
    library, printed its recorded or written output but two: `tests/extensions/collections.lua`
    and `tests/extensions/truth.lua` call `set`, a base function that M3.11 builds, and stopped
    with `attempt to call a nil value (global 'set')`. Lunite has no literal for a set, so
    `set` is the only way to make one
    ([`specs/language.md`](specs/language.md#lists-tuples-and-sets-adr-0025)).
  - The runner compares each script's collection log, which only the VM records
    (`Heap::record_collections`), and the embedding API had no way to reach it.
  - PUC-Rio's `lua`, as `cargo xtask record` runs it, starts with warnings off and writes them to
    standard error, which the `.out` files don't hold. `tests/extensions/gc/finalizers.out` holds
    two `Lua warning: ` lines, and `tests/conformance/base.lua` calls `warn("@off")`, which
    `base.out` doesn't show. M2.11 left where the runner sends warnings to M2.18 (ADR-0048:
    warnings go to a sink the host sets).
  - On 2026-12-03 the agent asked the owner four questions: how M2.18 runs the two scripts that
    call `set`, what happens to the two files of script tests, how the runner reads the log, and
    where the runner sends warnings.
- **Decision** (the owner chose the first answer to each of the four questions on 2026-12-03):
  - **`set` is built now.** The base function `set(c)` moves from M3.11 to M2.18: `set()` and
    `set(c)` from a list, a tuple, a set, or a table's sequence 0 to `#t - 1`, as
    [`specs/stdlib.md`](specs/stdlib.md#lists-tuples-and-sets) defines it, with its tests. M3.11
    keeps `list`, `tuple`, the methods of the collection libraries, and `tostring` of a collection.
  - **The runner takes over every script.** `crates/vm/tests/scripts.rs` and
    `crates/stdlib/tests/scripts.rs` are removed. The runner runs every script with the real base
    library and records the logs of all ten conformance scripts again, so the six stored logs change
    once, by the bytes of the base library's setup and the collections those bytes move.
  - **Hosts can read the collection log.** `Lua::record_collections` starts it and
    `Lua::collections` returns it, and `lunite` re-exports `lunite_vm::Collection` and
    `lunite_vm::Collectable`, so a host can check that its scripts run deterministically too.
  - **Warnings go into the runner's output as `lua -W` writes them,** to standard error there:
    `Lua warning: `, the warning, and a line feed. A warning of `@on` or `@off` turns them on or
    off, any other that starts with `@` is ignored, and they start on. Every `.out` file keeps its
    bytes.
  - The agent chose the rest, as PUC-Rio Lua 5.5.1 does it where Lua 5.5 has the same behavior:
  - **`set(c)`.** `nil` or no argument gives an empty set. A list or a tuple gives a set of its
    elements, a set a copy, and a table its values at the keys 0 to `#t - 1`, read without
    metamethods, as `rawlen` and `rawget` read them; M3.11 settles whether `list`, `tuple`, and
    `set` read `__index` and `__len`. Any other value raises
    `bad argument #1 to 'set' (list, tuple, set, or table expected, got number)`, as
    `luaL_typeerror` writes it, and an element that can't be a member raises the error a set raises
    for it, such as `unhashable type: 'list'`.
  - **The minimal API.** `Lua::new(Options)` makes a state with the base library, and
    `Options::hash_seed` fixes its seed. `Lua::set_output_sink` and `Lua::set_warning_sink` take
    where `print` and warnings go, control messages included, which the host decides on (ADR-0054).
    `Lua::load(source)` gives a `Chunk`, whose `name` sets the chunk's name, as `lua_load` takes
    one; its default is the source itself, as `luaL_loadstring` names a chunk. `exec` runs the chunk
    and `eval` returns its first result, or `nil` for none, through the `FromLua` trait, which
    converts to `Value`, `bool`, `i64`, `f64`, `String`, `Vec<u8>`, and `Option<T>`, and converts
    nothing between strings and numbers (ADR-0023), never a float to an integer (ADR-0024), and an
    integer to a float as Lua does. `Value` holds `nil`, a boolean, a number, or a string's bytes,
    owned, so the minimal API has no handles; M3.1 builds the first, as ADR-0034 (handles with no
    lifetime) says. `Error` has `Syntax` and `Runtime`, each with the message as `lua` writes it,
    and `FromLua`, for a result the Rust type can't hold; M3.1 gives errors their kinds.
  - **The runner.** Each script runs twice, each time in a fresh state with hash seed 0 and the
    base library, under the chunk name `@` and its file name alone, as `lua` names a script it
    runs from the script's folder. After it ends, the state is dropped, so the finalizers that run
    then print too. Both runs must print the expected bytes, hold no address (`0x` and 12 or more
    hexadecimal digits), and give the same collection log, and a conformance script's log must
    match the one stored for it. A conformance script without a twin or recorded output, a twin
    without a script, an extension script without written output, and an output without a script
    each fail the runner.
- **Consequences:**
  - Good: M2.18 is checked with every script run through the API that hosts use, with the real
    base library and no base function written in a test.
  - Good: one runner stores and checks every conformance script's log, so the logs count what a
    host's state counts.
  - Good: a host can see where each collection ran and what it freed.
  - Bad: `set` comes before the library of its methods, so M3.11 must keep what it does, or change
    it with a record of its own.
  - Bad: the API carries a log that exists mostly for tests, and its memory isn't counted.
  - Bad: a conformance script whose twin raises a warning prints it on Lunite but not on `lua`
    without `-W`. None does today; such a script would call `warn("@off")` first.
  - Bad: deleting the two files of script tests removes the test-written base functions that had
    checked the VM apart from the library, so a bug shared by the VM and the library shows only as
    a script's wrong output. One line of the VM, `Heap::collect` inside a finalizer, which only the
    test-written `collectgarbage` reached, needed a test of its own in
    `crates/vm/tests/collector.rs`.
  - Follow-up: M3.11 builds `list`, `tuple`, the collection libraries, and `tostring` of a
    collection; M3.1 builds handles, `IntoLua`, more of `FromLua`, and errors with their kinds;
    M2.19's `lunite run` writes warnings to standard error, as `lua` does.
- **Alternatives considered:**
  - For `set`, leaving the two scripts in `crates/vm/tests/scripts.rs`, with its own `set`, until
    M3.11, and having the runner skip them by name.
  - For the two files of script tests, keeping both without their stored logs, which runs every
    script three times on each test run.
  - For the log, a method hidden from the documentation, which hosts can still call.
  - For warnings, starting them off, as `lua` without `-W` does, which needs a `warn("@on")` in
    `finalizers.lua` and moves its line numbers.
- **Revisit when:** M3.11 needs `set` to behave differently, a host measures the collection log's
  memory, or a conformance script's twin raises a warning.

## ADR-0056 — Point a runtime error at the value at fault, gather its hint when it leaves the script, and give hosts a `RuntimeError` with its location and hint

- **Status:** Accepted; ADR-0084 adds a traceback to `RuntimeError`
- **Date:** 2026-12-03
- **Context:**
  - M2.15 builds what ADR-0029 (runtime errors with their source line, a caret, and a hint)
    decided: each instruction's span in the debug information, and the span and a hint beside an
    unchanged message in `lunite::Error`. ADR-0029 left three things open.
  - **Which span.** A call's instruction comes from the whole call, `pirnt("hi")`, but M2.20's
    `Accept` line wants carets under `pirnt` alone. The message names a value, `a nil value (global
    'pirnt')`, and the VM already finds the instruction that put that value in its register, to
    name it ([`specs/vm.md`](specs/vm.md#errors)).
  - **When to gather a hint's data.** ADR-0029 works out a hint only once an error reaches the
    host, but by the time `Vm::call` returns, it has left the error's frames and released their
    values. A field's or a method's "did you mean" needs the keys of the table the name was read
    from, `nonlocal` needs the locals of the enclosing function, and a list's length needs the list.
  - **The API's shape.** `lunite::Error::Runtime` held only the message's bytes (ADR-0055: the
    minimal API), and M3.1 gives errors their kinds.
  - On 2026-12-03 the agent asked the owner three questions: where an error's span points, when the
    VM gathers a hint's data, and how `lunite::Error` carries the span and the hint.
- **Decision** (the owner chose the first answer to each of the three questions on 2026-12-03):
  - **The span is the value at fault's.** An error whose message names a value that an instruction
    read, such as a global, a field, a method, an upvalue, or a local that a `MOVE` copied, gets
    the span of that instruction's expression: `pirnt` in `pirnt("hi")`, `config` in `config.x`,
    and `b` in `a + b`. Any other error gets the span of the instruction that raised it, the whole
    failing expression: `a < b`, `t[i]`, or `x.y` when `x` is a local the instruction reads in
    place.
  - **The VM gathers a hint when the error leaves the script.** When an instruction raises an
    error while no protected call, coroutine, or finalizer runs, so that only the host can see it,
    the VM reads what the hint needs from the failing frame at once, before any frame is left,
    while the frame still holds every value. An error that `pcall` catches costs only that test,
    and no object lives longer.
  - **`lunite::Error::Runtime` holds a `RuntimeError`,** a `#[non_exhaustive]` struct with the
    `message` as before, its `location`, if any, and its `hint`, if any. A `Location` holds the
    chunk's name as the host gave it, the line, and the byte offsets in the chunk's source where
    the span starts and ends. `Display` still writes the message alone.
  - The agent chose the rest:
  - **Each instruction's span.** The compiler gives each word of code the span of the expression it
    evaluates, or for the code of a statement, the part of the statement it runs, as
    [`specs/compiler.md`](specs/compiler.md#spans) lists. A span counts 8 bytes in a prototype's
    charge, as M2.9 set it, so the ten stored collection logs change once: each counts 8 more
    bytes for each instruction, and a scheduled collection that frees nothing may move or go.
  - **The hints**, each worked out by `lunite-vm` and written by the `Display` of
    `lunite_vm::Hint`:
    - **Did you mean.** For a message that names a global, a field, or a method whose value is
      `nil`, the closest name among the string keys of the table it was read from and of the
      tables that table's `__index` fields lead to, at most 100 tables, each once, and for a
      global also the
      locals active at the instruction and the function's upvalues but `_ENV`: "did you mean
      `print`?". A name qualifies within two edits, counting an insertion, a deletion, a
      substitution, or a swap of two neighboring bytes as one edit, and with fewer edits than the
      undefined name has bytes, so a one-letter name gets no hint. The fewest edits win, then the
      lowest name in byte order. A name longer than 64 bytes gets no hint, and past 1,000
      candidate names the search stops with none, which bounds its cost.
    - **`nonlocal`.** For `local 'x' read before assignment`, when the nearest enclosing function
      that has a local named `x` where it makes the failing function's closure is found among the
      state's prototypes: "add `nonlocal x`".
    - **`tostring`.** For `+` between a string and a number, either way round: "convert with
      `tostring(n)`, or use an f-string".
    - **`:`.** For `attempt to index a nil value (local 'self')`, when `self` is the function's
      first parameter: "call it with `:`".
    - **Length.** For a list or a tuple indexed out of range, when the failing instruction's operand
      is one: "the list has 3 elements, at indexes -3 to 2", or "the list is empty". A tuple gets
      it too, since its error is the same.
  - **What gets no location or hint.** An error a native function or `error` raised has no span of
    its own, so it gets neither, as it gets no `chunk:line:` from the VM. An error raised in a
    coroutine or a finalizer gets no hint, since `resume` or the finalizer's warning catches it, and
    a syntax error, whose message names its line, keeps `Error::Syntax`.
- **Consequences:**
  - Good: the carets point at what the message talks about, which M2.20 prints as its `Accept` line
    wants.
  - Good: `pcall`, and every error a script catches, cost only one test more, since the search
    that names a variable also finds the span, and no value lives longer.
  - Good: M3.1 can add an error's kind and Lua value to `RuntimeError` without another change of
    shape.
  - Bad: the VM must find the enclosing function by searching every prototype of the state, since
    a prototype doesn't know its parent; that costs time only when an error reaches the host.
  - Bad: an error raised inside a coroutine gets no hint, since `resume` catches it first.
  - Bad: a hint reads the frame as it is when the error is raised, so a closure that changed the
    indexed table's local between the read and the error would make it look in the new table.
  - Bad: every test that compared `Error::Runtime` with a message now compares the message field.
  - Follow-up: M2.20 prints the location and the hint in `lunite run`; M16.3 shows them in the
    debugger; M3.1 adds the kind and the Lua value.
- **Alternatives considered:**
  - For the span, always the span of the instruction that raised the error: one rule, but the
    carets would sit under `pirnt("hi")`, and M2.20's `Accept` line would change.
  - For a hint's data, working out hints after the call returns from what is still alive, the
    globals and the debug information, which gives no hint for a field, a method, or a list; or a
    counted reference to the indexed value in every runtime error, which keeps objects alive longer
    and changes what `pcall` costs.
  - For the API, a struct variant, `Error::Runtime { message, location, hint }`, which M3.1 would
    change again.
- **Revisit when:** a user reports a hint that sent them the wrong way, a host needs hints for
  errors in coroutines, or searching the prototypes shows in a profile of a host's error path.

## ADR-0057 — Give a chunk its arguments with `Chunk::args`, and run a script as `lua` runs one

- **Status:** Accepted
- **Date:** 2026-12-03
- **Context:**
  - M2.19 builds `lunite run <script> [args...]`, "with the `arg` table set as PUC-Rio's `lua`
    sets it". PUC-Rio's `lua.c` sets the global `arg` to a table that holds each command-line
    argument at its position less the script's (`createargtable`), and calls the script with the
    arguments after it as `...` (`pushargs`). It reads the script with `luaL_loadfilex`, which skips
    a UTF-8 byte order mark and a first line that starts with `#`, such as
    `#!/usr/bin/env lua`.
  - M2.18's minimal API (ADR-0055: every script runs through the embedding API) has no tables and
    runs a chunk with no arguments, so a host can do neither. M3.1's full API, with handles to
    tables and functions (ADR-0034: handles with no lifetime), will.
  - On 2026-12-03 the agent asked the owner how M2.19 sets `arg` and `...`: with one new method,
    `Chunk::args`, and a chunk of the command-line tool's own that builds `arg`; with `Chunk::args`
    and a second method that sets a global to a table of strings; or with no change to the API,
    building `arg` from a generated chunk of escaped string literals and leaving `...` empty until
    M3.1.
- **Decision** (the owner chose the first answer on 2026-12-03):
  - **`Chunk::args(values)`** gives a chunk the values it gets as `...`, as `Value`s, in place of
    any given before; without it, a chunk gets none. The VM's call counts its own references to
    them, and the API releases each string it made for them once the call ends.
  - **`run` builds `arg` with a chunk of its own,** which gets the script's position and every
    command-line argument, the program's name first, as `...`, stores each argument at its position
    less the script's, and sets the global with `global arg = t`. So `lunite run -W main.lua a`
    puts the program's name at `arg[-3]`, `run` at `arg[-2]`, `-W` at `arg[-1]`, `main.lua` at
    `arg[0]`, and `a` at `arg[1]`, as `lua -W main.lua a` fills `arg[-2]` to `arg[1]` (ADR-0024:
    `arg` keeps Lua's layout). Each argument is a string of the bytes the operating system gives:
    the bytes themselves on Unix, and WTF-8, which is UTF-8 for valid Unicode, on Windows.
  - The agent chose the rest, as PUC-Rio's `lua` does it:
  - **The script's file.** `run` reads it as `parse` does, so a file over 16 MB is one it can't
    read, with status 2. It loads the code from after a UTF-8 byte order mark and a first line that
    starts with `#`, keeping that line's line feed so that line numbers stay the file's, as
    `luaL_loadfilex` does; a runtime error's location counts its offsets from there. The chunk's
    name is `@` and the path as the command line gives it, so messages name the script as `lua`'s
    do.
  - **Output.** What the script prints goes to standard output, which writes each line once it
    ends, so each `print` shows at once, as `lua` flushes after each. A write that fails, such as to
    a pipe whose reader has closed, ends the binary at once with `lunite: cannot write the
    output:`, the reason, and status 2, as `SIGPIPE` ends `lua`; the finalizers still waiting don't
    run.
  - **Warnings** start off and go to standard error, as `lua` writes them: `-W` turns them on, and
    the warnings `@on` and `@off` turn them on and off (ADR-0048: warnings go to a sink the host
    sets).
  - **Errors.** A script that doesn't compile or raises an error ends with `lunite:` and the
    message on standard error, as `lua` writes it without its traceback, and status 1. M2.20 adds
    the source line, the carets, and the hint.
  - **The options** come before the script, and every argument after the script goes to it, as in
    `lua`. After `--`, the next argument is the script. A lone `-` names a file, not standard input,
    as everywhere in `lunite`, where `lua` reads standard input for it.
- **Consequences:**
  - Good: `arg` and `...` hold what `lua` gives them, so a ported script that reads either prints
    what it printed on `lua`.
  - Good: the API grows by one method, which M3.1 can keep beside a function's `call`.
  - Bad: the `arg` chunk runs before the script, so a run through the binary counts its
    instructions and bytes, and logs other collections than the embedding API's run does. No log
    of a run through the binary is stored.
  - Bad: a script that goes on printing after its output closes stops without running its
    finalizers, as `lua` does when `SIGPIPE` ends it.
  - Bad: the bytes of a message that aren't valid UTF-8 show as U+FFFD on standard error, where
    `lua` writes them as they are.
  - Follow-up: M2.20 prints runtime errors in the text format; M3.23 adds `-e`, `-l`, and
    `LUNITE_INIT`, which run before the script, so `run` then reads the script's arguments back
    from the global `arg`, as `lua`'s `pushargs` does; M3.22 gives `run` `Options::trusted()`.
- **Alternatives considered:**
  - `Chunk::args` and a method that sets a global to a table of strings at integer keys, so that
    `run` builds `arg` in Rust as `lua.c` builds it in C: no Lua code runs before the script, but
    the second method serves only the command-line tool until M3.1's handles replace it.
  - No change to the API: `arg` from a generated chunk whose string literals escape each
    argument's bytes, and `...` empty until M3.1, so a script that reads `...` prints something
    other than what `lua` prints.
  - For the file's first line, a file mode in `Chunk` and in the VM's `load_text`, so that the
    lexer's `Origin::File` reads the whole file and offsets count from its first byte: a change to
    the API of two published crates, for what loading the code from after that line does as well.
  - For a failed write, going on with the output dropped and reporting it at the end, which never
    ends a script that prints forever into a closed pipe.
- **Revisit when:** M3.1 builds handles and function calls, a host needs a chunk's arguments in
  another form, or a user reports that `run` stopped a script whose output closed before it was
  done.

## ADR-0058 — Keep a state on one thread, move limits to M3.5, and build userdata in a task of its own

- **Status:** Accepted
- **Date:** 2026-12-04
- **Context:**
  - M3.1 builds the full embedding API, and its `Decide first` line asks whether `Lua` implements
    `Send`, so a host can move a state to another thread between calls
    ([`specs/lunite.md`](specs/lunite.md)). A type is `Send` only when every field is, so a
    `Send` state needs every Rust function, userdata, and sink it holds to be `Send` too.
  - ADR-0034 (handles with no lifetime, checked against their state) builds every handle on the
    standard library's `Rc` and `Weak`, which aren't `Send`. `unsafe` is forbidden outside the JIT
    (ADR-0013), so the API can't declare `Send` by hand; a `Send` state would need `Arc`, `Weak`, and
    a `Mutex` around the VM, which costs a lock on each call into the state and an atomic count on
    each handle's clone and drop. The VM's native functions are plain `fn` pointers, and its output
    and warning sinks are `FnMut` closures that needn't be `Send`.
  - M3.1's `Do` line also asks for "a way to change the limits between calls (ADR-0021)", but no
    limit exists until M3.5 (vm: limits) adds and enforces them, so in M3.1 such a method could only
    store numbers that nothing checks.
  - M3.1's `Do` line also asks for `UserData`, which needs a new kind of value in the VM, with its
    arena and charge, its place in the loop collector and in weak tables, its metatable and `__gc`,
    and its `type` and `tostring`, besides the host's trait.
  - On 2026-12-04 the agent asked the owner three questions: whether `Lua` implements `Send`, with
    the options of not `Send`, `Send` through `Arc` and a `Mutex`, or a `send` feature as mlua has;
    whether `Limits` and `Lua::set_limits` land in M3.1 or with their enforcement in M3.5; and
    whether userdata stays in M3.1 or becomes a task of its own.
- **Decision** (the owner chose the agent's recommendation for each on 2026-12-04):
  - **`Lua` isn't `Send`,** and neither is any handle. A state and every value taken from it stay
    on the thread that made the state. Rust functions, sinks, and userdata need not be `Send`. A host
    that runs scripts on several threads makes one state per thread, as
    [`01-architecture.md`](01-architecture.md#threads) says.
  - **`Limits`, the limits in `Options`, and `Lua::set_limits` move to M3.5,** which builds them
    with the checks that enforce them.
  - **Userdata becomes M3.2 (lunite: userdata),** listed after M3.1 and before M3.3,
    whose `Api` registers userdata types. M3.1 builds the rest of its `Do` line: handles, `IntoLua`
    and `FromLua`, Rust functions, the registry, `Lua::collect`, the loop collector's options and
    the hash seed, and errors with their kinds.
- **Consequences:**
  - Good: a handle's clone and drop cost one `Rc` count, and a call into a state takes no lock.
  - Good: a host's closures may hold `Rc` and `RefCell`, as the crate's examples do for output.
  - Good: each of M3.1 and M3.2 is a change a reviewer can read in one sitting.
  - Bad: a host can't build a state on one thread and hand it to another, such as a worker pool
    that runs each script where it is free. It keeps each state on its own thread instead.
  - Bad: adding `Send` later changes the handles' representation and adds bounds to
    `Lua::create_function`, a break in the public API.
  - Follow-up: M3.5 builds `Limits`, `Options`' limits, and `Lua::set_limits`; M3.2 builds
    userdata; M3.3 and M3.16 depend on M3.2.
- **Alternatives considered:**
  - `Send` through `Arc`, `Weak`, and a `Mutex` around the VM: a state could move between threads,
    at the cost of a lock per call and atomic counts per handle, with `Send` bounds on everything a
    host gives a state, and ADR-0034's `Rc` superseded.
  - A `send` feature, as mlua has: both at once, but every build twice to test and cover, and a
    feature that adds trait bounds, which breaks a crate in the same build that passes a closure
    that isn't `Send`.
  - `Lua::set_limits` in M3.1, storing limits that M3.5 enforces: the API takes its final shape
    sooner, but for one task it accepts limits that it doesn't check.
  - Userdata in M3.1: one task as the roadmap first wrote it, and one very large change.
- **Revisit when:** a host asks to move a state between threads, or M6.8's benchmarks show that
  keeping a state per thread costs a host more than a lock per call would.

## ADR-0059 — Run no Lua code after a limit stops a call, hold its finalizers, bound a dropped state's, and keep PUC-Rio's call depth

- **Status:** Accepted
- **Date:** 2026-12-04
- **Context:**
  - M3.5 (vm: limits) builds the memory and instruction limits of
    [`specs/sandbox.md`](specs/sandbox.md#limits). ADR-0014 (the VM is the sandbox), which the owner
    accepted on 2026-12-04, makes a limit error pass every `pcall` and `xpcall` to the host.
  - When a limit stops a call, the blocks it leaves may hold `<close>` variables, whose `__close` an
    error calls with the error's value, and finalizers may wait in the queue, which runs at the
    call's next safe point. Either one is Lua code that would run after the limit, with no budget
    left to bound it.
  - ADR-0021 (instructions are limited per call, a collection's finalizers included) already holds
    a stopped collection's remaining finalizers for the next collection, so they never run in an
    unrelated call. It leaves open under what limit the finalizers that run when a state is dropped
    run. `Drop` for `lunite_vm::Vm` runs them all to their end, as PUC-Rio's `lua_close` does, so
    a finalizer that loops forever hangs the host.
  - The sandbox spec lists call depth as a limit with PUC-Rio Lua 5.5.1's values, 1,000,000 stack
    slots and 200 nested calls of metamethods, finalizers, and native functions, which the VM
    already enforces with `stack overflow` and `C stack overflow`, errors that `pcall` catches.
  - On 2026-12-04 the agent asked the owner four questions: whether to accept ADR-0014; whether the
    `__close` calls and the pending finalizers run with a reserve of instructions after a limit
    stops a call, are skipped, or only the `__close` calls run; under what limit a dropped state's
    finalizers run; and whether a host can set the call depth.
- **Decision** (the owner chose the agent's recommendation for each on 2026-12-04):
  - **No Lua code runs in a call after a limit stops it.** The blocks the call leaves don't call
    their `<close>` variables' `__close`, and no message handler of `xpcall` runs for the limit
    error. The values the call held are released.
  - **Its pending finalizers wait for the next collection.** The finalizers waiting when a limit
    stops a call, and those that releasing its values queues, are held with a stopped collection's,
    in their order. They run at the start of the next collection, before its own, and never at
    another call's safe point.
  - **A dropped state's finalizers run under its limits, as one call.** Dropping a state runs the
    held finalizers, then the waiting ones, then those of every object still marked, against one
    instruction budget and the memory limit set last. When a limit stops them, its error goes to
    the warning sink, as a finalizer's error does, the rest are skipped, and every object is still
    freed.
  - **Call depth keeps PUC-Rio's fixed limits.** No setting changes the 1,000,000 stack slots or
    the 200 nested calls, whose errors scripts can still catch; the memory and instruction limits
    bound deep recursion for a host.
- **Consequences:**
  - Good: a limit is a hard bound. After it, a hostile script runs nothing, not even its cleanup
    code.
  - Good: dropping a state can't hang the host, and costs at most one call's budget.
  - Good: one rule holds every finalizer that a stopped call leaves, the rule ADR-0021 set for a
    stopped collection's.
  - Bad: a script that releases a host resource only in `__close` doesn't release it when a limit
    stops the script; a `__gc` on the same object, or the host, has to.
  - Bad: when a limit stops a dropped state's finalizers, the rest never run.
  - Bad: with automatic collections off, held finalizers wait for the host's next `Lua::collect`,
    and keep their objects' memory until then.
  - Follow-up: M3.5 builds all four, and the sandbox, memory, and VM specs record them.
- **Alternatives considered:**
  - Run the `__close` calls and the pending finalizers with a small reserve of instructions after
    the stop: friendlier to cleanup code, but a script gets bounded work past its limit, and the
    reserve needs a reserve of memory too.
  - A reserve for the `__close` calls only, with finalizers held: the same costs, for `<close>`
    alone.
  - Run a dropped state's finalizers with no limit, as `lua_close` does: one that loops forever
    hangs the host.
  - Run no finalizer when a state is dropped: it can't hang, but it changes M2.11's behavior and
    Lua's, whose scripts may count on `__gc` running at the end.
  - A host setting for the call depth: one more setting, and a second error, which `pcall` couldn't
    catch, for the same overflow.
- **Revisit when:** a host reports a resource that a script released only in `__close` and that
  leaked when a limit stopped the script, or needs a lower call depth than the memory limit gives.

## ADR-0060 — Give native functions values the VM counts, count each byte the string functions make, fuzz the string library, and refuse numbers as `gsub` replacements

- **Status:** Accepted
- **Date:** 2026-12-05
- **Context:**
  - M3.7 (stdlib: strings and patterns) builds the `string` library's functions from `byte` to
    `upper`, apart from `dump`, `format`, `pack`, `packsize`, and `unpack`, which M3.20, M3.8, and
    M3.9 build, and the pattern matching of §6.4.1 of the Lua 5.5 manual.
  - PUC-Rio Lua 5.5.1's `string.gmatch` returns a C closure whose upvalues hold the subject, the
    pattern, and where the next search starts. A Lunite native function holds no Lua value:
    `Heap::create_native` takes a Rust function, and `Heap::create_native_closure` a Rust closure,
    whose captures the VM can't count, release, or trace for the loop collector. The memory spec
    already lists native functions among the objects that can be in a loop, "with its captured
    values".
  - The sandbox spec counts one work unit for each byte `string.rep` makes and each step of the
    pattern matcher. A copy of an existing string counts nothing, so one call of `string.upper` on
    a string of 100 MB does 100 MB of work for one instruction, and a loop of such calls does work
    far past what the instruction limit means to allow. M3.6 found the same gap in joins with `+`
    and in f-strings.
  - M3.6's note says the `interpreter` fuzz target opens only the base library, so the fuzzer
    can't reach the pattern matcher, which reads patterns that scripts write.
  - PUC-Rio's `string.gsub` writes the text of a number that a replacement function or table
    returns, and takes a number as the replacement itself. ADR-0023 says no library function
    converts between strings and numbers.
  - On 2026-12-05 the agent asked the owner four questions: how `gmatch`'s iterator keeps its state,
    which string functions count work units, whether this task opens the string library in the
    fuzz target, and what `gsub` does with a number as a replacement.
- **Decision** (the owner chose the agent's recommendation for each on 2026-12-05):
  - **Native functions hold values.** A native function can hold Lua values, a number fixed when it
    is made, as PUC-Rio's C closures hold upvalues. The VM counts 16 bytes for each, holds a counted
    reference to each, releases them when it frees the function, and the loop collector traces
    them. A native function without values keeps its charge of 24 bytes. `gmatch`'s iterator keeps
    its subject, its pattern, and its positions in its values.
  - **Every string function counts the work it does.** One unit for each byte that `string.sub`,
    `lower`, `upper`, `reverse`, `rep`, `char`, and `gsub`'s result make, one for each value that
    `string.byte` returns, one for each byte that a plain `string.find` compares, and one for each
    step of the pattern matcher. Work known before it starts is counted before it starts, so it
    stops before it allocates.
  - **The fuzzer runs the string library.** The `interpreter` fuzz target opens the string library
    beside the base library, with a corpus program that calls its functions and patterns.
  - **`gsub` refuses numbers.** A replacement function or table that returns a number raises
    `invalid replacement value (a number)`, as PUC-Rio's message names any other type, and a number
    as the replacement argument raises
    `bad argument #3 to 'gsub' (string/function/table expected, got number)`, as Python's `re.sub`
    raises for a replacement that isn't a string.
- **Consequences:**
  - Good: `gmatch` needs no table or Lua function of its own, and M3.13's `coroutine.wrap` can keep
    its coroutine in a value of its function, as PUC-Rio's does.
  - Good: the instruction limit bounds the work of every string function, so no call of one does
    work in proportion to a string's size without paying for it.
  - Good: the fuzzer reaches the pattern matcher and the string functions with every program that
    names them.
  - Good: a number from a replacement function can't change a string unnoticed, the rule ADR-0023
    sets for every library function.
  - Bad: the Lua idiom `s:gsub("%d+", function(d) return tonumber(d) * 2 end)` raises an error; a
    port writes `tostring(...)` around the result.
  - Bad: a script runs fewer string operations under the same instruction limit than the sandbox
    spec promised before.
  - Follow-up: M3.7 builds the native functions' values, the public `Heap::spend`,
    `Heap::work_left`, and `Heap::make_room` that the library counts its work and memory with, the
    library, and the fuzz target's change, and updates the sandbox, memory, VM, and standard
    library specs. M3.13 keeps `coroutine.wrap`'s coroutine in a value of its function.
- **Alternatives considered:**
  - `gmatch`'s iterator as a Lua function, loaded once by the library, that closes over a table of
    the state and calls a native step function: no change to the VM, but each iterator is a Lua
    function, each `gmatch` call makes a table and a closure, and an error raised while iterating
    needs care to name the script's line.
  - Counting only `string.rep`'s bytes and the matcher's steps, as the sandbox spec said: less
    work in this task, but copies of a large string stay free.
  - Leaving the fuzz target to a later task: the pattern matcher, which reads hostile input, would
    go unfuzzed until then.
  - Writing a returned number's text, as PUC-Rio does: the idiom keeps working, but a library
    function converts a number to a string.
- **Revisit when:** a host's native functions need values that change size after they are made,
  or the instruction limit stops a string-heavy script that a host expected to finish, by more than
  the work it does.

## ADR-0061 — Count format widths in UTF-8 characters, word spec errors as Python does, and format each f-string field when it is evaluated

- **Status:** Accepted
- **Date:** 2026-12-05
- **Context:**
  - M3.8 (stdlib: `string.format` and number formatting) builds the format specification
    mini-language of Python's `format`, which an f-string field's spec, the base function
    `format(value, spec)`, and a `__format` metamethod use (ADR-0025: f-strings; ADR-0026: their
    details). The standard library spec's invariant 7 says `format` gives the string Python gives
    for a number or a string of the same value.
  - Python's strings hold code points, and its width, precision, and fill count them, so
    `format("é", "<3")` gives `é` and two spaces. A Lunite string holds bytes, as a Lua string
    does: `#s` and `string.format("%3s")` count bytes, so the same spec counting bytes would give
    one space, and a fill such as `★`, three bytes in UTF-8, would not parse as one character.
  - The standard library spec leaves the messages of a bad spec for M3.8 to record. CPython 3.12
    words them as sentences with capitals and, for some, a final period, such as
    `Unknown format code 'd' for object of type 'float'` and `Cannot specify ',' with 's'.`, while
    every Lunite message is lowercase with no final period, as PUC-Rio's are.
  - The compiler writes an f-string's plain fields, those with no `!r` and no spec, when the
    f-string's `JOIN` joins its parts, and a field with `!r` or a spec when it is evaluated. So in
    `f"{t} {u!r}"`, `u`'s `__tostring` runs, and `u` takes its object ID, before `t`'s, and in
    `f"{t} {change(t)}"`, `t` is written after `change` ran. Python writes each field when it is
    evaluated, left to right. M2.17's note on M3.8 left the order for this task to settle.
  - On 2026-12-05 the agent asked the owner three questions, one for each point above.
- **Decision** (the owner chose the agent's recommendation for each on 2026-12-05):
  - **Widths count UTF-8 characters.** In the mini-language, the width, the precision, and the
    fill count characters: each sequence of 1 to 4 bytes that `utf8.len` accepts as one code point,
    and each other byte on its own. A fill may be any one such character, and a precision cuts a
    string after that many characters, never inside one. `string.format` keeps C's rules and counts
    bytes.
  - **Spec errors use Python's words, lowercased.** Each message is CPython 3.12's, with a
    lowercase first letter, no final period, and Lunite's type names, `integer`, `float`, and
    `string`, so `format(1.5, "d")` raises `unknown format code 'd' for object of type 'float'`. A
    spec on a value that isn't a number or a string and has no `__format` raises
    `attempt to format a table value`, in the words of Lunite's other `attempt to` errors, where
    Python's names a method Lunite doesn't have.
  - **Each field is written when it is evaluated.** The compiler adds a `JOIN` of one register
    after each plain field that another field follows, so every field becomes text before the next
    is evaluated, as in Python. A `JOIN` of one string leaves it as it is. The last field needs no
    `JOIN` of its own: the f-string's `JOIN` writes it next, with nothing evaluated between.
- **Consequences:**
  - Good: `f"{name:<10}"` and `format(s, "^9")` pad text that isn't ASCII as Python does, so
    columns of names line up as they would in Python wherever each character takes one column.
  - Good: a Python programmer finds each spec error by searching for Python's words.
  - Good: an f-string runs its fields' `__tostring`, `__format`, and side effects in the order a
    reader sees them, and object IDs are given in that order.
  - Bad: `format` and `string.format` count differently, so `f"{s:>5}"` and
    `string.format("%5s", s)` pad a string of two-byte characters differently.
  - Bad: a field that another field follows costs one more instruction, and one more string when
    its value isn't a string.
  - Follow-up: M3.8 builds the mini-language, its messages, and the compiler's `JOIN`, and records
    them in the standard library, language, VM, and compiler specs.
- **Alternatives considered:**
  - Counting bytes, as Lua's strings do: one rule for both kinds of format, but Python's results
    hold only for ASCII text, and a fill that isn't ASCII needs a rule of its own.
  - CPython's messages exactly: easier to compare with Python, but unlike every other Lunite
    message.
  - Writing plain fields at the `JOIN`, as the compiler did: no extra instruction, but the order
    of metamethods and side effects differs from Python's whenever a later field has `!r`, a spec,
    or a call.
- **Revisit when:** a host needs `format`'s widths in terminal columns, for characters such as
  Chinese ones that take two, or a profile shows the extra `JOIN` of f-string fields.

## ADR-0062 — Shift the table library's positions without counting back, seed `table.sort`'s random pivots from the state, count each element the table functions touch, and refuse a float length

- **Status:** Accepted
- **Date:** 2026-12-06
- **Context:**
  - M3.10 (stdlib: the `table` library) builds §6.6 of the Lua 5.5 manual: `table.create`,
    `concat`, `insert`, `move`, `pack`, `remove`, `sort`, and `unpack`, with the positions of the
    standard library spec, and `sort` following PUC-Rio Lua 5.5.1's algorithm.
  - ADR-0023 (Python's operators and 0-based indexes) says every library position counts from 0,
    and that a negative one counts back from the end. The standard library spec's table of
    positions gives `table.insert` the positions 0 to `#t`. PUC-Rio's table functions take any
    integer as a key, so `table.unpack(t, -1, 1)` gives `t[-1]`, `t[0]`, and `t[1]`: a table,
    unlike a string, can hold keys below its first position.
  - PUC-Rio's `sort` is a quicksort that picks the middle element as its pivot. After a partition
    whose smaller side holds fewer than 1/128 as many elements as its larger side, it picks later
    pivots at random, from `luaL_makeseed`, which mixes the current time and a stack address. Its
    order of equal elements in such arrays therefore changes from run to run. ADR-0028 has
    Lunite give the same results on every target, and `#` already takes the random bits
    PUC-Rio takes from its state's seed from the heap's seed (ADR-0043: SipHash-1-3 of
    Lunite's own).
  - The sandbox spec counts `table.concat`'s bytes as work units, and no other table function's
    work. `table.move` over a range of absent keys, such as `table.move({}, 0, 2^40, 0)`, loops once
    for each key inside one instruction, so the standard library spec's invariant 2, that every
    function that can run long stops at the instruction limit, needs more.
  - PUC-Rio's `luaL_len` takes a `__len` result of `2.0` as the length 2. ADR-0024 refuses a float
    with an integer value where a library parameter takes an integer.
  - On 2026-12-06 the agent asked the owner four questions, one for each point above.
- **Decision** (the owner chose the agent's recommendation for each on 2026-12-06):
  - **Positions shift by one and never count back.** Each position a table function takes is
    PUC-Rio's minus 1, so a negative position names a negative key, as in Lua. `table.insert` takes
    0 to `#t`, and `table.remove` 0 to `#t` besides its default, `#t - 1`; any other position
    raises `position out of bounds`, negative ones included. Python's negative indexes are left to
    lists, whose library M3.11 builds.
  - **`table.sort` takes its random pivots from the state's seed.** Wherever PUC-Rio's `sort` calls
    `luaL_makeseed`, Lunite's takes the low 32 bits of the next output of a SplitMix64 stream
    that the heap starts from its seed, after the three outputs that make the hash key and the
    bits of `#`.
  - **The table functions count each element they touch.** One work unit for each element that
    `insert`, `remove`, `move`, `unpack`, `concat`, `pack`, and `sort` read or write, one for each
    byte `concat` makes, and one for each slot `table.create` makes, each counted before the work
    wherever the function knows its size first.
  - **A float length is refused.** A `__len` result that isn't an integer, `2.0` included, raises
    `object length is not an integer`.
- **Consequences:**
  - Good: every table function returns and raises what PUC-Rio's does for the same table with each
    integer key one higher, so the conformance script and its twin compare every result, the
    keys below 0 included.
  - Good: the same seed gives the same order of equal elements after `sort` on every target, and a
    script that doesn't know its state's seed can't choose an array that makes `sort` take
    quadratic time.
  - Good: the instruction limit bounds the work of every table function, as it bounds the string
    functions' (ADR-0060).
  - Bad: `table.remove(t, -1)` raises an error where a Python programmer expects the last element,
    and `table.remove(t)` on an empty table reads and clears `t[-1]`, as PUC-Rio's reads and clears
    `t[0]`.
  - Bad: two states with different seeds can leave equal elements of a long array in different
    orders, as two runs of PUC-Rio can, so conformance scripts avoid sorting such arrays.
  - Bad: a script runs fewer table operations under the same instruction limit than the sandbox
    spec promised before, and a `__len` that returns `2.0` works in PUC-Rio and fails here.
  - Follow-up: M3.10 builds the library, the heap's stream of pivot bits, and the plain-call
    operations a native function needs for `__newindex`, `__len`, `<`, and `==`, and updates the
    standard library, sandbox, and VM specs. M3.11 gives lists Python's negative indexes.
- **Alternatives considered:**
  - Counting back from the end in `insert` and `remove` only, as Python's `list.pop` and
    `list.insert` do: useful where PUC-Rio raises an error, but the two functions would follow a
    rule the other table functions don't.
  - Counting back everywhere, as ADR-0023's sentence reads: `table.unpack(t, -2)` would give the
    last two elements, but these functions could no longer reach keys below 0.
  - A fixed value for the random pivot, as a comment in PUC-Rio's `ltablib.c` suggests for those
    who don't want randomness: every state sorts alike, but a script can craft input that makes
    `sort` take quadratic time, bounded only by the instruction limit.
  - Counting only `table.concat`'s bytes, as the sandbox spec said, or every element but
    `table.create`'s slots, which the memory limit bounds: less to count, but a call of
    `table.move` or `table.create` could still do work in proportion to its arguments without
    paying for it.
  - Taking `2.0` as a length, as PUC-Rio does: one less difference from Lua, but the one place a
    float would stand in for an integer in the libraries.
- **Revisit when:** a script ported from Lua needs `table.remove(t, -1)` to remove the last element,
  a host needs equal elements in the same order under every seed, or the instruction limit stops a
  table-heavy script that a host expected to finish.

## ADR-0063 — Make `list`, `tuple`, and `set` callable libraries, sort lists as Python does, word a missing value's error without the value, and walk a list to its length

- **Status:** Accepted
- **Date:** 2026-12-06
- **Context:**
  - M3.11 (stdlib: the `list`, `tuple`, and `set` libraries) builds each collection's methods, the
    base functions `list`, `tuple`, and `set`, `string.join`, and the text of a collection, and
    settles each signature in the standard library spec, whose section on collections names
    Python's methods and meanings and leaves the signatures to this task.
  - The standard library spec says that `xs:append(v)` calls `list.append(xs, v)`, and that the
    base function `list(c)` builds a list. One global name can't hold both a function and a table
    of methods. Python's `list` is a type that can be called and that holds the methods. M2.18
    built `set` as a base function, whose `type` is `"function"` (ADR-0055: `set` built ahead of
    M3.11), and the sandbox spec lists `list`, `tuple`, and `set` as libraries a host grants apart
    from the base library.
  - Python's `list.sort` takes `key` and `reverse` by keyword and is stable: elements that compare
    equal keep their order. `table.sort` is PUC-Rio Lua 5.5.1's quicksort, which isn't
    (ADR-0062: `table.sort` follows PUC-Rio's algorithm).
  - CPython writes the missing value into some messages, through its `repr`: `3 is not in list`
    for `list.index`, and `KeyError: 3` for `set.remove`. Lunite writes a table's text through
    its `__tostring`, which can run any Lua code and raise an error of its own. Its other messages
    for collections are Python's (ADR-0050: Python's messages for collections), and its spec errors
    are CPython 3.12's, lowercased, with Lunite's type names (ADR-0061).
  - `ipairs` reads `t[0]`, `t[1]`, and so on to the first `nil`, through `__index` (ADR-0054:
    M2.17's choices), and `pairs` gives `next`, which takes tables only. A list can hold `nil`, and
    `for v in xs` visits each of its elements, `nil` included.
  - On 2026-12-06 the agent asked the owner four questions, one for each point above, and listed
    the smaller choices below beside them.
- **Decision** (the owner chose the agent's recommendation for each of the four questions on
  2026-12-06, and raised no objection to the smaller choices listed with them):
  - **`list`, `tuple`, and `set` are callable libraries.** Each global is its library's table,
    whose metatable's `__call` builds a collection, so `list(c)`, `list.append(xs, v)`, and
    `xs:append(v)` all work, as they do in Python. `type(set)` is `"table"`, where it was
    `"function"` since M2.18. Each library comes from its own opener, `open_list`, `open_tuple`,
    and `open_set`, so `set` leaves `open_base`, and the type's shared metatable, whose `__index`
    is the library, comes with it.
  - **`list.sort` is Python's.** `xs:sort([key [, reverse]])` is a stable merge sort that compares
    with `<`, calling `__lt`; it calls `key` once for each element, before it compares any, and
    sorts by the keys; and with a true `reverse` it reverses, sorts, and reverses again, so equal
    elements keep their order. As in CPython, the list is empty while it sorts, and a change to it
    in that time raises `list modified during sort` after the sorted elements go back.
  - **A missing value's error doesn't write the value.** Each takes CPython's form without the
    value's text: `list.remove(x): x not in list`, `list.index(x): x not in list`,
    `tuple.index(x): x not in tuple`, `set.remove(x): x not in set`, `pop from empty list`,
    `pop index out of range`, and `pop from an empty set`. Raising one calls no metamethod.
  - **`ipairs` and `pairs` walk a list or a tuple to its length.** Each gives every position from 0
    to `#xs - 1` with its element, `nil` included, reading each element as it is then, as
    `for v in xs` does. Tables keep Lua's rule of stopping at the first `nil`.
  - **The smaller choices**, each Python's where Python has one:
    - `insert(i, v)` puts an `i` before the start at the start and one past the end at the end;
      `pop([i])` takes the last element by default; and `index`, `slice`, and `unpack` take the
      bounds of a Python slice: a negative one counts back from the end, each is cut to fit, and
      `nil` stands for the default.
    - The constructors, `extend`, the set methods that take another collection, and `string.join`
      read their values from a list, a tuple, a set, or a table's sequence 0 to `#t - 1` read
      without metamethods, as `set(c)` has since M2.18.
    - `set.pop()` removes and returns the member that `next` would visit first.
    - `tostring` of a collection writes each element as an f-string's `!r` does, `set()` for an
      empty set, and Python's `[...]`, `(...)`, or `set(...)` where a collection holds itself. Each
      level of collections counts as a nested call, so more than 200 at once raise
      `C stack overflow`, and each byte of the text counts a work unit, with room made for it under
      the memory limit first.
    - Each function counts a work unit for each element it reads, writes, or compares, before the
      work wherever it knows the work's size first, as the table functions do (ADR-0062).
    - `string.join`'s error for an element that isn't a string follows ADR-0061's rule for
      CPython's messages: `sequence item 1: expected string instance, number found`.
- **Consequences:**
  - Good: a script calls a method as `xs:append(v)` or `list.append(xs, v)`, as in Python, and a
    host that grants the `list` library grants its constructor with it.
  - Good: `list.sort` keeps equal elements in order, as Python programmers expect, and gives the
    same order on every target and under every seed.
  - Good: raising a missing value's error never runs Lua code, so it can't fail in turn.
  - Good: `ipairs(xs)` and `for v in xs` visit the same elements.
  - Bad: `type(set)` changes from `"function"` to `"table"`, and a state without the `set` library
    has no `set` function, though `open_base` had one since M2.18.
  - Bad: a call of `list` goes through `__call`, so its argument errors are written by the library,
    which names the function as its call names it or by its type, as in
    `bad argument #1 to 'list'`.
  - Bad: `list.sort` and `table.sort` follow different rules, and a merge sort holds a second
    buffer of the list's length while it sorts.
  - Bad: `list.index(x): x not in list` doesn't say which value, unlike CPython's
    `3 is not in list`.
  - Follow-up: M3.11 builds the libraries and records each signature in the standard library spec;
    M3.21's allowlist grants `list`, `tuple`, and `set` as the sandbox spec lists them.
- **Alternatives considered:**
  - For the constructors, base functions with the methods reachable only through each type's
    metatable: `type(set)` stays `"function"`, but `list.append(xs, v)` raises
    `attempt to index a function value`.
  - For `list.sort`, PUC-Rio's quicksort with a comparator, as `table.sort` has: one algorithm for
    both, but equal elements may change order, unlike Python's.
  - For the messages, CPython's with the value's text, such as `3 is not in list`: closer to
    CPython, but raising the error may call `__tostring`, which may raise an error of its own.
  - For `ipairs`, stopping at the first `nil` for a list too, as for a table: one rule for every
    value, but `ipairs([1, nil, 3])` gives one element of three.
- **Revisit when:** a host needs `type(set) == "function"`, a script needs `list.sort` to take a
  comparator of two arguments, or a user asks for the value in a missing value's error.

## ADR-0064 — Seed `math.random` from a keyed hash of the state's seed, count `utf8.offset`'s characters from 0, and count a work unit for each byte the `utf8` functions touch

- **Status:** Accepted
- **Date:** 2026-12-06
- **Context:**
  - M3.12 (stdlib: `math` and `utf8`) builds §6.7 and §6.5 of the Lua 5.5 manual. The standard
    library spec says that `math.random` uses xoshiro256** seeded as PUC-Rio seeds it, and that
    `math.randomseed()` with no argument takes its seed from `RandomState`, or from the host's
    seed. It doesn't say where the generator's first seed comes from when a state opens the
    library.
  - PUC-Rio Lua 5.5.1 seeds the generator when it opens the library, and on `math.randomseed()`
    without arguments, from `luaL_makeseed`, which mixes the time and an address, and `randomseed`
    returns the two integers it seeded with. A Lunite state's seed comes from the standard
    library's `RandomState` by default, or from `Options::hash_seed`, which a host sets so that runs
    repeat exactly. The state's SipHash-1-3 key and `table.sort`'s pivot bits are outputs of a
    SplitMix64 stream started from that seed (ADR-0043: strings hash with SipHash-1-3; ADR-0062:
    `sort`'s pivots come from the seed). One whole output of SplitMix64 gives away the state of its
    stream, so a seed that `randomseed` returned from that stream would give away the hash key, with
    which a script could choose keys that collide.
  - The spec's table of positions says that `utf8.offset(s, n, i)` gives the start and the end of
    character n, counting from byte i, with n = 0 the character that holds byte i. PUC-Rio's n
    counts from 1: `utf8.offset(s, 1)` is the first character, and `utf8.offset(s, -1)` the last.
  - The string functions count a work unit for each byte they make or compare (ADR-0060), and the
    table functions one for each element they touch (ADR-0062). A `utf8` function reads a string
    from one end to the other, and `math.min` and `math.max` compare every argument, through `__lt`
    when one has it.
  - On 2026-12-06 the agent asked the owner four questions: one for each point above, and whether
    to accept the four smaller rules below.
- **Decision** (the owner chose the agent's recommendation for each of the four questions on
  2026-12-06):
  - **`math.random` takes its seeds from a keyed hash of the state's seed.** `Heap::make_seed`
    gives SipHash-1-3 of a count of the seeds it has given before, under a second key, which it
    makes as the hash key is made but from the seed's bitwise complement. The library seeds its
    generator with one when it opens, as PUC-Rio's `luaopen_math` does with `luaL_makeseed`, and
    `math.randomseed()` with no argument takes one as its first seed and the generator's next
    output as its second, as PUC-Rio's does. A state whose seed comes from `RandomState` gets a new
    sequence on each run, a state with a fixed seed gets the same one, and a seed that `randomseed`
    returns says nothing of the hash key.
  - **`utf8.offset` counts characters from 0.** `utf8.offset(s, 0, i)` gives the character that
    holds byte i; with n > 0, the nth character after it, which PUC-Rio's n + 1 names; and with a
    negative n, the character n back from byte i, as in PUC-Rio. So `utf8.offset(s, 1)` gives the
    second character and `utf8.offset(s, -1)` the last, as Python's `s[1]` and `s[-1]` do. It
    returns the position of the character's first byte and the position after its last, so
    `s:sub(utf8.offset(s, n))` is the character.
  - **The `utf8` functions count a work unit for each byte.** Each counts one for each byte it
    reads or makes, and `math.min` and `math.max` one for each argument after the first, each of
    which they compare. The other `math` functions do a fixed amount of work and count none.
  - **The smaller rules:**
    - The `lax` argument of `utf8.len`, `utf8.codepoint`, and `utf8.codes` is tested by Python's
      truth, as `string.find`'s `plain` is (ADR-0025: Python's truth), so `0` and `""` are false.
    - `math.tointeger("8")` returns `fail`, as for any other value that isn't a number, where
      PUC-Rio converts the string (ADR-0023: no conversion between strings and numbers);
      `math.tointeger(3.0)` returns 3, as ADR-0024 says.
    - `utf8.codepoint(s, i)`'s j is the position after i once i is placed, as PUC-Rio's `pose`
      defaults to its `posi`, so `utf8.codepoint(s, -1)` reads the last byte.
    - `math.ldexp(x, e)` takes the low 32 bits of `e` as a C `int`, as PUC-Rio's cast does on
      x86-64 Linux, so `math.ldexp(1, 4294967297)` is 2.0.
- **Consequences:**
  - Good: a host that fixes the seed replays a script's `math.random` calls exactly, those before
    any `randomseed` included, and a script whose state has a random seed can't predict them.
  - Good: `math.randomseed(42)` gives PUC-Rio's sequence, each integer moved by the ranges that
    start at 0 and stop before their end.
  - Good: `utf8.offset`'s n names a character as an index from 0, as every other position does.
  - Bad: Lua code that calls `utf8.offset(s, n)` with n > 0 must pass n − 1 when it is ported.
  - Bad: `math.tointeger` of a numeric string gives `fail` where PUC-Rio gives an integer.
  - Follow-up: M3.12 builds `Heap::make_seed` and the two libraries, and records each rule in the
    standard library spec; M3.15 brings the host's seed, which `make_seed` then draws from with no
    change of its own.
- **Alternatives considered:**
  - For the seed, new bits from `RandomState` each time the library opens and each time
    `randomseed()` runs: closer to PUC-Rio's clock, but a host that fixes the seed couldn't replay a
    script that never seeds the generator, and tests couldn't fix its sequence. Drawing from the
    SplitMix64 stream of `table.sort`'s pivots: rejected, because `randomseed()` returns its seed,
    which would give away that stream and the hash key.
  - For `utf8.offset`, PUC-Rio's n, with only the byte positions moved: Lua code ports unchanged,
    but `utf8.offset(s, 1)` would name the first character while every other index 1 names the
    second.
  - For the work units, one for each character: fewer units for text outside ASCII, but the units a
    malformed string costs would depend on where decoding stops.
- **Revisit when:** a host needs `math.random` to differ between runs under a fixed seed, or users
  porting Lua code report `utf8.offset`'s n as a common mistake.

## ADR-0065 — Give the main thread an object, resume `coroutine.wrap`'s coroutines in a mode of their own, and raise memory errors without a position

- **Status:** Accepted
- **Date:** 2026-12-07
- **Context:**
  - M3.13 (stdlib: the `coroutine` library) builds §6.2 of the Lua 5.5 manual on the VM's threads
    (ADR-0053: coroutines as states the one loop switches between). ADR-0053 gave the main thread
    no object, and left to M3.13 how `coroutine.running` names it.
  - In PUC-Rio Lua 5.5.1, read on 2026-12-07 in `lcorolib.c` and `ldo.c`, `coroutine.running()` on
    the main thread returns the main thread, a thread value, and `true`. `coroutine.status` names
    it `running` on the main thread and `normal` while a coroutine runs, `coroutine.resume` refuses
    it with `cannot resume non-suspended coroutine`, and `coroutine.close` raises
    `cannot close main thread` on the main thread, and `cannot close a normal coroutine` inside a
    coroutine, with the position of its caller, since `luaL_error` adds one.
  - `coroutine.wrap`'s function, `auxwrap`, resumes its coroutine and returns the values it gets.
    When the resume fails, it closes the coroutine with `lua_closethread` if an error ended it,
    and raises the error, or the last error of the close's `__close` calls. Before a string it
    adds the position of the function's caller, `luaL_where(L, 1)`, unless the status is
    `LUA_ERRMEM`, a memory error. A Lunite native function ends its call with a request to
    resume (ADR-0053) and doesn't run again when the coroutine yields, returns, or fails, so it
    can't close the coroutine or raise its error itself.
  - `coroutine.isyieldable(co)` gives `lua_isyieldable(co)`: whether the thread counts no calls
    that can't yield. The main thread always counts one, a suspended, dead, or new coroutine
    counts none, and a normal one counts those it had when it resumed another.
  - On 2026-12-07 the agent asked the owner how `coroutine.running` should name the main thread:
    a thread object, which the state makes the first time a script asks for it and which takes
    304 bytes, as any thread's object does; or `nil` and `true`, a new difference from PUC-Rio,
    after which `coroutine.status(coroutine.running())` raises an argument error on the main thread
    and no script can compare a thread with the main one.
- **Decision** (the owner chose the first answer on 2026-12-07):
  - **The main thread's object.** `Vm::main_thread` and `NativeCall::main_thread` return a thread
    value for the main thread, which the state makes the first time one is asked for, under the
    memory limit, and holds until it is dropped. Its status is `running` while no coroutine runs
    and `normal` while one does. A resume refuses it as it refuses a running or normal coroutine,
    `Vm::is_yieldable` gives `false` for it, and closing it raises `Error::CloseMain`,
    `cannot close main thread`, on the main thread, and `Error::CloseNormal` inside a coroutine.
  - The agent chose the rest, as PUC-Rio does it:
  - **`wrap`'s resumes.** `NativeCall::resume_wrapped` asks the VM to resume a coroutine as
    `auxwrap` does: the results are the values alone, without `true`. A refused resume raises its
    message, and a coroutine that an error ended is closed first, in the same protected call that
    `coroutine.close` uses, after which the close's error is raised. A string gets the position of
    the Lua function that called the native function before it, or none when the host or another
    native function, such as `pcall`, called it.
  - **Memory errors.** A coroutine that a memory error ended, `Error::OutOfMemory`, remembers it,
    as does a close whose last `__close` error is one. `wrap` raises such an error without a
    position, as PUC-Rio raises `LUA_ERRMEM`, and an error of another kind that replaces it in a
    `__close` gets its position.
  - **`isyieldable`.** `Vm::is_yieldable` and `NativeCall::is_yieldable` give `false` for the main
    thread; for the running coroutine, whether it counts no calls that can't yield; for a normal
    one, whether it counted none when it resumed another; and `true` for a new, suspended, or dead
    one.
  - **Positions.** The library checks for a normal coroutine and for the main thread before it
    asks the VM to close one, so that `cannot close a normal coroutine` and
    `cannot close main thread` carry the caller's position, as `luaL_error` gives them. The VM's
    own errors for them stay without a position, for a host that closes a thread itself.
  - **Work units.** No function of the library counts work units of its own: each passes values
    that the instructions that made them already counted, as `select` and `pcall` do.
- **Consequences:**
  - Good: `coroutine.running`, `status`, `resume`, `close`, and `isyieldable` give PUC-Rio's results
    for the main thread, and a script can compare a thread with it.
  - Good: `coroutine.wrap`'s errors carry PUC-Rio's positions, and a coroutine that an error ended
    has its `<close>` variables closed before its error leaves the wrapped function.
  - Bad: the first `coroutine.running()` on the main thread takes 304 bytes, which the state holds
    until it is dropped, and can raise the memory limit's error.
  - Bad: a state holds one more value, and `NativeCall` has one more request for a native function
    to end its call with.
  - Follow-up: M3.13 builds the library and records these rules in the VM and standard library
    specs. M3.14 builds host functions that yield and tasks on the same switch.
- **Alternatives considered:**
  - For the main thread, `nil` and `true`, as above.
  - For `wrap`, a native function that calls `coroutine.resume` by a plain call and raises the
    error itself: no new request, but each call of a wrapped function would run a loop of the
    interpreter in Rust, with the stack each loop takes (ADR-0053), where a request runs the
    coroutine in the one loop. A continuation for every native function, as `lua_callk` takes:
    rejected by ADR-0053.
  - For memory errors, a position before every string, as for any other error: simpler, but
    `wrap` would differ from PUC-Rio for a memory error, whose message is a fixed string.
- **Revisit when:** M3.14's host functions need a continuation after a resume of their own, or a
  host needs a state that never makes the main thread's object.

## ADR-0066 — Run tasks only from the host, give each resume one result type, close a dropped task at the next operation, and let a pause hold a task's whole chain of coroutines

- **Status:** Accepted
- **Date:** 2026-12-07
- **Context:**
  - M3.14 (lunite: host functions that yield, and tasks) builds ADR-0037 (scripts that wait on
    the host, and a budget that pauses a script instead of stopping it). ADR-0037 names `Yield`,
    `Lua::spawn`, `Task::resume`, `Poll`, and `pause_on_limit`, and leaves open their signatures,
    which errors a resume returns and which it gives as `Poll::Failed`, when a dropped task's
    coroutine closes, and how a pause treats a coroutine that the task resumed.
  - Every operation of the embedding API takes the state it runs in (ADR-0034: handles with no
    lifetime, checked against their state). A resume from the host starts an instruction budget of
    its own (ADR-0021: instructions are limited per call), which a Rust function's call, inside
    the host's call, can't start.
  - A handle can't release its value when it is dropped, since a running script may have the
    state's heap borrowed, so the state releases it at its next operation. Closing a coroutine
    runs its `__close` metamethods, which are Lua code.
  - The VM switches coroutines in one loop of the interpreter (ADR-0053: coroutines as states the
    one loop switches between). A coroutine that a task resumed with `coroutine.resume`, such as a
    generator, runs inside the task, and a budget can run out in it.
  - The agent made these choices on 2026-12-07 while working M3.14, in a session that couldn't stop
    to ask the owner, and drafted this record as proposed. The owner accepted it the same day, once
    the code was built.
- **Decision** (the owner accepted it on 2026-12-07):
  - **Yield.** `Yield<T>(pub T)` holds any `IntoLuaMulti` type: one value, a tuple, `()`, or
    `Variadic`. A Rust function's result type decides whether it yields, through the associated
    constant `IntoLuaMulti::YIELDS`, which is `true` only for `Yield`, so the choice costs nothing
    at run time and no new trait. The type info of `Yield`'s values is any number of values of
    type `any`, since a yielding function's call returns the next resume's values.
  - **Spawn.** `Lua::spawn(&Function, args)` makes a coroutine of the function and returns a `Task`,
    whose first resume passes `args` before its own. It checks that the function and each argument
    are of the state then, not at the first resume. `Task::pause_on_limit(self)` returns the task
    made to pause.
  - **Resume.** `Task::resume(&mut self, &mut Lua, args)` converts the values a task yields or
    returns into one type `R: FromLuaMulti`, as `Function::call` does: a host whose task yields one
    type and returns another asks for `Value` or `Variadic<Value>`. It takes a `Lua`, not any
    `State`, so a Rust function can't resume a task: its call can't start a budget of its own.
  - **Results.** An error that ends the task, a limit's error included, is `Poll::Failed`, with its
    location and hint, which the VM now works out for an error that leaves a task's coroutine as it
    does for one that leaves the host's call (ADR-0056). The resume returns `Err` without running
    the task for a dead task, a task whose coroutine a paused task resumed, and a task or an
    argument of another state or of a dropped one, and returns `Err` for a value that `R` can't
    hold, for an internal error, and for a limit that stops a finalizer after the task yields or
    returns, as `Function::call` does. `Poll` and the VM's `Resumed` are exhaustive enums, since
    their four ends are ADR-0037's.
  - **Drop.** Dropping a task queues its coroutine, and the state closes it at its next operation
    from the host, as a call from the host with a budget of its own, before the operation runs. A
    task dropped inside a Rust function waits for the host's next operation. The close's error is
    dropped and its value released, since no one is left to get it. A state that is dropped first
    closes none, as PUC-Rio Lua 5.5.1's `lua_close` closes no coroutine.
  - **Pause.** A pause falls before an instruction when the walk from the running coroutine up
    through the coroutines that resumed it meets no call that can't yield before it reaches a task
    made to pause. The chain waits as it stands: the task's coroutine and those it resumed show as
    `normal` to scripts, a script's resume or close of one refuses it, and the next resume of the
    task goes on in the coroutine that ran. The values a resume passes to a paused task are dropped.
    A pause holds the call's waiting finalizers for the next collection, as a limit's error does
    (ADR-0059), so no Lua code runs in a call after its budget runs out.
  - **Closing a paused task.** The task's coroutine closes as a suspended one does, and each
    coroutine it resumed that hadn't yielded back is left dead without its `__close` calls, as an
    internal error leaves one, since their frames wait inside a resume that no longer returns.
- **Consequences:**
  - Good: a host writes `wait()` as a Rust function that returns `Yield`, keeps tasks in its own
    types, and runs a long script a slice per frame with no change to the script.
  - Good: a task's failure carries the location and hint of a host's call, and every error that
    stops a task is a value the host matches on.
  - Bad: only the host resumes a task; a Rust function that wants to run one hands it back to the
    host.
  - Bad: a dropped task's `__close` metamethods run at the start of whatever operation comes next,
    such as `Table::raw_get`, and their errors are lost.
  - Bad: a generator that a paused task resumed loses its `<close>` variables when the task is
    dropped before it goes on.
  - Follow-up: M17.7 and M18.3 pause compiled code at the same instruction, as ADR-0037 says.
- **Alternatives considered:**
  - `Task::resume` taking any `State`: a Rust function could run a task, but its resume would run
    inside the call's budget, so a pause would stop the host's whole call; refused.
  - Separate result types for yielded and returned values, `Poll<Y, D>`: more exact, but every
    resume would name two types.
  - Limits as `Err` instead of `Poll::Failed`: a host would handle the same end of a task in two
    places; ADR-0037 makes a failure a `Poll`.
  - Closing a dropped task at once: impossible while a script has the state's VM borrowed, which is
    when a Rust function drops one.
  - A pause only when the task's own coroutine runs: a task that iterates a generator would never
    pause in it, and a long generator would stop the task at the limit.
- **Revisit when:** a host needs to resume a task inside a Rust function, needs the error of a
  dropped task's close, or reports that a paused generator's lost `<close>` variables leaked a
  resource.

## ADR-0067 — Give a state the host's clock as a `Clock` trait, count the standard clock's processor time from the state's start, and leave the `os` time functions to M3.16

- **Status:** Accepted
- **Date:** 2026-12-07
- **Context:**
  - M3.15 (lunite: a clock and a hash seed from the host) builds what ADR-0028 (the targets,
    host services, math, and tests of the six platforms) asks of a browser's host:
    `Options::clock`, which gives a state its wall clock and its processor clock, and a fixed seed
    for a state given no `hash_seed` on `wasm32-unknown-unknown`, where the standard library has
    neither a clock nor a source of randomness. ADR-0028 doesn't give the clock's shape.
  - M3.15's acceptance checked that `os.time` is absent on the web without a clock and gives the
    host's time with one. The `os` library is M3.16's, which depends on M3.15, and M3.15's own note
    says M3.16's time functions are the ones that use the clock.
  - Rust's standard library has a wall clock, `SystemTime`, and a clock that only moves forward,
    `Instant`, which counts wall time. It has no clock of the processor time a program uses, which
    C's `clock` reads and PUC-Rio Lua 5.5.1's `os.clock` returns.
  - Rust's test harness can't run in a browser until M3.25 builds the web runner.
  - On 2026-12-07 the agent asked the owner four questions, each with a recommended option.
- **Decision** (the owner chose the recommended option for each of the four questions on
  2026-12-07):
  - **Scope.** M3.15 builds the clock and the seed, and M3.16 builds `os.time`, `os.clock`,
    `os.date`, and `os.difftime` on the clock. The check that `os.time` is absent on the web without
    a clock and gives the host's time with one moves to M3.16, which also decides how `os.date` and
    `os.time` with a table find the local time zone.
  - **A trait.** `lunite_vm::Clock`, which `lunite` re-exports, has two methods:
    `time(&self) -> i64`, the whole seconds since the Unix epoch, rounded down, as C's `time` gives
    them, and `processor_time(&self) -> Duration`, of which only the difference between two readings
    has a meaning, as with C's `clock`. A state holds its clock as an `Rc<dyn Clock>`, so
    `Options::clock` takes any `impl Clock + 'static`, and a clock that replays recorded times
    keeps its state in a `Cell`. `Options` stays `Clone` and `Debug`, but is no longer `Copy`,
    `PartialEq`, or `Eq`, and its builders are no longer `const fn`.
  - **The standard clock.** `SystemClock` reads `SystemTime` for its wall clock and counts the time
    since it was made, from `Instant`, as its processor clock. `Options::clock` is `None` by
    default, which gives a state a `SystemClock` made as the state is made, so its processor clock
    counts from the state's start. On `wasm32-unknown-unknown`, `SystemClock` doesn't exist, and
    `None` leaves the state without a clock.
  - **A check by hand.** Until M3.25's runner, the web behavior is checked in a headless browser on
    the development machine, with a WebAssembly module written for the check and kept out of the
    repository.
  - The agent chose the rest the same day, as the conventional options: the trait has `Debug` as a
    supertrait, so `Options` and the VM keep their derived `Debug`; `Vm::set_clock`, `Vm::clock`,
    and `NativeCall::clock` give native functions the clock, a VM made by `Vm::new` or
    `Vm::with_seed` has none, and `Lua::clock` gives a host its state's clock; and the fixed seed
    is 0, which `Heap::new` takes on `wasm32-unknown-unknown`, so `Vm::new` and `Lua::new` agree.
- **Consequences:**
  - Good: a host that replays a recorded run gives a clock that returns the recorded times, a web
    host gives one that reads the browser's, and a native host needs no code.
  - Good: M3.16's time functions read the clock in one place, `NativeCall::clock`, on every target.
  - Bad: the standard clock's processor time counts wall time, so `os.clock` will keep counting
    while a script waits on the host or other threads run, where PUC-Rio's counts only the
    processor time its process uses. The stdlib spec lists it as an intended difference from
    PUC-Rio.
  - Bad: a host that copied an `Options` clones it now.
  - Bad: on the web, a state given no seed hashes every string alike in every run, so a script
    there can choose keys that collide; the instruction limit still bounds the work they cost
    (ADR-0020: the probe steps of table operations are bounded and counted).
  - Bad: the web check is by hand until M3.25 builds the web runner, which M3.26 runs in CI.
  - Follow-up: M3.16 builds the time functions on `NativeCall::clock` and decides the local time
    zone, by a method of `Clock` with a default body or another way; M3.25's web runner checks the
    fixed seed and the missing clock, on every change once M3.26 runs it in CI.
- **Alternatives considered:**
  - The four `os` time functions in M3.15: the acceptance as first written could be checked here,
    but local time would have to be decided now, and the standard library has no time zones.
  - A struct of two closures, `Clock::new(time, processor_time)`: shorter for a web host that wraps
    two JavaScript functions, but a stateful clock would share its state between two closures, and
    a local-time hook would need a new constructor.
  - The processor time from `/proc/self/stat` where it can be read, on Linux and Android: closer to
    PUC-Rio there, but in ticks of 10 ms, for the whole process, and different from one target to
    another.
  - A `SystemClock` in `Options::default()`: its processor clock would count from when the options
    were made, and states made from clones of the options would share it.
  - Leaving the web check to M3.25: no work by hand, but M3.15 would stay unticked until then.
- **Revisit when:** a host asks `os.clock` for the processor time its process used, the standard
  library gains a clock of processor time, or M3.16's local time needs a method of `Clock` that a
  default body can't give.

## ADR-0068 — Grant `io` and the rest of `os` with interim options, route the standard streams through the host, give local time from the clock, and stop a script with `os.exit`

- **Status:** Accepted; ADR-0074 replaces `Options::file_access`'s `Option` and `Options::os` with
  `Libraries`, and keeps `FileAccess` as the policy of every function that names a file; ADR-0079
  lets the output sink stop the script, as `os.exit` stops it; ADR-0099 gives `lunite run` no files
  unless a flag grants them
- **Date:** 2026-12-08
- **Context:**
  - M3.16 (stdlib: `io` and `os`, under the file access policy) builds §6.8 and §6.9 of the Lua 5.5
    manual, `dofile`, and `loadfile`. The sandbox spec grants `io` with one of four file access
    policies and keeps the rest of `os` off by default, but the switches that grant libraries come
    with M3.21's allowlist, which depends on M3.16's dependents.
  - PUC-Rio Lua 5.5.1's `io.stdin`, `io.stdout`, and `io.stderr` are the process's C streams. A
    `lunite` state sends `print` to the host's output sink, which drops it when the host sets
    none, and the conformance runner checks what a script prints through that sink.
  - ADR-0067 (the host's clock as a `Clock` trait) left M3.16 to decide how `os.date` and `os.time`
    with a table find the local time zone. Rust's standard library has no time zones, and reading
    the system's needs a reader of TZif files and POSIX `TZ` rules on Linux and macOS, and system
    calls that take `unsafe` on Windows.
  - The task spans `lunite-vm`, which raises the error of `os.exit`, `lunite-stdlib`,
    `lunite`, and `lunite-cli`, whose spec says `lunite run` passes on the status of
    `os.exit(n)`.
  - On 2026-12-08 the agent asked the owner four questions, each with a recommended option.
- **Decision** (the owner chose the recommended option for each of the four questions on
  2026-12-08):
  - **Granting.** Until M3.21, two options of `lunite::Options` grant the libraries that are off
    by default. `Options::file_access(FileAccess)` grants `io`, `dofile`, and `loadfile` under one
    of four policies: `FileAccess::NoFiles`, `ReadOnly(dir)`, `ReadWrite(dir)`, or `Unrestricted`.
    `Options::os(Os::All)` grants the rest of `os`, whose `remove`, `rename`, and `tmpname` follow
    the same policy, and reach no file when the host gave none. `io.popen` works only under
    `Unrestricted`. M3.21 moves both switches into `Libraries` and keeps `FileAccess`.
  - **Streams through the host.** `io.stdout` and `io.write` write to the output sink that `print`
    uses, `io.stderr` writes to a new error sink, and `io.stdin` reads from a new input source,
    which the host sets with `Lua::set_error_sink` and `Lua::set_input_source`. Without a sink,
    what goes to it is dropped, and without an input source, a read finds the end of the file.
    `lunite run` connects all three to the process's streams.
  - **Local time from the clock.** `Clock` gains `zone(time)`, with a default body that gives UTC:
    a `Zone` with the offset from UTC in seconds, whether daylight saving time is on, and the
    zone's name, which `%Z` writes. `SystemClock` keeps the default, so local time is UTC unless a
    host's clock gives another zone, an intended difference from PUC-Rio that the stdlib spec
    lists.
  - **One task, with the command-line tool.** M3.16 builds everything its `Do` lines list, and
    `lunite run` grants unrestricted file access and the rest of `os`, and exits with the status
    of `os.exit`.
  - The agent chose the rest the same day, as the conventional options or as PUC-Rio does:
    - **`os.exit`** raises the VM's `Error::Exit`, with the status and whether to close the state.
      No protected call catches it, and it stops the call as a limit does (ADR-0059: no Lua code
      runs after a limit stops a call): no `__close` or message handler runs, and the finalizers
      wait for the next collection. The host gets `lunite::Error::Exit`. `lunite run` drops
      the state first, which runs its finalizers, only when the script asked to close it, as
      `lua_close` runs them in PUC-Rio. Before it raises the error, `os.exit` writes what the
      buffer of each file the state's scripts opened holds, as C's `exit` flushes every stream, so
      a host that ends its process without dropping the state loses none of it.
    - **Paths under a directory policy** are resolved against the directory. The longest part of a
      path that exists is resolved with its symbolic links followed, and must lie inside the
      directory, and at most one name after it may be new, so a file can be made but no symbolic
      link that points nowhere is followed. A path outside raises the argument error
      `path outside the allowed directory`, a write under `ReadOnly` raises `path is read-only`,
      and any path under `NoFiles` raises `no file access`. `io.popen`, `io.tmpfile`, and
      `os.tmpname` reach outside any directory, so they need `Unrestricted`, and `os.execute()`
      gives `false` without it, as on a system without a shell. The race between the check and the
      open stays, as the sandbox spec says.
    - **The system's errors** are written as PUC-Rio's `strerror` writes them: on Unix, with the
      system's error number and message, and on other targets, with the number and message that
      glibc on Linux gives the error's kind, so a twin recorded on Linux reads the same.
    - **Work.** Each `io` function counts a work unit for each byte it reads, skips, or writes, and
      makes room under the memory limit for a result before it grows, as ADR-0060 (every string
      function counts the work it does) has the string functions do. A read that waits on a pipe or
      on the host's input source isn't counted while it waits.
    - **Without a clock**, `os.time` and `os.clock` are absent, and `os.date` needs its time, as
      ADR-0028 (the services a browser lacks come from the host) says.
    - **Arguments.** `io.write` and `file:write` write a number as `tostring` writes it, as
      PUC-Rio's do, since writing is what they are for, as `print` is. The fields of a date table
      take integers only, as every integer argument does (ADR-0023, ADR-0024). `os.setlocale`
      knows only the locale `C`.
    - **Reads.** `read` with a negative count raises `resulting string too large`, as PUC-Rio's
      buffer does, and a count past what is left reads what is left, without making room for the
      whole count first as PUC-Rio does, so a script can't make a state reserve memory it never
      fills.
    - **`dofile`** runs its chunk with a plain call, so a yield inside it raises
      `attempt to yield across a C-call boundary`, an intended difference from PUC-Rio, as
      `pairs` has for `__pairs` (ADR-0054).
    - **Recording.** `cargo xtask record` runs PUC-Rio with `TZ=UTC`, so a twin's local time is
      UTC, as the conformance runner's state has it, on any machine.
- **Consequences:**
  - Good: a host grants `io` or the rest of `os` today, and M3.21 changes only the switches' names.
  - Good: what a script writes to `io.stdout` reaches the host in order with `print`, the
    conformance runner checks it in the same process, and a sandboxed script can't make its host
    wait on the process's standard input.
  - Good: local time is the same on every target, and a host gives a zone in one method.
  - Bad: `os.date()` and `os.time` with a table give UTC on a machine in another zone, unless the
    host's clock gives it.
  - Bad: a `dofile` chunk can't yield, and a blocked read can't be stopped by the instruction limit.
  - Bad: the task is large: four crates, two conformance scripts, and the web check by hand.
  - Follow-up: M3.21 moves `Options::file_access` and `Options::os` into `Libraries`; M3.23's
    `--sandbox` refuses `io.open` with them.
- **Alternatives considered:**
  - One switch, `FileAccess` alone, whose `Unrestricted` also grants the rest of `os`: no host could
    have `os.exit` without unrestricted files until M3.21.
  - `Libraries` pulled forward with `io` and `os` flags: settles part of M3.21's design now.
  - The process's own streams, as PUC-Rio has them: `io.write` would skip the host's sink and land
    out of order with `print`, and only the binary pass could check it.
  - `SystemClock` reading the system's zone from `TZ` and `/etc/localtime`: about 800 lines more,
    a reader of files from outside the program, and still UTC on Windows, Android, and the web.
  - Splitting `os` into a task of its own: two smaller changes, but the owner had moved the web
    check of `os.time` into M3.16 (ADR-0067).
- **Revisit when:** a host asks for the system's time zone without writing a clock, M3.21 builds
  `Libraries`, or a script needs to yield inside `dofile`.

## ADR-0069 — Let a native function make a protected call of its own arguments where they lie, and use it in `pcall` and `xpcall`

- **Status:** Accepted
- **Date:** 2026-12-09
- **Context:**
  - ADR-0051 (protected calls as frames of the one loop) has a native function end its call by
    handing the VM a protected call of the values it pushed, so `pcall` and `xpcall` push a copy of
    each argument first. PUC-Rio Lua 5.5.1's `lua_pcallk` calls the function with its arguments
    where they lie: `luaB_pcall` puts one `true` below them, and `luaB_xpcall` moves the arguments
    after the handler up two slots, to make room for `true` and the function.
  - The copy holds every argument twice, so a protected call takes about half the arguments the
    stack has room for. Measured on 2026-12-09 on x86-64 Linux with the debug build of the
    `lunite` binary and PUC-Rio's `lua`, `pcall(select, "#", table.unpack(t))` returned `true`
    and the count for up to 499,994 values in `t` in Lunite, and 999,965 in PUC-Rio, and one
    value more made each return `false` and `stack overflow`. From 499,996 values on, the copy
    itself overflowed the stack before the protected call began, so that `pcall` didn't catch the
    error, and only a protected call around it did.
  - M3.16 (the `io` and `os` libraries) found the difference, and its roadmap note left it for a
    task of its own. `select`, `assert`, `coroutine.resume`, `coroutine.yield`, and the functions
    that `coroutine.wrap` makes push copies of their arguments too.
  - On 2026-12-09 the agent asked the owner two questions, each with a recommended option.
- **Decision** (the owner chose the recommended option for both questions on 2026-12-09):
  - **A protected call in place.** `NativeCall::protected_call_of_arguments(handler)` ends a
    native function's call with a protected call of its own arguments, where they lie: the VM calls
    the first argument with the others, and then the values the native pushed, without copying
    them. With `Some(index)`, the argument at `index`, counted from 0, is the message handler: the
    call takes it out of the arguments at once, and the values after it move down one slot. An
    index past the last argument gives no handler. The results, the errors caught, and the
    handler's rules are those of `NativeCall::protected_call`, which stays for a native function
    that builds the call it makes.
  - **`pcall` and `xpcall` only.** Both make the new call, `xpcall` with its second argument as the
    handler. `select`, `assert`, and the three coroutine functions keep their copies, and the
    roadmap's backlog holds them.
- **Consequences:**
  - Good: a protected call takes as many arguments as the stack has room for, and an overflow
    inside it is the protected call's to catch, as in PUC-Rio.
  - Good: `pcall` and `xpcall` no longer count and release a copy of each argument.
  - Bad: `NativeCall` has two ways to ask for a protected call.
  - Bad: `select`, `assert`, and the coroutine functions still overflow the stack with about half
    the arguments PUC-Rio's take.
  - Follow-up: the backlog's line for those five functions.
- **Alternatives considered:**
  - `NativeCall::keep_arguments(from)`, which would make the arguments from `from` on the first
    values the native pushed: `select`, `assert`, and the coroutine functions could use it too,
    but `xpcall` would still need its handler taken out of the arguments.
  - `protected_call` calling the arguments when the native pushed nothing: no new method, but a
    change to documented behavior, since pushing nothing calls `nil` today, and `xpcall` would
    still need its handler taken out.
- **Revisit when:** a script or a host needs `select`, `assert`, or a coroutine function to take
  more than about 500,000 arguments, or another request of a native function needs its arguments
  in place.

## ADR-0070 — Grant `package` with a `Loader` the host gives, search `./?.lua;./?/init.lua` by default, and keep two searchers

- **Status:** Accepted; ADR-0074 replaces `Options::package` with `Libraries::PACKAGE` and
  `Options::loader`, and ADR-0092 makes the default path `./?.lit;./?/init.lit`
- **Date:** 2026-12-09
- **Context:**
  - M3.17 (stdlib: `package` and `require`) builds `require` with the preload and Lua searchers
    "through the host's loader", and `package.loadlib` returning an error (ADR-0017: no Lua C
    API). The sandbox spec grants `package` "with a module loader the host supplies", and ADR-0028
    (the services a browser lacks come from the host) says that file-based `require` exists on the
    web only through a host's loader, but no document said what that loader is.
  - The switches that grant libraries come with M3.21's allowlist, as `io`'s and `os`'s do until
    then (ADR-0068: interim options that grant `io` and the rest of `os`).
  - PUC-Rio Lua 5.5.1's `package.path` comes from `LUA_PATH_5_5` or `LUA_PATH`, or else from
    `/usr/local/share/lua/5.5/?.lua;/usr/local/share/lua/5.5/?/init.lua;/usr/local/lib/lua/5.5/?.lua;/usr/local/lib/lua/5.5/?/init.lua;./?.lua;./?/init.lua`
    on Linux. Those folders hold Lua 5.5 modules, which Lunite can't run (ADR-0023: a language
    of its own), and the command-line spec says `lunite` reads no environment variable but its
    own, as it reads no `LUA_INIT` (ADR-0024).
  - On 2026-12-09 the agent asked the owner two questions, each with a recommended option.
- **Decision** (the owner chose the recommended option for both questions on 2026-12-09):
  - **A loader trait.** `lunite_stdlib::Loader`, which `lunite` re-exports, has one method,
    `open(&self, path: &[u8]) -> io::Result<Box<dyn Read>>`, which opens the file a template of
    `package.path` names, as PUC-Rio's `fopen` does. `FileAccess` implements it under its policy,
    and a path that the policy refuses fails to open, so the searcher reads it as a missing file. A
    web host implements it over sources it holds. Until M3.21, `Options::package(loader)` grants
    `package` and `require`, as `Options::file_access` grants `io`; M3.21 moves the switch into
    `Libraries`.
  - **The default path** is `./?.lua;./?/init.lua` on every target, so Lunite looks for its own
    modules only, in the current folder, or a directory policy's folder. No environment variable
    changes it, and a script or the host sets `package.path` for more.
  - The agent chose the rest the same day, as PUC-Rio's `loadlib.c` does or as the conventional
    option:
    - **Two searchers.** `package.searchers` holds the preload searcher at 0 and the Lua searcher
      at 1, the indexes counted from 0 (ADR-0023), and `require` tries them from 0 to the first
      `nil`. With no C searchers, a `module 'x' not found` message lists the preload field and the
      files of `package.path` only.
    - **`package.loadlib`** returns what PUC-Rio built without dynamic libraries returns: `nil`,
      `dynamic libraries not enabled; check your Lua installation`, and `absent`.
      `package.cpath` is the empty string, since no searcher reads it, and `package.config` is
      `/`, `;`, `?`, `!`, and `-`, a line each, on every target.
    - **Truth.** `require` takes a module as loaded when `package.loaded[name]` is neither `nil`
      nor `false`, as ADR-0026 has library functions test for "no value", so a module that
      returns `0`, `""`, or an empty table loads once.
    - **Strings only.** A searcher's message counts when it is a string, and `package.path` must
      be one, as no library function converts a number to a string (ADR-0023).
    - **Reads.** The Lua searcher reads a file as `loadfile` does, past a byte order mark and a
      first line that starts with `#`, at most the state's source length, with a work unit for
      each byte, and loads it with mode `bt`.
- **Consequences:**
  - Good: a host on any platform grants file-based modules, from a folder or from sources in its
    binary, with one trait, and a sandboxed folder's modules stay inside it.
  - Good: no module from a Lua 5.5 installation is loaded by mistake.
  - Bad: a `module 'x' not found` message lists fewer files than PUC-Rio's, so a conformance twin
    removes PUC-Rio's two C searchers and sets the same path to print the same message.
  - Bad: a second interim option for M3.21 to replace.
  - Bad, found while building it: modules that require each other with no end raise
    `C stack overflow` when 200 plain calls are nested, but PUC-Rio's parser counts its nesting
    against the same limit and reaches it first, so PUC-Rio's message names the module it was
    loading: `error loading module 'b' from file './b.lua':`, a line feed, a tab, and
    `C stack overflow`. Matching it would count the parser's depth, which has a limit of its own
    (M1.8), against the plain calls' limit.
  - Follow-up: M3.21 moves `Options::package` into `Libraries`; M3.18 adds the host's modules
    that `require` finds first, and `require` in every state; M4.4 builds `Packages`, whose loader
    trait may reuse this one.
- **Alternatives considered:**
  - `Options::package(FileAccess)` with no trait: a smaller API, but no file-based `require` on the
    web until a later task.
  - `package` reading through `io`'s policy, turned on by a flag: the smallest change, but a host
    couldn't grant `package` without `io`, which the sandbox spec keeps as separate switches.
  - PUC-Rio's default path: its messages word for word, but folders of Lua 5.5 code searched.
- **Revisit when:** a host asks for `require` to read `LUA_PATH`-style variables, for a loader
  that lists a folder, or M4.4's `Packages` needs a loader of another shape.

## ADR-0071 — Keep the host's modules in a cache of their own, and raise `module 'x' not found` as an error kind that carries its hint

- **Status:** Accepted
- **Date:** 2026-12-09
- **Context:**
  - M3.18 (lunite: modules a host adds for `require`) builds what ADR-0036 decided:
    `Lua::add_module`, `Lua::add_source_module`, and `require` in every state, which finds the
    host's modules first and raises `module 'x' not found` with a hint that names the closest
    module the host added (ADR-0029: runtime errors with a hint). ADR-0036 left two things open,
    and the documents disagreed on the first.
  - **The cache.** ADR-0036 says that without `package`, scripts can't read or replace the cache of
    loaded modules "because `package.loaded` doesn't exist", which implies that the cache is the
    registry's `_LOADED`, the table `package.loaded` is when `package` is granted. But `_LOADED`
    also holds each library a state opens, so `require("string")` would find the string library,
    while the sandbox spec says `require` finds only the modules the host added.
    [`specs/package.md`](specs/package.md#names-in-require) (ADR-0038, proposed: packages and
    modules) says `package.loaded` holds only what `package`'s own searchers load, and that a
    package's modules load into a cache that no script can reach.
  - **The hint.** A library function raises its error as a string value, as PUC-Rio's
    `luaL_error` does, which has no room for a hint, and the VM works out hints only for errors
    that instructions raise (ADR-0056: the hint is gathered when the error leaves the script).
  - The stored collection logs of the conformance scripts count every byte a state allocates, so a
    design that makes every state bigger changes all 21 logs.
  - On 2026-12-09 the agent asked the owner two questions, each with a recommended option.
- **Decision** (the owner chose the recommended option for both questions on 2026-12-09):
  - **A cache of their own.** The host's modules load into a table in the registry that no script
    reaches, with or without `package`. `require` looks there first, and only then, in a state with
    `package`, in `package.loaded` and through `package.searchers`. Without `package`, `require`
    finds the host's modules alone, so `require("string")` isn't found. With it, `package.loaded`
    holds only what `package`'s searchers load, and a script can't replace or unload a host's
    module.
  - **An error kind that carries the hint.** `lunite_vm::Error::ModuleNotFound` holds the name
    and, in a state with `package`, what its searchers said. When no protected call, coroutine, or
    finalizer of the script can catch the error, so that only the host sees it, `require` raises
    this kind inside `Error::Runtime`, with its caller's chunk and line and the hint "did you mean
    `game`?" for the closest module the host added. Otherwise it raises the message as a string
    value, as before. Either way a script sees the same message, and a host can match the kind with
    `RuntimeError::kind`.
  - The agent chose the rest the same day:
    - **Every state has `require`.** `lunite_stdlib::open_require` puts it in a state without
      `package`, and `open_package` puts in the one that reads `package` too.
    - **One table in the registry, `_HOST_MODULES`, made by the first module the host adds,** so a
      state without host modules holds no more bytes than before and the logs stay as they are. It
      maps each name to its module once the module has loaded, or to a userdata that holds the
      source of a source module that hasn't. The source's bytes stay outside the heap's count
      until `require` reads them, as a file's bytes do, and one table gives `require` one lookup
      and the hint one set of names. `add_module(name, value)` stores the value at once, `true` for
      `nil`, as `require` stores `true` for a loader that returns `nil`; `false` stays `false`, and
      counts as loaded. `add_source_module(name, source)` stores the source in its place. Either
      replaces what the name held, loaded or not, from the next `require` on. `require` replaces a
      source with the module it gives, or with `true` for `nil`; unlike PUC-Rio's `require`, it
      doesn't read the cache again after the module runs, since no script reaches the cache.
    - **A source module loads as a file does:** read past a byte order mark and a first line that
      starts with `#`, at most the state's source length, with a work unit for each byte, and named
      `=name`, so messages show `game.rules:3:`. Its chunk gets the name and `:host:` as `...`, as a
      preload loader gets `:preload:`, and `require` returns the module and `:host:` when it loads
      it, and the module alone after that, as PUC-Rio's `require` returns a module it has loaded.
      A syntax error raises `error loading module 'game' from the host:`, a line feed, a tab, and
      the message.
    - **The hint's rule** is ADR-0056's rule for "did you mean", over the names of the host's
      modules, loaded or not, without the condition that a candidate be a name a script can write,
      since a module's name may hold dots.
- **Consequences:**
  - Good: a host's module is the same in every state, whatever a script does to `package.loaded`,
    as M4.4's packages will be.
  - Good: a host tells a missing module from other errors by its kind, and a learner gets a hint
    for a misspelled module.
  - Good: a state without host modules holds no more bytes than before, so no stored collection
    log changes.
  - Bad: `require("string")` works only with `package`, unlike PUC-Rio's, where every library is a
    module in `package.loaded`.
  - Bad: one error has two forms, by whether the script can catch it, though both have the same
    message. A host's message, and a `__close` handler's argument, show a byte of the name that
    isn't valid UTF-8 as U+FFFD, as the messages of other runtime error kinds do.
  - Follow-up: M3.19's `debug.getregistry` shows `_HOST_MODULES`; M3.21's `Libraries::SAFE` keeps
    `require` on; M4.4 looks for the packages' modules after the host's.
- **Alternatives considered:**
  - The registry's `_LOADED` as the one cache, as in PUC-Rio: `require("string")` in every state,
    but a script with `package` could replace a host's module, and the sandbox and package specs
    would change.
  - A way for any native function to raise an error value with a hint: more general, but every
    place the VM handles an error value would have to carry the hint.
  - The `lunite` crate adding the hint to any error whose message reads
    `module '...' not found`: no VM change, but a script's own `error` with that text would get one.
- **Revisit when:** a host asks to read or clear its modules' cache, or scripts need
  `require("string")` without `package`.

## ADR-0072 — Build `debug` on a list of native calls in progress, run hooks as plain calls, grant `debug` with `Options::debug`, and show the host as the main thread's last level

- **Status:** Accepted; ADR-0074 replaces `Options::debug` with `Libraries::DEBUG`
- **Date:** 2026-12-10
- **Context:**
  - M3.19 (stdlib: the `debug` library) builds §6.10 of the Lua 5.5 manual on Lunite's frames,
    with locals and upvalues numbered from 0 (ADR-0024: what Python's operators and 0-based indexes
    leave open) and `debug.upvalueid` returning an integer (ADR-0019: object IDs, never memory
    addresses).
  - `debug.getinfo`, `debug.traceback`, `debug.getlocal`, and `debug.setlocal` work on a stack's
    levels, and PUC-Rio Lua 5.5.1 keeps a `CallInfo` for every call, a C function's included. The VM
    keeps frames only for Lua functions (ADR-0051: protected calls as frames of the one loop): a
    native function runs inside the call of the instruction that called it, so no list says which
    native functions are in progress, and the frame of the Lua function that called the running
    one lives in the interpreter's loop, not in the list of suspended frames.
  - `debug.sethook` and `debug.gethook` need the VM to call a hook on each call, each return, each
    new line, and every n instructions, which [`specs/vm.md`](specs/vm.md#debug-hooks) describes and
    M16.1's debugger builds on. They reach the bytecode, compiler, VM, stdlib, `lunite`, and cli
    crates, more than the task names.
  - The sandbox spec keeps `debug` off by default, because it reads and changes any local and
    upvalue. M3.21 builds the allowlist of libraries, and until then each library a host grants
    has an option of its own (ADR-0068, ADR-0070).
  - PUC-Rio's `lua` runs a script's main chunk inside its C function `pmain`, so a traceback of the
    main thread ends with `[C]: in ?`, and `debug.getinfo` finds one C level past the main chunk. A
    C host that calls `lua_pcall` from `main` gets no such level.
  - On 2026-12-10 the agent asked the owner three questions, each with a recommended option.
- **Decision** (the owner chose the recommended option for all three on 2026-12-10):
  - **All of §6.10 in M3.19, hooks included.** A hook runs as a plain call of its function, as
    PUC-Rio's `hookf` calls it with `lua_call`, so a hook can't yield, and no hook runs inside a
    hook in the same thread.
  - **`Options::debug()`** grants `debug` until M3.21 moves the switch into `Libraries`.
    `lunite run` and the conformance runner grant it, as `lua` has it.
  - **The host is the main thread's last level.** Below the first function the host called, the
    main thread has one level for the host, a native one with no function, which a traceback shows
    as `[C]: in ?`, as `lua`'s `pmain`. A coroutine has none.
  - The agent chose the rest the same day:
    - **A list of native calls in progress.** Each thread keeps the stack slot and the function of
      each native function whose call is in progress, from the moment the call starts until its
      results are placed: while the native function runs, while a protected call, a resume, a
      yield, or a close it asked for runs, and, after it returns an error, until a protected call
      handles the error or the error leaves the loop. So a message handler's traceback shows
      `[C]: in global 'error'` above the function that called `error`, and a coroutine that an
      error ended shows where it was, as in PUC-Rio. A stack's levels are its Lua functions' frames
      and these entries, in the order of their slots. The frame a finalizer interrupts waits in the
      list of suspended frames while the finalizer runs, so a finalizer's traceback goes on below it
      too.
    - **Hooks belong to a thread,** as PUC-Rio's do: `debug.sethook` sets the running thread's, or
      the given one's. A coroutine gets the mask and the count of the thread that made it, but no
      function, so its hook calls nothing and `debug.gethook` on it returns `nil`, the mask, and the
      count, as PUC-Rio's does with a coroutine that its table of hooks has no entry for. The VM
      keeps the hook function in the thread, where PUC-Rio keeps it in the registry's `_HOOKKEY`,
      so `debug.getregistry()` holds no `_HOOKKEY`: an intended difference.
    - **The count hook counts Lunite's instructions,** which differ from PUC-Rio's where Lunite
      adds an instruction, such as `UNASSIGN` and `CHECKASSIGNED` for function-wide locals or
      `LOADSELF` for a function that calls itself, so a count can differ where the code does.
    - **A local's number counts the active locals from 0,** in the order the debug information
      lists them, as PUC-Rio's `luaF_getlocalname` does, and names the local's own register, which
      for a function that keeps its running closure in a register of its own isn't the number. Past
      the active locals, the numbers name the registers above the last one a local holds, as
      `(temporary)`, and a native function's arguments and the values it pushed, as
      `(C temporary)`. A function-wide local that no assignment has reached reads as `nil`.
    - **`ftransfer` counts from 0,** as the numbers of locals do, so `debug.getlocal(2, ftransfer)`
      in a hook reads the first value transferred.
    - **User values count from 0** too, as `Heap::user_value` counts them (M3.2), so
      `debug.getuservalue` and `debug.setuservalue` take user value 0 when they're given no number,
      where PUC-Rio takes 1.
    - **A local function that calls itself is named as an upvalue.** Its body loads its running
      closure with `LOADSELF`, where PUC-Rio's reads an upvalue, so the compiler records the
      function's name in a new field of the bytecode's `DebugInfo`, `running_name`, and the VM
      names the closure `upvalue 'f'` in `debug.getinfo`, tracebacks, and error messages, as
      PUC-Rio does. Error messages named no variable for it before.
    - **`debug.upvalueid`** returns the object ID of the cell that holds a Lua function's upvalue,
      and for a native function's upvalue an ID of its own, from the same counter, never reused.
    - **`debug.traceback` converts no number to a string,** as no argument converts between strings
      and numbers (ADR-0023): a number as the message is returned untouched, as any other value
      that isn't a string is, where PUC-Rio's `lua_tostring` turns `12` into `"12"`.
    - **`linedefined` and `lastlinedefined`** come from two new fields of the bytecode's
      `DebugInfo`, which the compiler sets as PUC-Rio's parser does: the line of `function` and the
      line of its `end`, and 0 for the main chunk.
    - **`debug.debug`** reads its lines from the input source that `io.stdin` reads and writes its
      prompt and errors to the error sink that `io.stderr` writes to (ADR-0068), each line at most
      249 bytes, as `fgets` with PUC-Rio's buffer of 250 reads it.
- **Consequences:**
  - Good: tracebacks and `debug.getinfo` give `lua`'s output for the conformance script, levels of
    native functions and of the host included, and a message handler's traceback shows the native
    function that raised the error.
  - Good: hooks exist for M16.1's debugger, per thread, and never nest in one thread.
  - Good: an error in a local function that calls itself names the function as PUC-Rio's does.
  - Bad: each native function's call pushes and pops an entry of its thread's list, and each
    thread's object grows by the list and the hook's state, from 304 bytes to 392, and each
    prototype's by its two lines and its running closure's name, from 232 bytes to 256, so every
    stored collection log changes.
  - Bad: a hook can't yield, where PUC-Rio's C hooks can, and no host sets a hook of its own until
    M16.1.
  - Bad: the intended differences above: no `_HOOKKEY`, a number as `traceback`'s message, and
    counts of instructions where Lunite's code differs.
  - Follow-up: M3.21 moves `Options::debug` into `Libraries`; M3.20's chunk format carries the two
    new line fields; M17.7 runs a function with hooks interpreted; M16.1 builds its debugger on the
    hooks.
- **Alternatives considered:**
  - Hooks in a task of their own: a smaller change now, but §6.10 would stay incomplete.
  - `debug` in every state until M3.21: no new option, against the sandbox spec.
  - Tracebacks that end at the function the host called: true to a C host's `lua_pcall`, but no
    script's traceback would match `lua`'s.
  - Levels found from the records the VM keeps already, the protected calls and the resumes,
    without a list of native calls: no cost on a native's call, but a plain call's native function,
    a native function that a protected call called, and one that raised the error a handler handles
    leave no record.
  - The hook function in the registry's `_HOOKKEY`, as PUC-Rio keeps it: true to `getregistry`,
    but the VM would look up a table of the standard library's on each event.
- **Revisit when:** a host asks to set a hook in Rust, or a script needs a hook that yields.

## ADR-0073 — Grant precompiled chunks with `Options::binary_chunks`, read a host's chunk as text unless it asks, strip what PUC-Rio strips, share a chunk's name, and verify every chunk as it is read

- **Status:** Accepted; ADR-0074 replaces `Options::binary_chunks` with `Libraries::BINARY_CHUNKS`,
  and ADR-0112 counts a chunk's name once, not once in each prototype
- **Date:** 2026-12-10
- **Context:**
  - M3.20 (bytecode: precompiled chunks and the verifier) builds the chunk format of
    [`specs/bytecode.md`](specs/bytecode.md#chunk-format), `string.dump`, binary `load`, the
    verifier, and the `chunk` fuzz target. ADR-0010 (Lunite's own register bytecode, with every
    precompiled chunk verified) and ADR-0014 (the VM is the sandbox) keep precompiled chunks off
    unless the host turns them on, and M3.21, which builds the allowlist of libraries, depends on
    this task, so a host needs a switch before the allowlist exists.
  - The task reaches the bytecode, VM, standard library, `lunite`, cli, compiler, and fuzz
    crates, because the `Do` line names `string.dump`, binary `load`, and a fuzz target.
  - `DebugInfo::source` held each prototype's copy of the chunk's name as a `Box<[u8]>`. A chunk
    that writes the name once would make its reader copy the name into every prototype, and
    `load` names a string chunk after its whole text when it is given no name, so a chunk of many
    small functions could ask the reader for far more memory than its own length, against
    invariant 4 of the bytecode spec: reading a chunk never allocates more than a fixed multiple of
    its length.
  - PUC-Rio Lua 5.5.1's `string.dump(f, true)` drops the source's name, the lines, the locals, and
    the upvalues' names, and keeps `linedefined` and `lastlinedefined`, so an error in a stripped
    function reads `?:-1: message`. The VM wrote a missing line as `?`, as in `stdin:?:`.
  - The bytecode spec's tests check invariant 4 with a counting allocator, which in Rust is an
    `unsafe impl` of `GlobalAlloc`; the workspace forbids `unsafe` outside the JIT's modules
    (ADR-0013).
  - On 2026-12-10 the agent asked the owner four questions, each with a recommended option.
- **Decision** (the owner chose the recommended option for all four on 2026-12-10):
  - **`Options::binary_chunks()`** grants precompiled chunks to a state's scripts until M3.21 moves
    the switch into `Libraries`: `load`, `loadfile`, and `dofile` with a mode that allows `b`, a
    binary module file that `require`'s Lua searcher finds, and `string.dump`, which a state
    without the switch doesn't have. Without it, `load` keeps giving
    `attempt to load a binary chunk (mode is 't')`, its mode without `b` (ADR-0054). `lunite run`
    and the conformance runner grant it, as `lua` has it.
  - **A host's chunk is text unless the host asks.** `Chunk::mode` takes a `ChunkMode`: `Text`, the
    default, `Binary`, or `TextOrBinary`. A host that asks for a binary chunk gets one whatever
    `Options::binary_chunks` says, because the host asked for it by name, and a host that passes
    untrusted bytes as text never loads a binary chunk by accident.
  - **A stripped chunk drops what PUC-Rio's drops:** the chunk's name, which reads as `=?`, the
    lines, the spans, the locals, the upvalues' names, and the name of the running closure; it
    keeps `line_defined` and `last_line_defined`. The VM writes a line it doesn't know as `-1`, as
    PUC-Rio does, so an error in a stripped function reads `?:-1: message`, and the test in
    `crates/vm/src/error.rs` that expected `stdin:?:` expects `stdin:-1:`.
  - **A chunk's name is shared.** `DebugInfo::source` becomes an `Arc<[u8]>`, so a chunk writes the
    name once, its reader shares it with each prototype that has it, and `Vm::load_text` shares one
    copy among a chunk's prototypes instead of copying it into each. The memory charges stay as
    they are, one byte for each byte of the name in each prototype, so no collection log changes.
  - The agent chose the rest the same day:
    - **The format.** After `\x1bLunite` and the format version, 1, each prototype is written
      depth first: whether its name is its parent's or its own, then its lines, parameters, flags,
      frame, code, constants, upvalues, debug information, and hints, and last its children. Each
      count and length is an unsigned LEB128 number (seven bits a byte, lowest first), each word of
      code and each number constant 4 or 8 bytes, little-endian, and the lines and spans are
      differences from the one before, so a chunk carries its spans in about two bytes each. The
      bytecode spec gives every field.
    - **The reader counts what it allocates.** It counts each buffer it asks for, by its length
      and its elements' size, against 64 bytes for each byte of the chunk and against the memory the
      caller gives it, which the VM sets to what the memory limit leaves. A chunk whose counts would
      pass 64 bytes per byte is truncated, since a chunk whose counts are true needs at most 24
      bytes per byte; one that would pass the memory given is over budget, which the VM reports as
      the memory limit's error after a loop collection. The fuzz target and the tests check the
      bound through this count, as M3.4 checks the parser's memory, in place of a counting
      allocator.
    - **Prototypes nest at most 200 levels** in a chunk, as many as PUC-Rio's C calls, more than
      the 197 that `load` parses.
    - **`read_chunk` verifies what it reads,** so no caller runs an unverified chunk. The verifier
      checks the spec's rules and the ones the compiler already keeps, which `check` in
      `crates/compiler/tests/generate.rs` and the `compiler` fuzz target checked: a string where an
      instruction names a field or a variable, a `JMP` after each test, each loop's instructions
      jumping to each other, no skip past the end, each child's upvalues from its parent, a frame
      that holds the parameters, and debug information whose locals, spans, and hints lie inside
      the code and the frame. The lines, the spans, and the upvalues' names are each empty, in a
      stripped chunk, or one per word or upvalue.
    - **Errors read as PUC-Rio's do:** `name: bad binary format (why)`, where the name is the
      chunk's name past its `@` or `=`, or `binary string` for a name that starts with the byte 27,
      and `why` is `not a binary chunk`, `version mismatch`, `truncated chunk`, or, for what is
      Lunite's own, the byte and what is wrong there, or the function, the instruction, and the
      rule the verifier found broken. `string.dump` of a native function raises
      `unable to dump given function`, and counts a work unit for each byte it writes.
- **Consequences:**
  - Good: a host can ship compiled scripts, a hostile chunk is refused before any of it runs, and
    reading one takes at most 64 bytes of memory per byte, within the state's memory limit.
  - Good: a long chunk name is stored once per chunk in memory and in a dump.
  - Good: a stripped function's errors and `debug.getinfo` read as PUC-Rio's.
  - Bad: `DebugInfo::source` changes type, a change to `lunite-bytecode`'s public API, which
    version 0.1.x doesn't count as a break (ADR-0052), and `Prototype` stays `Send` and `Sync`
    only because the name is in an `Arc`, not an `Rc`.
  - Bad: the verifier repeats checks that the compiler's tests and the `compiler` fuzz target also
    make, until a later change has them call the verifier alone.
  - Bad: the conformance runner grants binary chunks, so its states hold `string.dump`, and every
    stored collection log in `tests/conformance/logs/` starts 108 bytes higher. Six collections
    run 1 to 10 instructions later, because a collection runs once the bytes allocated since the
    last one pass `pause` percent of the bytes in use, which are 108 more.
  - Bad: the verifier checks the code's structure, not what a register holds when the code runs,
    which only the compiler guarantees. The `chunk` fuzz target found a verified chunk whose
    `APPEND` adds to a register that holds a string, at run 43,049 from seed 0. The VM checks those
    rules as it runs, as it did before, and refuses such code with `InvalidCode`, which ends the
    host's call and which no protected call catches (ADR-0051), so the `chunk` target fails only a
    stale handle, a panic, a crash, or a hang, as the owner chose to keep on 2026-12-11. The other
    rules of this kind are that `TUPLE` reads a list, `SETLIST` a table, and `FORMAT` a string spec,
    that a numeric loop's registers keep what its `FORPREP` put there, and that no `TAILCALL` leaves
    a `<close>` variable open.
  - Follow-up: M3.21 moves `Options::binary_chunks` into `Libraries`; M8.2's hints and M8.5's
    arity checks add their fields to the format, under a new format version; M17's JIT relies on
    the verifier's rules (ADR-0013), so it must check what a register holds where the VM does.
- **Alternatives considered:**
  - Scripts without binary chunks until M3.21: no interim option, but the task's `string.dump` and
    binary `load` would move to M3.21.
  - One switch for the host's chunks and the scripts', with text or binary by default, as
    `luaL_loadbuffer` reads: closer to PUC-Rio, but a host that passes a script's bytes would load
    a binary chunk once the switch is on.
  - Keeping the lines in a stripped chunk: errors keep their lines, but a stripped chunk would be
    larger than PUC-Rio's and its errors unlike PUC-Rio's.
  - Each prototype writing the name in full: no API change, but a chunk grows by the name for each
    function.
  - A counting allocator: it would count every allocation, but needs `unsafe`.
  - Reading children one at a time into a growing list, with no limit of 64 bytes per byte: fewer
    checks, but a chunk's counts could still ask for memory ahead of the bytes that justify it.
- **Revisit when:** a host needs to load a chunk written by another version of the format, or the
  JIT needs a fact about the code that the verifier doesn't check.

## ADR-0074 — Grant libraries with a set of flags, keep one file access policy and a loader beside it, and let every library be off

- **Status:** Accepted; ADR-0075 lets `Options::trusted()` reach every file
- **Date:** 2026-12-11
- **Context:**
  - M3.21 (lunite: the library allowlist) builds the library selection of
    [`specs/sandbox.md`](specs/sandbox.md#libraries), with `Libraries::SAFE`, the libraries on by
    default, and `Libraries::ALL`, every library, which `lunite run` uses. ADR-0014 (the VM is
    the sandbox) has a host pick each state's libraries from an allowlist, and no document said
    what type `Libraries` is.
  - Five interim options grant the libraries that are off by default: `Options::file_access` and
    `Options::os` (ADR-0068), `Options::package` (ADR-0070), `Options::debug` (ADR-0072), and
    `Options::binary_chunks` (ADR-0073). Each record says M3.21 moves its switch into `Libraries`,
    and ADR-0068 says it keeps `FileAccess`.
  - `io` needs a file access policy, and `package` a `Loader`, which a host gives as an
    `Rc<dyn Loader>`. The conformance runner gives them different folders: `io` reads and writes
    an empty folder of its own, and `package` reads the script's folder.
  - PUC-Rio Lua 5.5.1's `luaL_openselectedlibs(L, load, preload)` picks libraries with a bit mask,
    one bit for each library, base included, so a C host can open any set of them.
  - On 2026-12-11 the agent asked the owner two questions, each with a recommended option.
- **Decision** (the owner chose the recommended option for both questions on 2026-12-11):
  - **A set of flags.** `lunite::Libraries` is a set of flags that `|` combines and `-` takes
    apart, with a constant for each library and three sets: `Libraries::NONE`, `SAFE`, and `ALL`.
    Each is a constant, so a host can name its own set in a `const`. `Options::libraries` sets a
    state's, `SAFE` by default.
  - **The policy and the loader stay apart.** `Options::file_access(FileAccess)` sets the files
    that every function that names one reaches, `NoFiles` by default: `io`, `dofile`, `loadfile`,
    `os.remove`, `os.rename`, `os.tmpname`, `os.execute`, and `package`'s loader unless the host
    gives another. `Options::loader(loader)` gives `package` a loader of its own. Granting `IO` or
    `PACKAGE` and choosing what it reaches are two settings, so `Libraries::ALL` alone reaches no
    file.
  - **Every library can be off.** The libraries on by default each have a flag too, so a host can
    make a state with `math` alone, as `luaL_openselectedlibs` allows. `require` stays in every
    state, as ADR-0036 (modules a host adds for `require`) and ADR-0071 (the host's modules in a
    cache of their own) have it: `PACKAGE` grants `package` and `require`'s searchers, and without
    it `require` finds the host's modules alone.
  - The agent chose the rest the same day:
    - **The flags**, in the sandbox spec's order: `BASE`, the base library without `dofile` and
      `loadfile`; `STRING`; `TABLE`; `LIST`; `TUPLE`; `SET`; `MATH`; `UTF8`; `COROUTINE`;
      `OS_TIME`, `os.clock`, `os.date`, `os.difftime`, and `os.time`; `OS_SYSTEM`, the rest of
      `os`: `os.execute`, `os.exit`, `os.getenv`, `os.remove`, `os.rename`, `os.setlocale`, and
      `os.tmpname`; `IO`, the `io` library, `dofile`, and `loadfile`; `PACKAGE`; `DEBUG`; and
      `BINARY_CHUNKS`. `SAFE` holds `BASE` to `OS_TIME`, and `ALL` all 15. No two flags grant the
      same function, so the set a host names is the set it gets; a state has the `os` table when
      either `os` flag is granted, and `string.dump` when `STRING` and `BINARY_CHUNKS` are.
    - **`lunite_stdlib::Os` gains `System`**, the rest of `os` without its time functions, so
      `open_os` opens what each pair of `os` flags grants. `lunite` no longer re-exports `Os`,
      since a host names the flags instead.
    - **The interim options go.** `Options` loses `os`, `package`, `debug`, and `binary_chunks`,
      `Options::file_access` takes a `FileAccess` where it took an `Option<FileAccess>`, and
      `Chunk::mode` stays the host's own (ADR-0073). Version 0.1.x doesn't count these as breaks
      (ADR-0052).
    - **The libraries open in the order they did:** base, `string`, `table`, `list`, `tuple`,
      `set`, `math`, `utf8`, `coroutine`, `os`, `io`, `package` or `require` alone, and `debug`, so
      a state that `lunite run` or the conformance runner makes holds the same objects as
      before.
- **Consequences:**
  - Good: a host names a state's libraries in one value, such as `Libraries::SAFE | Libraries::IO`,
    and reads the sets in one place.
  - Good: one policy governs every function that names a file, so no flag reaches a file the
    policy refuses.
  - Good: the conformance runner's states open the same objects in the same order, so no stored
    collection log changes.
  - Bad: a host that grants `IO` and forgets the policy gets `no file access` for every file.
  - Bad: a state without `BASE` has no `print` or `pcall`, and one without `STRING` has strings
    without methods; the host chooses that.
  - Bad: `Options` changes for every host that used an interim option.
  - Follow-up: M3.23's `lunite run --sandbox` gives `Libraries::SAFE`; M3.22's
    `Options::trusted()` grants `Libraries::ALL` and decides which files it reaches; M4.4's
    package tests run in a `SAFE` state.
- **Alternatives considered:**
  - A struct with a field for each library, `io` holding an `Option<FileAccess>` and `package` an
    `Option<Rc<dyn Loader>>`: a library and what it reaches in one value, but the loader's `Rc`
    keeps `ALL` from being a constant, so the spec's `Libraries::ALL` would become a function. The
    owner chose the flags.
  - `SAFE` as the floor, with switches only for the libraries off by default: a smaller type, but
    no host could drop `coroutine` or the time functions. The owner chose a flag for each.
  - One `OS` flag for the whole library beside `OS_TIME`: a familiar name, but `ALL - OS_TIME`
    would keep the time functions.
  - `Libraries` in `lunite-stdlib`, beside `open_os`: the fuzz targets could use it, but they
    open each library themselves, and hosts reach it through `lunite`.
- **Revisit when:** a host needs two policies for two libraries, such as `io` in one folder and
  `os.remove` in another, or a library is split into parts a host grants apart.

## ADR-0075 — Let `Options::trusted()` reach every file, start every heap at the finite defaults, and name a limit's setting in its error

- **Status:** Accepted; ADR-0099 makes `lunite run` use `Options::trusted()` only when a flag asks
- **Date:** 2026-12-11
- **Context:**
  - ADR-0030 (finite limits by default) gives `Options::default()` 256 MB of memory, 1,000,000,000
    instructions for each call from the host, and 16 MB of source for one chunk. It adds
    `Options::trusted()`, which grants every library and sets no limits, and `Limits::none()`, and
    has each limit error name the setting that raises it. M3.22 (lunite: finite limits by
    default) builds it.
  - ADR-0074 (libraries granted with a set of flags, beside one file access policy and a loader)
    made granting `IO`, `OS_SYSTEM`, and `PACKAGE` and choosing the files they reach two settings,
    so `Libraries::ALL` alone reaches no file, and left M3.22 to decide which files
    `Options::trusted()` reaches. `lunite run` grants `Libraries::ALL` with
    `FileAccess::Unrestricted`, as PUC-Rio Lua 5.5.1's `lua` reaches every file.
  - `lunite::Limits` is `lunite_vm::Limits`, re-exported. Its `Limits::default()` set no
    memory or instruction limit, and a new heap started with the same limits, so every helper in
    the VM's and the standard library's tests that resets a state's limits calls
    `Limits::default()`.
  - On the development machine, with other builds running, a test build ran about 2.7 million
    instructions a second and a release build about 35 million, so `while true do end` alone takes
    about 6 minutes to reach 1,000,000,000 instructions under `cargo test`. `string.rep` of a
    64 KB piece counts a work unit for each byte it makes, and took 973 million units in 0.7 s in
    a test build.
  - On 2026-12-11 the agent asked the owner which file access policy `Options::trusted()` sets,
    `FileAccess::Unrestricted` or `FileAccess::NoFiles`, and recommended the first.
- **Decision** (the owner chose `FileAccess::Unrestricted` on 2026-12-11):
  - **A trusted state reaches every file.** `Options::trusted()` is `Options::default()` with
    `Libraries::ALL`, `Limits::none()`, and `FileAccess::Unrestricted`: every library, no memory or
    instruction limit, sources up to the 4,294,967,294 bytes `lunite-syntax` reads, and every
    file, command, and temporary file the process may reach, as `lua` has them. A host that only
    wants the limits off sets `Limits::none()` and keeps `NoFiles`. `lunite run` uses
    `Options::trusted()`.
  - The agent chose the rest the same day:
    - **`Limits::default()` holds the finite defaults**: 268,435,456 bytes of memory,
      1,000,000,000 instructions and work units for each call from the host, and sources of
      16,777,216 bytes. A new heap starts from them, so a `lunite_vm::Vm` is bounded as a `Lua`
      is, and `Options::default()` holds them because its `limits` field is a `Limits::default()`.
      `Limits::none()` holds no memory or instruction limit, and `lunite_syntax::MAX_SOURCE_LEN`
      as its source length, the one `lunite_syntax::Limits::trusted()` has.
    - **A limit's error names its setting** after its message, as the builder method of `Limits`
      that raises it: `memory limit of 268435456 bytes reached (Limits::memory)`,
      `instruction limit of 1000000000 reached in one call (Limits::instructions)`, and for a source
      past the source length, the lexer's message and `(Limits::source_len)`, as in
      `source of 16777217 bytes is longer than the limit of 16777216 bytes (Limits::source_len)`.
      The nesting depth has no setting, so its `C stack overflow` names none.
    - **Tests that need no limit say so.** The conformance runner, the tests of `not enough memory`,
      and the test helpers that reset a state to no limits set `Limits::none()`, since PUC-Rio's
      `lua` has no limits, and a script gets `not enough memory` only without a memory limit.
    - **The test of invariant 9 of the sandbox spec** (a default state stops an endless loop and an
      endlessly growing table) takes most of the instruction budget with `string.rep` before
      `while true do end`, so that the loop reaches the default limit in a fraction of a second.
- **Consequences:**
  - Good: a host that sets nothing gets a bounded state, through `lunite` or `lunite-vm`, and
    a limit's error tells it which setting to raise.
  - Good: a host that runs only its own scripts makes its state with one call, and its scripts get
    what `lua` gives them.
  - Bad: a host that reaches for `Options::trusted()` only to lift the limits also gives its scripts
    every file and the shell, through `os.execute` and `io.popen`. The docs of `Options::trusted()`
    say so, and point to `Limits::none()`.
  - Bad: the messages name a Rust method. A script sees the source length's, through the `nil` and
    message that `load` returns, though the memory and instruction limits' errors reach only the
    host, since no protected call catches them.
  - Bad: the VM's and the standard library's test helpers change from `Limits::default()` to
    `Limits::none()` wherever they mean no limit.
  - Follow-up: M3.23's `lunite run --sandbox` uses the defaults with the standard streams, as
    ADR-0030 has it; M6.8's benchmarks check that no benchmark script reaches a default limit.
- **Alternatives considered:**
  - `FileAccess::NoFiles` in `Options::trusted()`: keeps ADR-0074's two settings, but a host that
    trusts its scripts gets `no file access` for every file until it sets a policy too. The owner
    chose `Unrestricted`.
  - A new heap with no limits, and only `Options::default()` finite: the VM's test helpers would
    keep `Limits::default()`, but a heap would start from limits that `Limits::default()` doesn't
    hold, and a host of `lunite-vm` alone would run unbounded.
  - The setting in a field of `lunite::Limit` instead of the text: a host's code could read it,
    but `Limit` already names the limit, and the text is what a person reads in a log.
  - `while true do end` alone in the test of invariant 9: the plainest script, but about 6 minutes
    of a test build's time.
- **Revisit when:** a host reports that `Options::trusted()` gave its scripts files it meant to
  withhold, or a script matches on the message of a source that is too long.

## ADR-0076 — Report the web harness's results through repeated calls of `main`, and leave the scripts that open files out of the web run

- **Status:** Accepted; ADR-0107 raises the `interpreter` target's limit, which a saved input runs
  under, to 40,000 instructions, and ADR-0108 adds the website's front page to the web run
- **Date:** 2026-12-13
- **Context:**
  - ADR-0028 (the targets, host services, math, and tests of the six platforms) has a harness of
    Lunite's own run the conformance and extension scripts, the saved fuzz inputs, and the
    stored collection logs in a browser, through `lunite`'s API, since Rust's test harness
    can't run there. M3.25 (test runners for Android, iOS, and the web) builds it, with its test
    module in `lunite-webtest`.
  - Every crate forbids `unsafe` (ADR-0013, still proposed, would allow it only in the JIT). A
    WebAssembly module usually hands data to its page through a function it exports with
    `#[unsafe(no_mangle)]`, or one it imports through an `unsafe extern` block, and on Rust 1.100.0
    `forbid(unsafe_code)` rejects both, even an import declared `safe fn`.
  - A binary built for `wasm32-unknown-unknown` exports its memory and
    `main(argc, argv) -> i32`, and imports nothing. A page may call `main` more than once: in
    Chrome 159 on 2026-12-13, five calls of a test module's `main` returned 0, 1, 2, 3, and 4 from
    a counter in a thread-local, so the module's state lasts from one call to the next.
  - `tests/conformance/io.lua`, `tests/conformance/os.lua`, and `tests/extensions/files.lua` open,
    write, rename, and remove files through `io` and `os`, under `FileAccess`, whose files are the
    operating system's. A browser has none. `require.lua` and `package.lua` read their modules
    through a `Loader`, which the module can give from files built into it.
  - On `wasm32-unknown-unknown` a state has no clock unless its host gives one, and then `os` has
    no `time`, `clock`, or `date` (ADR-0028). The first web run, in Chrome 159 on 2026-12-13, gave
    every conformance script's collection log 217 fewer counted bytes, and later instruction
    numbers, than the stored log, which the conformance runner made natively, with a clock.
  - On 2026-12-13 the agent asked the owner how the module should hand its results to the page,
    and what the web run should do with the three scripts that open files.
- **Decision** (the owner chose the first option of each on 2026-12-13):
  - **The module reports through `main`.** The binary of `lunite-webtest`, built for
    `wasm32-unknown-unknown`, exports only `main`. Each call returns the next byte of its report
    as the exit status, and 0 after the report's end, a byte the report never holds. The page,
    `xtask/webtest/page.html`, calls `main` until it returns 0, and posts each line to the server
    as it completes. The report is a line `run <path>` before each case, then `pass <path>`,
    `fail <path>: <why>`, or `skip <path>: <why>`, with each line feed, backslash, and other
    control character in `<why>` escaped, so each line stays one line.
  - **The web run leaves out the three scripts that open files.** It reports each as
    `skip <path>: it opens files, and a browser has no file system`. They still run natively, on
    Android, and on iOS.
  - The agent chose the rest the same day:
    - **Every state of the harness has a fixed clock**, at the start of 1970 with no processor
      time, so `os` holds the same functions as on the other targets, and every stored collection
      log matched in Chrome 159.
    - **The module holds the files it reads.** Its build script builds in `tests/conformance/`,
      with each twin's recorded `.out` file but not the twin, `tests/extensions/`, and
      `fuzz/regressions/`. Each script runs twice, as the conformance runner runs it, from a state
      with the hash seed 0, no limits, every library, and a `Loader` over the files of its folder.
    - **A saved fuzz input passes when it doesn't trap the module.** It runs under the limits of
      the fuzzer's `interpreter` target, 1 MB of memory and 10,000 instructions, and an input of
      the `chunk` target loads as a precompiled chunk. The inputs of the fuzzer's two fixtures,
      which fail on purpose, are reported as skipped.
    - **The runner** serves the page and the module from 127.0.0.1, on a port the system picks,
      and opens the page in a headless browser with a new profile in `target/webtest/profile`.
      The run fails when a case fails, when the module traps, when the browser exits before the
      page posts the end, and when the browser sends nothing for 60 s.
- **Consequences:**
  - Good: the module needs no `unsafe` and imports nothing, and the page is its only JavaScript.
  - Good: in the browser, every other conformance and extension script prints its recorded output,
    every stored collection log matches, and every saved fuzz input runs, as on the other targets.
  - Bad: the page calls `main` once for each byte of the report, 2,937 calls for the 39 cases of
    2026-12-13, a small part of a run that took about 3 s in Chrome 159.
  - Bad: the web doesn't test the functions of `io` and `os` that reach files, so the invariant
    that every conformance script prints its recorded output holds there for all but `io.lua` and
    `os.lua`.
  - Follow-up: M3.26 runs `cargo xtask test` for every target in CI. The roadmap's backlog holds a
    file system in memory for web hosts.
- **Alternatives considered:**
  - An exported function with `#[unsafe(no_mangle)]`, or a function imported from the page: the
    usual way, and one call for each result, but it needs a decision record that lets
    `lunite-webtest` use `unsafe`.
  - The whole report in the module's memory, with `main` returning its address: still needs a
    second export, for its length or to free it.
  - A file system in memory for the three scripts: they would run, but `FileAccess` would need a
    second kind of file, a feature of its own for hosts, not a test.
  - No clock on the web, with a stored log of each script for the web: the logs would differ from
    every other target's, and `os` would test fewer functions there.
- **Revisit when:** a stable Rust release lets a crate that forbids `unsafe` export a function from
  `wasm32-unknown-unknown`, or a web host asks for `io` on files.

## ADR-0077 — Build the `aarch64-linux-android` tests in CI without running them, and run them on a device before each release

- **Status:** Accepted
- **Date:** 2026-12-13
- **Context:**
  - ADR-0027 (Linux, Windows, macOS, Android, iOS, and the web) has the interpreter build and pass
    its tests on every platform in CI from M3 on, and counts eleven Rust targets tested there.
    ADR-0028 (the targets, host services, math, and tests of the six platforms) has `xtask` run
    the Android tests in the Android emulator through `adb`, and the owner run them on a device
    before each release. M3.26 (CI on every target) adds the jobs, and every CI job fails after
    30 minutes (M0.6).
  - The Android emulator runs at the processor's speed only with KVM, the Linux kernel's hardware
    virtualization. GitHub's x86-64 Linux runners give it, and its AArch64 Linux runners, as of
    2026-12-13, don't, so an AArch64 emulator there would imitate every instruction in software.
  - Google's x86-64 system image for API level 36 lists `x86_64,arm64-v8a` as its processors, and
    runs AArch64 programs through Google's ARM translation. On the development machine on
    2026-12-13, in that emulator, 52 test programs of a debug build took 653 s for AArch64 against
    189 s for x86-64, 3.5 times as long. The x86-64 programs took about 6.5 min to copy and run
    after a build of 4 min 15 s, so the AArch64 job, with the SDK's installation and the
    emulator's boot, would take an estimated 45–60 minutes on a runner.
  - Two of the fuzzer's tests broke under translation, though both pass on x86-64 Android. When
    several test threads started processes at once, three forked children hung before starting
    their program, for over 18 minutes, until they were stopped; each of those tests passes in
    0.14 s alone. And `replays_each_saved_input_and_reports_one_that_runs_as_it_should_not` gives
    each replay 100 ms of processor time, which translating the start of a debug program took up.
  - On 2026-12-13 the agent asked the owner how CI should cover `aarch64-linux-android`.
- **Decision** (the owner chose the first option on 2026-12-13):
  - On each pull request, the job "Build (aarch64-linux-android)" builds the test programs for
    `aarch64-linux-android` with the NDK's linker, leaving out the packages `cargo xtask test`
    leaves out on a device, and runs none of them.
  - The job "Test (x86_64-linux-android)" runs every test program in the x86-64 emulator, so
    CI still runs the tests on Android.
  - The `aarch64-linux-android` tests run on a device before each release, beside the device runs
    that ADR-0028 already has, with `cargo xtask test --target aarch64-linux-android`.
- **Consequences:**
  - Good: no pull request waits for a job of about an hour, and no required job depends on how
    Google's translator handles a program.
  - Good: CI still runs AArch64 code on Linux, Windows, macOS, and the iOS simulator, and Android's
    C library on x86-64, so only a fault that needs both AArch64 and Android waits for the device.
  - Bad: a pull request that breaks only `aarch64-linux-android` at run time passes CI, and shows
    up at the next device run before a release at the latest.
  - Bad: the invariants of [`03-platforms.md`](03-platforms.md) are checked on
    `aarch64-linux-android` only on a device.
  - Follow-up: M18.6 (the JIT on every JIT target) decides how the JIT's forced pass runs on
    AArch64 Android, which CI can't run either. M10.1 (the release document) puts the AArch64
    Android run in the release checklist.
- **Alternatives considered:**
  - Running them translated on each pull request, as a required job: every pull request would
    wait about an hour, the job would need a limit of 60 minutes, the fuzzer's tests would run one
    at a time, and one test's limit would rise from 100 ms to 1,000 ms; the job would test
    Google's translator along with Lunite.
  - Running them translated in a nightly workflow: pull requests wouldn't wait, but a break would
    show up the next night instead of on its pull request, with the same changes to the tests.
  - An AArch64 emulator on an AArch64 runner, without KVM: every instruction imitated in software.
  - A service that runs tests on real phones: third-party code and a service outside the platform
    of `.claude/rules/dependencies.md`.
- **Revisit when:** GitHub's hosted AArch64 runners give KVM, or a fault that only
  `aarch64-linux-android` shows reaches a device run before a release.

## ADR-0078 — Pass on the low 8 bits of `os.exit`'s status on every system, so that `lunite` returns from `main`

- **Status:** Accepted
- **Date:** 2026-12-14
- **Context:**
  - ADR-0068 (`lunite run` grants every file and the rest of `os`, and exits with the status of
    `os.exit`) has `lunite` end with the status that a script gives `os.exit(n)`. Until now, the
    binary ended through `std::process::exit(n)`, so Unix kept the low 8 bits of n, as it keeps
    those of C's `exit`, and Windows kept all 32 bits, as PUC-Rio's `lua` does there.
  - M3.26 (CI on every target) measures coverage on Windows. In CI run 49362968692, on
    2026-12-14, Windows coverage counted none of the lines that only the `lunite` binary runs,
    its `main` included. On Windows, Rust 1.100.0's `std::process::exit` flushes standard output
    and calls `ExitProcess`, which runs none of the functions registered with C's `atexit`. LLVM's
    profile runtime writes a coverage build's profile from one of them, so no `lunite` process
    wrote a profile. A `main` that returns ends the process through the C runtime's `exit`, which
    runs them, as the C library's `exit` does on Unix, where `std::process::exit` calls it.
  - `main` returns its status as a `std::process::ExitCode`, which stable Rust builds only from a
    `u8`. `ExitCodeExt::from_raw`, which takes Windows' 32 bits, is unstable in Rust 1.100.0
    (rust-lang/rust#111688). Calling C's `exit` directly needs `unsafe`, which the workspace
    forbids in every crate; ADR-0013, still proposed, would allow it only in the JIT.
  - On 2026-12-14 the agent asked the owner what `os.exit(n)` with n outside 0–255 should give on
    Windows.
- **Decision** (the owner chose the first option on 2026-12-14): `lunite` returns from `main`
  with an `ExitCode` that holds the low 8 bits of its status, on every system. `os.exit(263)` gives
  7, and `os.exit(-1)` gives 255, on Windows as on Unix. The statuses 0, 1, and 2 don't change.
- **Consequences:**
  - Good: a coverage build of `lunite` writes its profile on Windows, so Windows coverage counts
    the code that the binary runs.
  - Good: the binary gives the same status for the same script on every system, and one test
    checks it on each.
  - Bad: on Windows, a status above 255 or below 0 differs from the one PUC-Rio's `lua` gives
    there. This is a new intended difference from PUC-Rio Lua 5.5.1, and a breaking change for a
    script on Windows that passes such a status.
  - Follow-up: when standard output can't be written, `lunite run` and the prompt ended the
    binary with `std::process::exit` from inside the output sink, which Windows coverage couldn't
    count either. ADR-0079 (an output sink may stop the script) has the binary return from `main`
    then too.
- **Alternatives considered:**
  - Keeping all 32 bits on Windows, with `std::process::exit` for a status outside 0–255: no
    coverage run could count that branch on Windows, so it would need a coverage exclusion. The
    project has none, and `cargo xtask coverage` can't express one.
  - `ExitCodeExt::from_raw`: unstable, and the toolchain is stable Rust 1.100.0.
  - Calling C's `exit` directly: needs `unsafe` in `lunite-cli`.
- **Revisit when:** a stable Rust release with `ExitCodeExt::from_raw` becomes the pinned
  toolchain.

## ADR-0079 — An output sink may stop the script

- **Status:** Accepted; ADR-0100 adds a closure of the host's that can stop a script between two
  instructions
- **Date:** 2026-12-14
- **Context:**
  - ADR-0068 (the standard streams go through the host) sends what a script writes to standard
    output through the host's output sink, a closure that `Vm::set_output_sink` and
    `Lua::set_output_sink` set and that returned nothing. When `lunite`'s sink couldn't write
    standard output, such as to a pipe whose reader has closed, it ended the process with
    `std::process::exit` from inside the sink, as the signal `SIGPIPE` ends `lua`: a script that
    went on would print to no one, or loop forever.
  - ADR-0078 (the low 8 bits of `os.exit`'s status) has `lunite` return from `main`, so that a
    coverage build writes its profile on Windows, where `std::process::exit` skips the C runtime's
    `atexit` functions. The exit from the sink was the last call of `std::process::exit`, and the
    embedding API had no way to stop a running script from a sink, so Windows coverage couldn't
    count those lines.
  - On 2026-12-14 the agent asked the owner how a host should stop a script: with a sink that
    returns whether the script goes on, with a stop handle that any callback of the host could set,
    or not at all, with a coverage exclusion for the exit.
- **Decision** (the owner chose the first option on 2026-12-14): an output sink returns `()`, as
  before, or a `std::ops::ControlFlow<()>`, through the trait `SinkFlow`, which both implement.
  On `ControlFlow::Break`, the write fails with a new error, `Error::Stopped`, in the VM and in the
  embedding API. It stops the script as a limit's error and `os.exit`'s do: no protected call,
  coroutine, metamethod, or finalizer catches it, no message handler or `__close` runs for it, and
  the state takes another call afterward. `print` and the writes to `io.stdout` stop at the piece
  the sink broke on, and `NativeCall::write_output` returns the error for a native function to
  return. `lunite` keeps the error of the write that failed, stops the script, forgets the state
  without running its finalizers, as after `os.exit`, and reports
  `lunite: cannot write the output:` and the error with status 2 as `main` returns.
- **Consequences:**
  - Good: `lunite` calls `std::process::exit` nowhere, so Windows coverage counts every line
    that the binary runs.
  - Good: a host can stop a script whose output has nowhere to go, such as a server's whose client
    has disconnected, without a limit.
  - Good: each sink that returns `()` compiles and works as before.
  - Bad: `NativeCall::write_output` returns a `Result`, which a native function that writes output
    must handle. Version 0.1 only reserves the crates' names (ADR-0052), so no published API
    breaks.
  - Bad: a finalizer that runs as the state is dropped, after the script ended, and whose write
    the sink stops, becomes the warning `error in __gc (the host stopped the script)`, as one that
    `os.exit` stops does. `lunite` shows it before its report when warnings are on.
  - Only the output sink stops a script. The error sink and the warning sink return nothing, since
    `lunite` loses what it can't write to standard error, as C's `stderr` loses it.
- **Alternatives considered:**
  - A stop handle that any callback of the host sets and the VM checks after each one returns: no
    sink changes its type, but the VM would check a flag after every call into the host.
  - A coverage exclusion for the exit in the sink: the project has none, and `cargo xtask coverage`
    can't express one.
- **Revisit when:** a host needs to stop a script from somewhere other than its output sink, such
  as its error sink or a timer, which a stop handle or an interrupt at the next instruction would
  serve.

## ADR-0080 — Rename the project Lunite, with its crates, its binary, and the signature of its chunks

- **Status:** Accepted
- **Date:** 2026-12-21
- **Context:**
  - Until 2026-12-21 the project was named Lunaferra. Its crates were `lunaferra` and
    `lunaferra-<part>`, its binary was `lunaferra`, and its environment variables started with
    `LUNAFERRA_`. Its repository on GitHub is now `jabbott-iii/Lunite`.
  - The tag `v0.1.0` published the 19 crates that the crate map marks for crates.io under those
    names (ADR-0052: publish every crate at 0.1.0 from a version tag, to reserve its name). Later
    on 2026-12-21, crates.io's API answered 404 for each of the 19 old names and each of the 19
    new ones, so it holds none of them.
  - The name was also part of the format of precompiled chunks: every chunk started with the byte
    27 and the 9 bytes of the name (ADR-0073: precompiled chunks, verified as they are read).
  - Test scripts and tests used the name as sample text, such as `("Lunaferra"):sub(0, 4)`.
- **Decision** (the owner's, on 2026-12-21: the project is renamed Lunite, and every mention of
  the old name, crate names included, changes to the new one):
  - The project, its language, and its tools are Lunite. The crates are `lunite` and
    `lunite-<part>`, in `crates/lunite` and the folders they had; the binary is `lunite`; the
    spec of the embedding API is `docs/specs/lunite.md`; the planned package files are
    `Lunite.toml` and `Lunite.lock`; and each environment variable starts with `LUNITE_`, such as
    `LUNITE_INIT`.
  - The agent chose the rest:
    - A chunk starts with `\x1bLunite`, 7 bytes, so every field after it sits 3 bytes earlier.
      The format's version stays 1: a chunk with the old signature isn't a chunk at all, and the
      reader refuses it with `not a binary chunk`.
    - The chunks of the fuzzer's corpus and its saved input for the `chunk` target start with the
      new signature. The fuzzer names each saved input by the FNV-1a hash (a fast hash that isn't
      meant for security) of its bytes, so the saved input's file takes the hash of its new bytes.
    - The tests that used the old name as sample text use `Lunite`, with their positions moved to
      fit a string of 6 bytes, and each still checks the edge it checked before, such as a start
      at `-#s`.
    - PUC-Rio Lua 5.5.1 isn't on this machine, so the lines of
      `tests/conformance/reference/string.out` that the new sample changes were written by hand
      from what `upper`, `lower`, `reverse`, `sub`, `byte`, and `char` give for it.
    - The stored collection logs of `os.lua` and `string.lua` were recorded again. Each count of
      bytes is 3 lower, because each script interns one string that is 3 bytes shorter.
  - This record is the one place where the old name stays, so that a reader can find what it
    meant.
- **Consequences:**
  - Good: the crates, the binary, the documents, and the repository have one name.
  - Bad: no release holds the `lunite-*` names on crates.io, so anyone can take them until one
    publishes them. The tag `v0.1.0` exists, so that release must carry another version, such as
    0.1.1, because `make release` refuses a tag that the remote has.
  - Bad: a chunk that an earlier build dumped doesn't load, and the binary no longer reads
    `LUNAFERRA_INIT`. Version 0.1.x only reserves names (ADR-0052), so no published API breaks.
  - Follow-up: the owner decides when a release publishes the `lunite-*` crates. Someone with
    PUC-Rio Lua 5.5.1 runs `cargo xtask record` and checks that `string.out` doesn't change.
- **Alternatives considered:**
  - Keeping the old name in the chunk signature: no change to the format, but every chunk would
    start with the old name, and the owner asked for every mention to change.
  - Raising the format's version to 2: not needed, since the new signature alone refuses an old
    chunk.
  - Keeping the old sample text in the tests: fewer changed lines, but it is a mention too.
- **Revisit when:** a release publishes the `lunite-*` crates on crates.io.

## ADR-0081 — Make Lunite packages Rust crates, managed by Cargo and published on crates.io

- **Status:** Accepted; ADR-0082, accepted later the same day, settles what this record leaves open
- **Date:** 2026-12-21
- **Context:**
  - ADR-0038 (packages and modules, as Cargo has) and ADR-0039 (dependencies from paths and Git,
    pinned in a lock file, proposed) copied Cargo's design into a package manager of Lunite's own: a
    manifest, `Lunite.toml`, a lock file, `Lunite.lock`, a resolver, a Git fetcher, and a cache.
    ADR-0040 named its unit a crater. Of that plan, only the TOML crate is built (M4.1).
  - That design had no registry and no checksums, because the standard library has no Transport
    Layer Security (TLS) and no cryptographic hash, and Lunite adds no third-party code (ADR-0002).
    Cargo has both, and crates.io is a public registry that Rust programmers, who write every host,
    already use.
  - On 2026-12-21, the owner decided that the package manager and the module system will be crates
    instead, managed with Rust's Cargo and uploaded to crates.io. Asked who can use such a crate,
    the owner chose Rust hosts and `lunite run` over hosts alone and over a `lunite run` that
    compiles each crate. Asked about ADR-0038's rules for modules, the owner chose to keep them over
    one module for each crate and over making every module public.
  - The agent checked these facts on 2026-12-21, with Cargo 1.100.1:
    - Cargo refuses a package with no Rust target, so a crate of Lunite modules needs a
      `src/lib.rs`. `cargo package` includes the `.lua` files under `src/`.
    - `cargo metadata` prints, as JSON, each crate's folder, its `[package.metadata]` table, which
      Cargo itself ignores, and its dependencies under the names the crate gives them. It ran no
      build script of a dependency that has one.
    - `cargo metadata` does run programs that the project names. In a project's folder, it ran the
      program that `build.rustc` in `.cargo/config.toml` named, and rustup ran the `cargo` of the
      toolchain that `path` in `rust-toolchain.toml` named. Started in another folder with
      `--manifest-path`, it ran neither.
    - crates.io limits a crate's file to 10 MB, never lets a published version be overwritten, and
      gives each name to whoever publishes it first. Its policy forbids a package that isn't
      functionally compatible with Cargo, and one that only reserves a name. It says nothing about
      scripts in another language, and its team decides each case.
- **Decision** (the owner's, on 2026-12-21):
  - **A package is a crate.** Lunite's unit of shared code is a script crate: a Rust library crate
    that also holds Lunite modules. `Cargo.toml` is its manifest and `Cargo.lock` its lock file, and
    Cargo resolves, fetches, vendors, and publishes it. Lunite has no manifest, lock file, resolver,
    fetcher, or package cache of its own.
  - **crates.io is the registry.** Paths, Git repositories, and other registries work too, because
    Cargo reads them.
  - **Hosts and `lunite run` both use script crates.** A Rust host adds one with `cargo add`, and
    its modules are compiled into the host's binary. `lunite run` asks `cargo metadata` where each
    crate's files are and reads its modules from there, and it compiles no Rust. A script crate can
    also hold Rust functions for scripts to call, and those work only in a host.
  - **ADR-0038's rules for modules stay.** A crate holds many modules, in the files under `src/`. A
    module other than the root one is private unless `exports`, in `[package.metadata.lunite]` in
    `Cargo.toml`, lists it. The first part of a name in `require` is the crate's own name, a
    dependency that its `Cargo.toml` lists, or a module the host added. Each module loads once per
    state for each version of its crate, in a cache that scripts can't reach.
  - **`lunite` runs no crate's Rust code**: no build script, no procedural macro, and no install
    hook. A host is a Rust program, so building one runs the build scripts of its crates, as
    building any Rust program does.
  - **The name crater goes away** (ADR-0040), since the unit is a crate.
  - ADR-0002 still holds for Lunite's own crates, which use no third-party code. The crates that a
    project's scripts depend on are that project's choice.
- **Consequences:**
  - Good: Lunite doesn't write, test, fuzz, or secure a resolver, a lock file, a fetcher, or a
    cache, and three tasks of M4 go away.
  - Good: script crates get a public registry, documentation pages, checksums in `Cargo.lock`,
    yanked versions, and HTTPS downloads, none of which ADR-0039 could give.
  - Good: a host's scripts and its Rust code share one manifest, one lock file, and one set of
    commands, and its modules reach Android, iOS, and the web inside its binary.
  - Good: one crate can ship Lunite modules with the Rust functions they call.
  - Bad: `lunite run` needs Cargo installed to run a script crate. Scripts outside one still run
    without it.
  - Bad: every script crate carries a `Cargo.toml` and a `src/lib.rs`, even when its author writes
    no Rust.
  - Bad: names on crates.io are shared with every Rust crate, so many short names, such as `json`,
    are taken. A crate renames a dependency with Cargo's `package` key.
  - Bad: a module that needs a Rust function fails under `lunite run`, which has no such function.
  - Bad: a project's own files can make Cargo run a program, so a tool that only reads a project
    must take care where it starts Cargo. ADR-0082, proposed, says how.
  - Bad: crates.io's team could decide that script crates don't belong there. Paths, Git, and
    another registry would still work.
  - Follow-up: ADR-0082, proposed, settles what this record leaves open, and M4 builds it. Before
    the first script crate is published, the owner asks crates.io's team whether crates made mostly
    of scripts are welcome.
- **Alternatives considered:**
  - A package manager of Lunite's own (ADR-0038 and ADR-0039): it needs no Rust toolchain, but it
    is a large part to write and secure, with no registry.
  - Script crates for Rust hosts only: the smallest design, but a script run with `lunite run`
    could use no library but the files `package.path` finds.
  - A `lunite run` that compiles a host with the project's crates: Rust functions would work
    everywhere, but each run would need a Rust build and would run every crate's build script.
  - One module for each crate: no `exports` to write, but a library couldn't offer a part of itself,
    such as `json.stream`.
  - Every module public: nothing to declare, but every file would become part of a crate's
    interface.
- **Revisit when:** crates.io refuses or removes a script crate, users who can't install Cargo ask
  for packages, or `cargo metadata` drops format version 1.

## ADR-0082 — Settle what script crates leave open: a generated file of modules, tool settings in `Lunite.toml`, and how `lunite` runs Cargo

- **Status:** Accepted; ADR-0101 adds the permissions a script crate declares
- **Date:** 2026-12-21
- **Context:**
  - ADR-0081 (packages are Rust crates, managed by Cargo) leaves open how a crate's Rust library
    holds its modules, where the tools' settings go now that `Lunite.toml` names no package, which
    commands `lunite` keeps, and how it runs Cargo on a project it doesn't trust.
  - A host reaches a crate only through its Rust library, so the library must list the modules, the
    exports, and the dependencies that `Cargo.toml` and the files under `src/` already give. A list
    kept by hand goes stale: a module that is missing from it would work with `lunite run` and fail
    in a host.
  - `lunite check`, `lint`, `sast`, and the language server are run on code their user doesn't
    trust, so they must not run a program that the project names.
  - The agent proposed these answers on 2026-12-21, and the owner accepted them the same day.
- **Decision** (the owner accepted the agent's proposal on 2026-12-21):
  - **`lunite-package`** is the one crate a script crate must depend on. It holds the `Package`
    type, the rules for module names, and the module graph, which it builds from `Package` values in
    a host or from the JSON of `cargo metadata` in the tools. It depends only on `lunite-json`. The
    version of `lunite-package` that Cargo resolves is the version of Lunite the crate needs, and
    `lunite` refuses a crate whose version isn't compatible with its own.
  - **A generated file.** `lunite sync` writes `src/scripts.rs`, which defines
    `pub static PACKAGE: Package` with each module's file, read by `include_bytes!`, each export,
    and each dependency. The crate's `src/lib.rs` exposes it. `lunite run` updates the file before
    it runs the crate, `--locked` fails instead of changing it, and `lunite check` reports a stale
    one.
  - **Tool settings.** `Lunite.toml` stays, with only the `[lints]` and `[tools]` tables, as
    `clippy.toml` and `rustfmt.toml` sit beside `Cargo.toml`. The nearest one applies, so one file
    at a workspace's root covers every member, and loose scripts need no `Cargo.toml`. The flag that
    names another file is `--settings`, planned before as `--manifest`.
  - **Commands.** `lunite` keeps `new`, `init`, and `run` with no script, and gains `sync`.
    Everything else is Cargo's: `cargo add`, `remove`, `update`, `tree`, `vendor`, and `publish`.
  - **How `lunite` runs Cargo.** It runs `cargo metadata --format-version 1` and no other Cargo
    command. `run` and `sync` start it in the crate's folder, so that the project's Cargo settings
    apply. The commands that only read a project, and the language server, start it in Cargo's home
    folder with `--manifest-path`, where neither the project's `.cargo/config.toml` nor its
    `rust-toolchain.toml` applies.
  - **Modules stay in the crate's folder.** `lunite` reads only regular files under a crate's
    `src/`, and refuses a file that a symbolic link takes outside it.
  - **Plain dependencies only.** A script crate can't make its dependency on another script crate
    optional or limit it to some platforms, because the generated file lists every one.
- **Consequences:**
  - Good: the author writes each fact once, in `Cargo.toml` or as a file, and a stale list is an
    error with a command that fixes it.
  - Good: checking an untrusted project runs none of its programs.
  - Good: loose scripts keep their settings file, and `lunite-toml` (M4.1) reads it.
  - Bad: a generated file is committed to each script crate, and changes with its modules.
  - Bad: every script crate in one program must use compatible versions of `lunite-package`, or the
    program doesn't compile. A breaking release of Lunite needs a new release of each script crate.
  - Bad: a project that vendors its crates with `cargo vendor` names the folder in its
    `.cargo/config.toml`, which the tools that only read don't apply. They report the crates they
    can't find, unless Cargo has them in its cache.
  - Bad: nothing planned uses `lunite-toml`'s writer, which M4.1 built for the lock file. Its
    `Document` still has a use, in `lunite init`.
  - Follow-up: M4.2, M4.3, M4.4, M4.5, M4.6, and M4.7 build it. M4.5 needs the JSON crate,
    so M12.9 is done before it.
- **Alternatives considered:**
  - A macro that lists the modules by hand, such as `package! { modules: ["rules"] }`: no generated
    file, but nothing tells the author that the list is stale.
  - A build script that writes the list: always up to date, but it adds code that runs on every
    machine that builds the crate.
  - Tool settings in `[package.metadata.lunite]`: one file fewer, but loose scripts have no
    `Cargo.toml`, and Cargo gives a member none of its workspace's metadata.
  - Reading `Cargo.lock` and Cargo's download folder without running Cargo: nothing would run, but
    the folder's layout isn't a public interface, and a crate must have been fetched already.
  - Running Cargo in the project's folder for every command: simpler, and vendored crates would
    work, but `lunite sast` on a hostile project would run its programs.
- **Revisit when:** authors report the generated file as a burden, a script crate needs an optional
  dependency, or a user of a vendored project can't check it.

## ADR-0083 — Keep PUC-Rio's messages for Python's syntax and names, and put a hint and a fix beside them

- **Status:** Accepted; ADR-0086 leaves the report of an undeclared `True`, `False`, or `None` to
  the compiler, in every chunk, and drops the lint rule for it, and ADR-0095 has each error of the
  new syntax say what to write instead
- **Date:** 2026-12-21
- **Context:**
  - Lunite has Python's operators, indexes, and truth in Lua's statements (ADR-0023, ADR-0025), so
    people and coding agents write Python's other habits in it too. On 2026-12-21 the owner asked
    for a "did you mean" and a fix for `elif`, `def`, `True`, `False`, `None`, `len(x)`, and a `:`
    at the end of a block's header, following ADR-0029 (runtime errors with a hint beside the
    message).
  - An error in syntax that Lunite shares with Lua 5.5 has PUC-Rio's exact message, which scripts
    match on and `tests/conformance/syntax_errors.lua` checks.
  - `elif`, `def`, `True`, `False`, `None`, `len`, `str`, and `range` are all valid names, and a
    program may use them: `def = print` and then `def("x")` runs today.
  - The agent ran each habit on 2026-12-21. `elif b then` gives `syntax error near 'b'`, and
    `def f(x)` gives `syntax error near 'f'`. `if x:` with a call on the next line reads as a method
    call, so the error comes at the `end` below it. `len(xs)` and `str(1)` get the hint "did you
    mean `set`?", and `range(3)` "did you mean `rawget`?". `True` is `nil`, so `while True do` never
    runs its block and raises no error.
- **Decision** (the owner accepted the agent's proposal on 2026-12-21):
  - **Messages, codes, and spans don't change.** A syntax error that one of these habits causes gets
    a note and a fix in its `Diagnostic`, and a runtime error gets a hint.
  - **The names stay ordinary names.** The parser looks for `elif`, `def`, and a header's `:` only
    once it has found an error, so a program that parses today parses the same way.
  - **The VM checks Python's names first.** An undefined global named `True`, `False`, `None`,
    `len`, `str`, or `range` gets a hint from a fixed table, before the VM looks for the closest
    name that exists. `str` and `range` weren't in the owner's list; they join it because their
    hints mislead today.
  - **Strict mode and the linter use the same table.** Both report a read of an undeclared `True`,
    `False`, or `None`, which the VM can't when nothing raises an error.
- **Consequences:**
  - Good: a wrong first attempt shows its own correction, and no script sees a different message.
  - Good: the hints for `len`, `str`, and `range` stop naming functions that do something else.
  - Bad: in code that isn't strict, a silent `True` stays silent until the linter exists (M13). The
    primer names the habit before then (M5.7).
  - Bad: each habit is a special case that needs a test and a near miss, because a wrong hint
    misleads.
  - Follow-up: M5.1 builds the notes and fixes for syntax, M5.2 the hints for names, M8.3 the
    strict-mode errors, and a task of M13 the lint rule.
- **Alternatives considered:**
  - New messages, as Lua's `..` and `~=` have (`P0025` and `P0026`): those operators aren't in
    Lunite's syntax, while these errors are in syntax that Lua shares, so their messages would stop
    matching PUC-Rio's.
  - Reserving `elif` and `def` as keywords: the errors would be exact, but programs that use the
    names would stop compiling.
  - Defining `True`, `None`, `len`, and the others as globals: the habits would work, but every
    value would have two spellings, and a script could assign to one of them.
- **Revisit when:** a user reports a hint that sent them the wrong way, or another Python habit
  whose error misled them.

## ADR-0084 — Report the errors of `run` as JSON with a traceback, and set its seed and limits with flags

- **Status:** Accepted; ADR-0099 has `lunite run` start from the finite limits
- **Date:** 2026-12-21
- **Context:**
  - On 2026-12-21 the owner asked for `run --format json`, `run --seed N`, and flags for the memory
    and instruction limits, so that a coding agent can read a failure, replay it, and run code it
    generated.
  - `RuntimeError` holds an error's message, location, hint, value, and kind (ADR-0056), but no
    traceback. An error that `error`, `assert`, or a library function raised has no location either:
    its line is only in the text of its message, and `error({})` has none at all.
  - Each state's string hash seed is random by default, and it fixes the order of a table's keys and
    the numbers of `math.random` (ADR-0020, ADR-0064). `lunite run` neither sets it nor shows it, so
    a failure that depends on either can't be repeated.
  - `lunite run` sets no limits, and `--sandbox` sets the defaults (ADR-0030). No flag sets a
    number.
  - A seed is 64 bits, and `lunite-json` will hold a number as an `f64`, which is exact only up to
    2^53.
- **Decision** (the owner accepted the agent's proposal on 2026-12-21):
  - **Where the JSON goes.** `run` and `parse` take `--format json`, which writes one JSON object
    per line on standard error, for each syntax diagnostic, runtime error, or limit error. Standard
    output holds only what the script writes, the same bytes as without the flag.
  - **The seed.** `--seed <n>` sets the state's seed. With `--format json` and no `--seed`, `run`
    draws the seed itself and reports it. The object holds the seed as a string, because a JSON
    number would lose its low bits.
  - **The limits.** `--memory <bytes>` and `--instructions <n>` each set one limit, with or without
    `--sandbox`, and leave the others as they are.
  - **The traceback.** `RuntimeError` gains a list of frames, each with its chunk, line, and
    function name. The VM gathers it only for an error that leaves the script, before the stack
    unwinds, as it gathers a hint. The text format still prints no traceback, as ADR-0057 decided
    for `run`.
- **Consequences:**
  - Good: a tool reads a failure without parsing text meant for people, and repeats it with the
    seed it was given.
  - Good: a host gets the traceback too, without the `debug` library.
  - Good: an error that `pcall` catches costs no more than it does now.
  - Bad: a seed doesn't fix the time, files, or a program the script starts, so a failure that
    depends on them may not repeat.
  - Bad: someone who knows the seed can choose keys that collide, so running untrusted code with a
    fixed seed needs the instruction limit, which `--sandbox` sets (ADR-0020).
  - Bad: standard error holds the script's own output there as well, so a reader must pick out the
    lines that are JSON objects.
  - Follow-up: M5.3 builds the flags, M5.4 the traceback, and M5.5 the JSON, with the JSON crate
    of M12.9. `lunite check` reuses its writer (M12.10).
- **Alternatives considered:**
  - The JSON on standard output: one stream to read, but a script's own output would mix with it,
    and `lunite run f.lua | next` would send errors to the next program.
  - The JSON in a file that a flag names: nothing mixes, but every caller must make and read a file.
  - The seed in the text format too: a person could replay a failure, but every error would show a
    number that few readers need. `--seed` serves a person who wants one.
  - A traceback in the text format, as `lua` prints: ADR-0057 left it out, and the source line and
    carets already show where the error is.
- **Revisit when:** a tool can't tell the JSON objects from the script's own standard error, or a
  user reports a failure that the reported seed doesn't repeat.

## ADR-0085 — Run each file in `tests/` as a test, and build the code pages and the primer into the binary

- **Status:** Accepted; ADR-0092 makes each test a `.lit` file, and ADR-0095 makes the primer a
  reference of at most 1,500 tokens
- **Date:** 2026-12-21
- **Context:**
  - A test runner sat in the backlog until the author of a script crate asked for one. On 2026-12-21
    the owner asked for it sooner, because coding agents work by running tests over and over.
  - A script crate keeps the scripts that test it in `tests/`, where they see the crate as a
    dependent does (ADR-0081). Cargo runs each `.rs` file directly in `tests/` as a test program of
    its own, and in a subfolder it runs only a `main.rs`, so other files there are for the tests to
    use.
  - Lunite has `assert` and `error`, and no test library.
  - The owner also asked for `lunite explain <code>`, like `rustc --explain`, and for a one-page
    primer that the binary can print, both without a network.
  - Cargo publishes only the files in a crate's own folder, and `lunite-cli` is published on
    crates.io, so a file that it builds in with `include_str!` must be under `crates/cli/`.
- **Decision** (the owner accepted the agent's proposal on 2026-12-21):
  - **A test is a file.** `lunite test` runs each `.lua` file directly in `tests/`, or each path it
    is given, in order of path. A test passes when it ends without an error. Files in the subfolders
    of `tests/` are helpers, and run only when a path names them.
  - **Each test gets a state of its own**, so no global, loaded module, or changed library of one
    test reaches another. Tests still share the file system.
  - **The status** is 0 when every test passes, 1 when one fails, and 2 when there are none to run.
  - **The pages are part of the binary.** A page for each diagnostic code, and the primer, are
    Markdown files under `crates/cli/pages/`. Tests run every example in them.
- **Consequences:**
  - Good: a test needs no library, and a script that runs today can be a test.
  - Good: a run that finds no tests fails, so a wrong folder can't look like success.
  - Good: the pages match the version of the binary that prints them, and work without a network.
  - Bad: one file is one result, so a file that checks ten things reports only the first failure.
  - Bad: the pages sit apart from `docs/`, so a change to the language must update them too. The
    tests of their examples catch most of what someone forgets.
  - Follow-up: M5.6 builds `explain`, M5.7 the primer, and M5.9 `test`.
- **Alternatives considered:**
  - Named test functions, such as each global that starts with `test_`: finer results, but it needs
    rules for setup, order, and shared state. It can be added later without breaking a file that
    passes today.
  - A test library, as busted is for Lua: more ways to check a value, but it is a second interface
    to design and learn.
  - One state for every test: faster, but the result of a test would depend on the ones before it.
  - The pages under `docs/`, copied by a build script: one folder for every document, but the
    published crate wouldn't hold them.
- **Revisit when:** a user asks for results within one file, or the pages grow the binary by more
  than 1 MB.

## ADR-0086 — Make Lunite strict only, with both strict checks in every chunk

- **Status:** Accepted; ADR-0087 drops the extra arguments of a call that no script wrote,
  ADR-0088 says which names a state defines, and ADR-0089 which names `global *` declares
- **Date:** 2026-12-22
- **Context:**
  - Strict mode is two checks: reading a name that nothing declares is a compile error, and calling
    a function with more or fewer arguments than it takes raises an error. ADR-0004, and ADR-0023
    after it, kept both off unless a chunk or its host turned them on. ADR-0008 proposed the
    switches: a first line of `--!strict`, and a host option.
  - ADR-0004 made the checks a choice so that every Lua 5.5 script ran unchanged. ADR-0023 gave up
    that promise, so the reason for the choice is gone.
  - Neither check is built yet: M8.3 builds the first and M8.5 the second. No script, host, or
    settings file uses the switches.
  - On 2026-12-22 the owner asked for the language to be strict only.
  - The same day, the agent counted what the checks would refuse, by running the 37 conformance and
    extension scripts on a copy of the code that recorded each case. Four scripts read a name that
    nothing declares. In 18 scripts, the functions on 68 lines get a wrong number of arguments. On
    65 of those lines, no call in a script does it: the VM, a library, or a hook passes what it has,
    nearly always more than the function takes. `__tostring = function() return "custom" end` gets
    the value it doesn't name.
- **Decision** (the owner's choice on 2026-12-22):
  - **Both checks apply to every chunk**: a script, a module, the text `load` compiles, a line at
    the interactive prompt, and a chunk the host loads.
  - **Nothing turns them off.** There is no directive, no host option, and no key in `Lunite.toml`.
    `--!strict` is an ordinary comment.
  - **The checks do what ADR-0008 proposed.** An undeclared-variable error works as if the chunk
    started with a `global` declaration of the names the state defines. The argument count includes
    `self`, and leaves out a vararg `...` and the parameters marked optional with `?`.
  - **Types stay optional** (ADR-0006). This record is about the two checks only.
  - [`specs/language.md`](specs/language.md#strict-checks-adr-0086) gives the details.
- **Consequences:**
  - Good: the language has one set of rules, so a module behaves the same whoever loads it, and a
    typo in a name can't read as `nil` anywhere.
  - Good: `while True do` is an error in every chunk, where it would have skipped its block silently
    outside strict mode.
  - Good: the compiler, the host's API, and the tools have no mode to pass along or to test twice.
  - Bad: more Lua code needs porting. Lua lets a call leave out an argument that the function
    tests for `nil`; in Lunite, the function marks that parameter with `?`.
  - Bad: a script can't move to the checks one file at a time.
  - Bad: every call of a Lunite function pays for a comparison, where only calls of strict functions
    would have. M6.8's benchmarks measure the cost.
  - Bad: a conformance script can't show PUC-Rio's behavior where the checks refuse the code, so
    those lines move or change, and the difference from PUC-Rio Lua 5.5.1 is an intended one.
  - Follow-up: M8.3 builds the undeclared-variable errors, and brings the scripts, the tests' own
    chunks, and the program generator into line. M8.5 builds the argument count, after M8.2 parses
    `?`. M12.8 checks counts statically in every file. M13 loses its rules for an undeclared `True`,
    `False`, or `None` and for an undeclared global, since the compiler reports both.
- **Alternatives considered:**
  - The switches of ADR-0008: a project could move one file at a time, but every tool and every
    reader would have to know which mode a file is in.
  - Strict by default, with a way to opt out: it helps a port, but it keeps two sets of rules, and
    code that opts out can still hand its mistakes to code that doesn't.
- **Revisit when:** a host reports a script that it can't port because of one of the checks, or
  M6.8's benchmarks show that the argument count keeps the interpreter from a budget in
  [`00-overview.md`](00-overview.md#budgets).

## ADR-0087 — Drop the extra arguments of a call that no script wrote

- **Status:** Accepted
- **Date:** 2026-12-22
- **Context:**
  - ADR-0086 checks the argument count of every call. The VM, the libraries, and a host call a
    script's functions too, and they pass everything they have, whether the function names it or
    not: a metamethod gets its operands, and a function given to `string.gsub` gets the captures.
  - ADR-0086's count found the functions on 68 lines of the scripts in `tests/` with a wrong number
    of arguments. On 65 of those lines, no call in a script does it.
  - On 2026-12-22 the agent asked whether extra arguments should be an error in such a call.
- **Decision** (the owner chose the first of two options on 2026-12-22):
  - **A call that a script writes raises the error for both**, a missing argument and an extra one.
    A tail call is one, and so is a call that reaches the function through `__call`.
  - **A call that the VM, a library, or the host makes drops the extra arguments**, and raises the
    error only for a missing one. That covers metamethods, finalizers, `__close`, hooks, message
    handlers, the iterator of a generic `for`, the functions a script gives `pcall`, `coroutine`,
    `table.sort`, or `string.gsub`, and a host's `Function` calls.
- **Consequences:**
  - Good: `__tostring = function() return "custom" end` and
    `for v in coroutine.wrap(function() ... end) do` work as they are, and only 5 of the 68 lines
    need a change.
  - Good: the VM or a library can pass one more argument in a later version without breaking a
    script.
  - Bad: `pcall(f, a, b)` drops an extra `b` in silence, where `f(a, b)` raises the error, because
    `pcall` makes the call.
  - Bad: a function that names more than it always gets must mark the rest optional. `__close` gets
    no error value when its block ends without one, so a function that takes it writes `e?`.
  - Follow-up: M8.5 builds the rule, and M12.8 follows it in the type checker.
- **Alternatives considered:**
  - The error for every call: one rule, but every metamethod and callback would list parameters it
    doesn't use, each marked with `?`.
- **Revisit when:** a user reports a bug that an argument dropped by `pcall` or another library
  function hid.

## ADR-0088 — Count a name as declared when the chunk's environment holds it

- **Status:** Accepted; ADR-0090 says what an `__index` function declares; ADR-0103 reports every
  wrong name at once, and calls of library functions that don't exist
- **Date:** 2026-12-22
- **Context:**
  - ADR-0086 makes a read of an undeclared name a compile error in every chunk, except for the names
    the state defines. ADR-0035 took the host's names from its installed `Api`.
  - An `Api` isn't the only source of a global. A host also sets one with `lua.globals().set`, and a
    chunk with a `global` declaration. `load` and `Chunk::env` give a chunk an environment of its
    own, and each line at the interactive prompt reads the names that earlier lines assigned.
  - On 2026-12-22 the agent proposed one rule for all of these.
- **Decision** (the owner accepted the agent's proposal on 2026-12-22):
  - **A name counts as declared when the chunk's environment holds it as the chunk is compiled**,
    with any value but `nil`. The environment is the state's globals, or the table that `load` or
    `Chunk::env` gives.
  - **A table that `__index` leads to counts as part of the environment.** The prompt needs this:
    its session table reaches the state's globals through `__index` (ADR-0033).
  - **Any other name needs a declaration**, `global x` for a global that doesn't exist yet.
- **Consequences:**
  - Good: one rule covers every way to define a global, and a host does nothing more to have its
    names known.
  - Good: the state keeps no list of the `Api`s it installed.
  - Bad: whether a chunk compiles depends on what ran before it. A script that reads a global that a
    module sets must declare it, because the script is compiled before its `require` runs.
  - Bad: `if io then` doesn't compile in a state without `io`. A script that tests for a library
    declares `global io`, or reads `_G.io`.
  - Bad: the linter, the type checker, and the language server run no state, so they know only the
    standard library's names and those that `globals` and `declarations` in `Lunite.toml` list. They
    can disagree with the compiler where a project leaves one out.
  - Follow-up: M8.3 builds the rule.
- **Alternatives considered:**
  - Only the names of the standard library and of an installed `Api`: whether a chunk compiles
    wouldn't depend on what ran before it, but every script would have to declare a global that its
    host set another way, and the prompt and `load` would each need a rule of their own.
- **Revisit when:** a user reports a script that compiles in one run and not in another because the
  order of its chunks changed.

## ADR-0089 — Let `global *` declare only the names that its function assigns

- **Status:** Accepted
- **Date:** 2026-12-22
- **Context:**
  - In Lua 5.5, `global *` lets the code after it read and assign any name as a global. With
    ADR-0086's check for undeclared variables, that meaning would turn the check off for a function,
    or for a whole chunk with one line at its top.
  - ADR-0026 made `global *` a rule about assignments: the names that a function and the functions
    nested in it assign are globals. It says nothing about a name that is only read.
  - On 2026-12-22 the agent asked whether `global *` should cover only the names a function assigns.
- **Decision** (the owner chose the first of two options on 2026-12-22):
  - **`global *` declares the names that its function assigns**, and those that the functions nested
    in it assign, as ADR-0026 and ADR-0044 have it. Reading one of them is allowed anywhere in that
    function and the functions nested in it.
  - **Reading any other name still needs a declaration**, or a name that the chunk's environment
    holds (ADR-0088).
  - **`global <const> *` declares no name for the check**, because it makes every assignment that it
    covers an error.
- **Consequences:**
  - Good: nothing turns the check off, as ADR-0086 says, and a typo in a read is an error under
    `global *` too.
  - Good: a ported chunk with `global *` at its top reads the globals it assigns, in whichever of
    its functions, with no other declaration.
  - Bad: `global *` means less than in Lua 5.5, so a ported chunk that reads a global another chunk
    sets later must declare it by name.
  - Follow-up: M8.3 builds the rule.
- **Alternatives considered:**
  - Lua 5.5's meaning, where `global *` allows any name: a port needs one line, but that line turns
    the check off, and the language would no longer be strict only.
- **Revisit when:** a user who ports a Lua 5.5 program reports that most of its chunks need long
  lists of `global` declarations for names they only read.

## ADR-0090 — Let an `__index` function in a chunk's environment declare no names

- **Status:** Accepted
- **Date:** 2026-12-22
- **Context:**
  - ADR-0088 counts a name as declared when the chunk's environment holds it, or a table that its
    `__index` leads to. `__index` may also be a function, which can answer any name.
  - The compiler can't find out which names it answers. Calling it would run a script's code while
    another chunk is compiled, and its answer could change before the chunk runs.
  - On 2026-12-22 the agent asked whether such a function should declare no names.
- **Decision** (the owner chose the first of two options on 2026-12-22): an `__index` function
  declares no name, and the compiler never calls it. A chunk declares each name that it reads
  through the function, as in `global x`, and the read then calls the function as it does today.
- **Consequences:**
  - Good: compiling a chunk runs no script code, and no environment turns the check off.
  - Bad: a host or a script that makes names on demand, such as one that loads a module when its
    name is first read, needs a `global` declaration in each chunk that uses them.
  - Follow-up: M8.3 builds the rule.
- **Alternatives considered:**
  - Every name declared under such an environment: those chunks would need no declarations, but one
    `setmetatable` call would turn the check off.
- **Revisit when:** a host that makes its names on demand reports that it can't list them for its
  scripts.

## ADR-0091 — Release once the language is complete, then build the analysis tools, and the JIT last

- **Status:** Accepted; ADR-0097 moves M6.8 and M17.3 ahead of the dense syntax, and ADR-0114 moves
  M17.3 back to the JIT
- **Date:** 2026-12-22
- **Context:**
  - The roadmap put the first release (M10) at its end, after the type checker, the linter, the
    formatter, the security scanner, the language server, the debugger, and the just-in-time (JIT)
    compiler. The overview sizes the type checker and each of the JIT's two tiers at more than three
    months of work.
  - ADR-0027 (six platforms) placed the JIT's other platforms (M18) after its first one (M17), both
    ahead of the tools, and had the first release ship all six platforms with a JIT on each one that
    allows it.
  - The JIT is optional. It sits behind the `jit` feature of `lunite`, off by default (ADR-0022),
    and a script must give the same results with it and without it.
  - Every task of M0 through M3 is ticked, so the interpreter runs scripts with the standard
    libraries and the limits a host sets. M8 still changes the language: its strict checks
    (ADR-0086) refuse some scripts that run today.
  - Three tasks that were in M17 need no JIT: the benchmarks against PUC-Rio Lua (M6.8), the
    specialized instructions (M17.3), and the budget checks (M11.1), which the language server's
    budget check (M15.6) builds on.
  - On 2026-12-22 the owner asked to move the JIT to the end of the roadmap, because it is optional,
    and for an initial release once the interpreter works, before all of the tools are built. The
    agent asked where the release should go, and where those three tasks should.
- **Decision** (the owner's on 2026-12-22, who chose the release's place from three options and the
  place of those three tasks from three):
  - **The first release follows the language.** M4 (script crates), M5 (help in the binary), and
    M8 (the rest of the language) come first, in the order they had, and then M10. The release holds
    the whole language, the standard libraries, the embedding API, script crates, and the commands
    built by then, and runs scripts interpreted on all six platforms.
  - **The interpreter's benchmarks, specialized instructions, and budget checks come next,** in a
    new milestone, M11.
  - **The tools follow,** M12 through M16, in the order they had.
  - **The JIT comes last:** M17, M18, and then M19.
  - This changes the order in ADR-0027. Its six platforms, and its JIT on each one that allows it,
    stay in the plan, but the first release has no JIT.
  - The agent chose the rest. M11.1 checks the interpreter's budgets, and a new task, M17.9, adds
    the baseline JIT's. The check that a breakpoint stops with the JIT on moves from M16.1 to M17.7.
    The user guide (M10.4) covers what the release holds, and later tasks add to it.
- **Consequences:**
  - Good: users can embed Lunite, and report what they need, before the tools and the JIT are built.
  - Good: the first release holds no `unsafe` code, since only `lunite-jit` may use it (ADR-0013,
    proposed).
  - Good: no task planned after the release changes the language, so scripts written for it keep
    running.
  - Bad: the first release runs at the interpreter's speed, and nobody has compared that speed with
    PUC-Rio's by then. M6.8 also checks the default limits against the benchmarks (ADR-0030), so a
    default may change after the release.
  - Bad: from the release on, a break in a published crate's API needs a `BREAKING CHANGE:` trailer
    and a record (ADR-0052), while the tools and the JIT still add to those crates.
  - Bad: eight crates will hold no code in the first release, and crates.io's policy forbids a
    package that only reserves a name (ADR-0081).
  - Bad: fuzzing that compares the interpreter with the JIT (M17.8) starts late, so until then only
    the conformance scripts, their twins, and the other tests can show a wrong result.
  - Follow-up: M10.3 asks the owner whether to publish the eight empty crates, and corrects the
    descriptions that name a JIT; M10.4 adds the guide to the update map in `CONTRIBUTING.md`.
- **Alternatives considered:**
  - A release before M8: only M10's four tasks come first, but M8's strict checks would then break
    users' scripts in a later release.
  - A release after M8, with M4 and M5 after it: about 14 tasks come first where this order has
    28, but the release would lack script crates, `lunite test`, and the primer.
  - The benchmarks before the release: its speed and memory would be known, for three more tasks,
    one of which needs PUC-Rio Lua 5.5.1 on the benchmark machine.
  - The benchmarks at the end, with the JIT: M17 stays whole, but nothing would measure the
    interpreter until then, and M15.6 would have to move too.
- **Revisit when:** a host reports that it can't use Lunite without the JIT's speed, or M6.8 and
  M17.3 leave the interpreter over its run-time budget in
  [`00-overview.md`](00-overview.md#budgets).

## ADR-0092 — End the names of Lunite's files in `.lit`, and of precompiled chunks in `.litc`

- **Status:** Accepted
- **Date:** 2026-12-22
- **Context:**
  - ADR-0023 (a language of its own, with Python's operators and 0-based indexes) left one question
    to the owner: whether Lunite's files keep the `.lua` extension. Until now they did, in the
    default `package.path` (ADR-0070), in the modules of a script crate (ADR-0038, ADR-0081), in the
    plans for `lunite test` (ADR-0085) and the tools' settings, and in the test scripts' names.
  - A Lunite file isn't a Lua file. Lua tools, such as lua-language-server and StyLua, misread one,
    and a folder that holds both kinds gives no sign of which is which.
  - Each conformance script has a twin in Lua 5.5, which PUC-Rio Lua runs to record the expected
    output. That output names the twin's file, as in `errors.lua:12:`, and the runners compared it
    with the script's byte for byte.
- **Decision** (the owner's, on 2026-12-22, who chose the second point when the agent asked):
  - **The names of Lunite's files end in `.lit`.**
  - **The name of a precompiled chunk's file ends in `.litc`,** as a file that PUC-Rio's `luac`
    compiled is often named `.luac`. No command writes such a file, and `package.path` names none by
    default. Lunite tells a chunk from source text by its first byte, never by its file's name.
  - The agent chose the rest:
    - **`package.path`** is `./?.lit;./?/init.lit` by default, and doesn't fall back to `.lua`. A
      script or a host that wants another extension sets the path.
    - **A script crate's files** are `src/init.lit`, its root module, `src/main.lit`, its program,
      and the other `.lit` files under `src/`. A `.lua` file there isn't a module.
    - **Later tasks** look for `.lit` files too: `lunite test`, the commands that check code, and
      declaration files, such as `types/game.d.lit`.
    - **A file that is named is read,** whatever its extension: `lunite run`, `lunite parse`,
      `loadfile`, and `dofile` don't look at it.
    - **The twins stay `.lua`,** since they are Lua, and so do the outputs recorded from them, byte
      for byte. A runner reads each `.lua` in a recorded output as `.lit` before it compares, with
      `expected_from_twin` in `lunite-testkit`. The two extensions have the same length, so no
      position, length, or counted byte differs.
    - **Finished records and tasks keep the names they were written with.** Where one names a Lunite
      script as `.lua`, the file is now `.lit`.
- **Consequences:**
  - Good: a file's name says which language it holds, and Lua tools leave Lunite's files alone.
  - Good: `require` can't load a Lua 5.5 module by mistake from the script's own folder, as ADR-0070
    already kept it from doing in the folders of a Lua installation.
  - Good: no recorded output changed, and neither did any stored collection log, so the rename is
    known to change nothing else about how the scripts run.
  - Bad: a script that requires `.lua` modules by the default path stops finding them, until its
    files are renamed or it sets `package.path`. The `module 'x' not found` message lists the `.lit`
    files it tried.
  - Bad: editors don't know the extension. On 2026-12-22, GitHub's list of languages, Linguist, had
    no entry for it, so `.gitattributes` asks GitHub to highlight `.lit` files as Lua.
  - Bad: Microsoft Reader, an e-book program that Microsoft has ended, used `.lit` for its books, so
    a computer may show Lunite's files as e-books.
- **Alternatives considered:**
  - Keeping `.lua`: editors highlight it, but every Lua tool would misread the files.
  - `.lit` first and `.lua` as a fallback in `package.path`: old scripts keep working, but a Lua
    module that the path reaches would load as Lunite, and fail or, worse, run with other results.
  - Recording the twins' output with `.lit` already in it: the runners would compare plain bytes,
    but the files would no longer hold what PUC-Rio printed.
  - `.luac` for precompiled chunks, as the tests named them: it reads as PUC-Rio's format, which
    Lunite doesn't load (ADR-0010).
- **Revisit when:** a user reports that another program takes over `.lit` files on a common system.

## ADR-0093 — Make Lunite a language for AI coding agents

- **Status:** Accepted
- **Date:** 2026-12-25
- **Context:**
  - ADR-0001 branched Lunite from Lua 5.5, and ADR-0023 and ADR-0025 gave it Python's operators,
    indexes, and collections, so that people who know either language could read it. ADR-0083 and
    ADR-0085 then added help for people and agents who bring habits from both.
  - On 2026-12-25 the owner changed the goal: the language is to be optimized for AI coding agents,
    its likeness to Lua and Python no longer matters, and neither does how hard it is for a person
    to learn.
  - No release has shipped the language. Version 0.1.0 only reserved the crates' names (ADR-0052),
    so a change of syntax breaks no user's script.
- **Decision** (the owner's on 2026-12-25):
  - **Coding agents are the language's users.** Where a choice helps agents and costs people, agents
    win.
  - **Code is optimized for tokens,** the pieces of text that a language model reads and writes, to
    minimize an agent's effort.
  - **Likeness to Lua or Python is no longer a goal.** Either one's form stays only where it is the
    best one for agents.
  - **Any AI model can get what it needs from Lunite itself** to use the language well.
- **Consequences:**
  - Good: syntax, library, errors, and tools can be judged by one question: what does a finished,
    correct task cost an agent?
  - Bad: a person who reviews an agent's code gets less help from the language.
  - Bad: each change of syntax also changes the parser, the scripts, the pages in the binary, and
    the documents.
  - Follow-up: ADR-0094 gives the syntax, ADR-0095 says how a model learns it, and M7 builds both.
- **Alternatives considered:** none: the owner set the goal.
- **Revisit when:** people, and not agents, turn out to write most Lunite code.

## ADR-0094 — Replace the syntax with a dense one made of constructs that models know

- **Status:** Accepted; ADR-0106 keeps it after the test with real models, and settles its details
- **Date:** 2026-12-25
- **Context:**
  - ADR-0093 makes agents the language's users. An agent's cost for a task has three parts: what it
    reads to learn the language, the code it reads and writes, and each retry after a mistake.
  - On 2026-12-25 the agent wrote six small programs in today's Lunite, in Python, and in candidate
    syntaxes, and counted their tokens with two of OpenAI's public vocabularies, `o200k_base` and
    `cl100k_base`. The programs are a word count, a cache, a path search, a JSON encoder, an order
    summary, and a game loop. The two vocabularies agree within two percentage points:

    | Version | Tokens (`o200k_base`) | Against today's |
    | :- | -: | -: |
    | Today's syntax | 1,538 | |
    | The same, with symbols for keywords and no indentation | 1,302 | −15% |
    | The same, with no optional spaces or indentation | 1,257 | −18% |
    | The proposed syntax, with today's libraries | 1,069 | −30% |
    | Python | 1,060 | −31% |
    | The proposed syntax, with no optional spaces | 937 | −39% |
    | The proposed syntax, with a denser library | 809 | −47% |

  - One program flatters the denser library: a built-in JSON encoder replaces the whole program.
    Without that program, the denser library saves 40%, and Python 22%.
  - `function`, `return`, `end`, and `then` are one token each, as `@` and `}` are, so a shorter
    keyword saves nothing. Neither does a shorter name: `customer` and `cust` are one token each.
    Savings come from leaving out whole tokens.
  - Braces with no indentation cost the least: 1,069 tokens, against 1,103 for indentation alone,
    1,107 for `do` and `end`, and 1,145 for indented braces.
  - Not measured: the vocabularies of other companies' models, Claude's included, and how often a
    model gets each syntax right. No version in a proposed syntax has run, because nothing parses it
    yet.
- **Decision** (the owner accepted the agent's proposal as the direction on 2026-12-25):
  - **Leave out ceremony, and keep words.** Every construct is one that models already write in a
    widely used language, in its cheapest form. No keyword becomes a symbol to look shorter.
  - **The syntax:**
    - Blocks are `{ }`, a new line or `;` ends a statement, and `then`, `do`, `end`, and `local` are
      gone.
    - `fn name(a, b = 1) { }` declares a function, `fn(x) x * 2` is one as a value, and the last
      expression of a body is its result.
    - A map is `{name: "Ada", age: 36}`, and every string interpolates: `"order {i}"`.
    - `a ?? b` gives a default for `nil`, and `a?.b` and `a?[i]` stop at `nil`.
    - Assignments, parameters, and `for` take values apart: `for i, {customer, items} in …`.
    - `match`, comprehensions, and compound assignment join the language.
    - `type Point(x, y) { fn len() … }` declares a type, whose methods name its fields directly.
    - `.` calls methods too, and `:` no longer does.
  - **The library does more in each call:** collections get `sum`, `tally`, `sort` by a key, slices,
    and `enum`, and JSON is built in.
  - **There is one way to write each thing,** and `lunite fmt` prints it without optional spaces, if
    the test below shows that models read and write that form as reliably.
  - **What runs the code stays:** the bytecode, the VM, the heap, the limits, the embedding API, and
    script crates. So do indexes from 0, ranges that stop before their end, and the strict checks.
  - **A test with real models comes before the parser.** It gives several models the same tasks in
    Python, in the proposed syntax, and in variants of it, and compares the tokens each spends until
    a task passes. The results settle the details above.
- **Consequences:**
  - Good: in the six programs, an agent writes and reads 30% fewer tokens than today, and 47% fewer
    with the denser library.
  - Good: about 40,000 lines of the VM and the standard library keep working.
  - Bad: the parser (`lunite-syntax`, 11,900 lines, and 9,500 of tests) is largely rewritten, much
    of the compiler changes, and so do 37 conformance and extension scripts and at least 1,500
    pieces of Lunite code inside 81 Rust files, most of them tests.
  - Bad: `.` calls both a function that a table holds, as in `math.max(1, 2)`, and a method, as in
    `xs.append(1)`. Only the second passes the value before the dot, and the compiler can't tell
    them apart, so the VM needs an instruction that decides as it runs.
  - Bad: the syntax alone only matches Python, which models know without reading anything. Lunite
    comes out ahead only with the library, a short reference (ADR-0095), and few retries.
  - Bad: a conformance script no longer looks like its Lua twin, so checking the pair by eye is
    harder. The twins' recorded output still checks the behavior that Lunite keeps from Lua.
  - Follow-up: this replaces the syntax in ADR-0023 and ADR-0025, the class syntax that ADR-0007
    proposed, and M8's tasks for compound assignment and classes. M7, which the owner approved on
    2026-12-25, runs the test in M6.3 and builds the syntax after it.
- **Alternatives considered:**
  - A language of symbols, as APL and K are: replacing the keywords alone saved less than removing
    spaces did. Operators that each do more might save further, but models have seen little such
    code, and each mistake costs a retry. The test can include one.
  - Python's syntax: nothing to learn, and as cheap as the proposed syntax without its library, but
    an agent would expect all of Python, and Lunite would differ in ways that raise no error.
  - Today's syntax with a denser library: far less work, but it keeps the cost of `then`, `end`,
    `local`, and indentation.
- **Revisit when:** the test shows a model spending more tokens on a finished task in this syntax
  than in Python, with the reference counted.

## ADR-0095 — Teach the language to any model from the binary, in as few tokens as possible

- **Status:** Accepted; ADR-0104 adds the server of tools that this record left for later, and
  ADR-0106 sets the limit on its reference at 4,200 bytes
- **Date:** 2026-12-25
- **Context:**
  - No model has seen the new syntax in its training, so each session must read about it first.
    ADR-0093 asks that any model can get what it needs from Lunite itself.
  - `lunite primer` (M5.7) is 4,384 tokens of `o200k_base`, and it explains Lunite by how it
    differs from Lua and Python. The language spec is 14,840 tokens, and the library's 27,068.
  - ADR-0094's programs save 251 tokens of Python's 1,060. At that rate, a reference of 4,384
    tokens pays for itself after about 18,500 tokens of Python, and one of 1,500 after about 6,300.
  - The one runtime error measured took 48 tokens as text and 75 as JSON.
- **Decision** (the owner accepted the agent's proposal on 2026-12-25):
  - **`lunite primer` prints a reference of at most 1,500 tokens:** the grammar, the rules a model
    would guess wrong, and short examples that the tests run. It compares Lunite with no other
    language.
  - **An agent asks for the rest by name.** `lunite api` lists the library's modules, and
    `lunite api list.sort` prints one signature and one example. Both cover a host's own functions,
    from the description it gives (M3.3).
  - **`lunite outline <file>` prints a file's signatures without its bodies,** so that an agent
    reads a large file in few tokens.
  - **Each error says what to write instead,** in the fewest tokens, and `--fix` applies each fix
    that is certain. A form from another language, such as `elif` or `def`, gets such a fix.
  - **Nothing depends on one company's model.** The output is plain text on standard output, and
    `lunite new` writes an `AGENTS.md` that names these commands.
- **Consequences:**
  - Good: an agent starts with a small, exact reference, and pays for details only when it needs
    them.
  - Good: hints, `explain`, JSON errors, and the traceback (M5) carry over.
  - Bad: 1,500 tokens leave out most of the library, so an agent must know to ask for it.
  - Bad: the page of M5.7 is rewritten. Its command and the way its examples are tested stay.
  - Follow-up: M7.6 builds the reference, `api`, and `outline`, and M7.7 the errors, `--fix`, and
    `AGENTS.md`. The count of tokens needs a vocabulary, which is a third party's file, so the check
    in CI limits bytes instead.
- **Alternatives considered:**
  - A server of tools for agents, such as one for the Model Context Protocol (MCP): some agents
    would find the commands by themselves, but it reaches only those that support it. It can come
    later, on top of the same output.
  - The whole specification in one file: complete, but it costs ten times as much in every session.
- **Revisit when:** ADR-0094's test shows that models fail for lack of a rule that the reference
  leaves out.

## ADR-0096 — Drop the tools for Lua's comments and positions

- **Status:** Accepted
- **Date:** 2026-12-25
- **Context:**
  - ADR-0093 makes coding agents the language's users and ends likeness to Lua as a goal, and
    ADR-0094 replaces the syntax, so Lunite will read no Lua code.
  - A task of M12 would have read types from LuaCATS comments, such as `---@param`, which ADR-0006
    kept for code ported from Lua 5.5.
  - A task of M13 would have warned about calls that are right in Lua, whose positions count from 1,
    and mean something else in Lunite, such as `s:sub(1, j)`. The owner asked for it on 2026-12-21
    as one of seven improvements for coding agents, because a model that knows Lua may bring the
    habit along.
  - Neither task was started.
- **Decision** (the owner's on 2026-12-25): drop both tasks. Types are written inline only, and no
  lint rule looks for positions that count from 1.
- **Consequences:**
  - Good: the type checker reads one form of annotation, and the linter has seven rules fewer to
    build, document, and test.
  - Bad: a model that counts from 1 out of habit gets a wrong result with no warning, because such a
    call raises no error.
  - The porting rules of M13.2 stay in the plan. This record doesn't decide them.
  - Follow-up: the table of Lua's habits stays in [`specs/lint.md`](specs/lint.md#library-positions)
    until M7.6 rewrites the primer, whose test reads it.
- **Alternatives considered:**
  - Keeping the second for agents alone: its rules find habits from Lua, and the new syntax looks
    less like Lua, so a test with real models should show the need first.
- **Revisit when:** the test of M6.3 or M7.10 shows a model counting positions from 1, or
  expecting a range to hold its end.

## ADR-0097 — Speed up the interpreter before the language changes

- **Status:** Accepted; ADR-0114 moves M17.3 on to M17, with the JIT
- **Date:** 2026-12-25
- **Context:**
  - ADR-0091 put the interpreter's benchmarks and specialized instructions right after the first
    release.
  - On 2026-12-25 the agent timed five small programs on the development machine, with other
    programs running, in a release build and in Python 3.12.3. Each time is the lowest CPU time of
    five runs:

    | Program | Lunite | Python | Ratio |
    | :- | -: | -: | -: |
    | A loop that adds 1, 10,000,000 times | 587 ms | 210 ms | 2.8 |
    | `fib(30)`, recursive | 625 ms | 89 ms | 7.0 |
    | A sieve of the primes below 2,000,000 | 981 ms | 196 ms | 5.0 |
    | Counting 500,000 words in a table | 438 ms | 104 ms | 4.2 |
    | 1,000,000 objects, each made by a method | 1,693 ms | 209 ms | 8.1 |

    Lunite takes 5.1 times as long by geometric mean. It starts faster: an empty script takes
    0.7 ms, and Python 7.5 ms.
  - The cause isn't known. Running the checks for hooks, collections, and finalizers once in 256
    instructions, in place of after each one, saved about 5%, and link-time optimization saved
    nothing. The machine has no profiler.
- **Decision** (the owner accepted the agent's proposal on 2026-12-25):
  - **A profile comes first.** M6.7 finds where the time goes, and fixes what it finds.
  - **M6.8 (benchmarks) and M17.3 (specialized instructions) move ahead of the dense syntax,** to
    M6. This changes their place in ADR-0091.
  - **M11.1, the check of the agreed budgets, stays in M11,** after the first release. The proposal
    didn't name it, and the owner hasn't agreed the budgets.
- **Consequences:**
  - Good: the first release runs scripts faster, and iOS and the web, which never get a JIT, gain
    the most.
  - Good: the work is mostly in the VM, which ADR-0094 keeps, so the new syntax throws little of it
    away.
  - Bad: the dense syntax starts later, unless both are worked on at the same time. Neither depends
    on the other.
  - Bad: M6.8 needs PUC-Rio Lua 5.5.1, which the development machine doesn't have, and M17.3 waits
    for M6.8.
- **Alternatives considered:**
  - Keeping ADR-0091's order: the language comes sooner, but the first release would be several
    times slower than Python.
  - Building the JIT sooner: faster on hot code, but it brings `unsafe`, and does nothing for iOS
    and the web.
- **Revisit when:** the profile of M6.7 shows that the time goes to something that safe Rust can't
  avoid.

## ADR-0098 — Make the standard library read-only

- **Status:** Accepted
- **Date:** 2026-12-25
- **Context:**
  - A script can replace a library function, as in `string.upper = f`, and every other piece of code
    in the same state then calls the replacement. On 2026-12-25, a script did so under
    `lunite run --sandbox`.
  - The script crates of a state share its globals and its libraries
    ([`specs/sandbox.md`](specs/sandbox.md#modules)), so one hostile or careless crate changes what
    every other crate's code does.
  - The compiler and the VM can't rely on `string.upper` being the library's function, so each call
    looks it up again.
  - Lua and Python both allow such changes. Likeness to them is no longer a goal (ADR-0093).
- **Decision** (the owner accepted the agent's proposal, a read-only standard library, on
  2026-12-25):
  - **No script changes the standard library.** A write to one of its tables raises an error that
    names the function or the field.
  - The agent chose the rest, because the first point protects nothing without it:
    - **The same holds for the metatables that the library gives its types,** since those find the
      methods of a string, a list, a tuple, or a set.
    - **The same holds for the globals that name the library,** such as `string` and `print`. A
      script can still give a local the same name.
    - **`rawset` and `load` don't get around it.** A script that its host grants `debug` can, as
      `debug` gets around every other rule of the language.
    - **The settings in `package` stay writable:** `path`, `preload`, `searchers`, and `loaded`,
      except the entries of `loaded` that hold the library, which `require("string")` returns.
    - **The host can still change any of it from Rust,** before or between its calls.
- **Consequences:**
  - Good: a script crate can't change what the library does for other code.
  - Good: an agent that reads `s.upper()` knows what it calls.
  - Good: the compiler can tell that `string.upcase` doesn't exist (ADR-0103), and the VM can keep
    the result of a lookup.
  - Bad: a script can't add a method to every string or list. It writes a function instead.
  - Bad: a test can't replace `os.time` with a function of its own. It passes the clock in, or its
    host gives the state a clock.
  - Bad: this is one more difference from Lua 5.5. No conformance script replaces a library function
    today, but `hostile_sandbox.rs` does, to show that states share nothing.
  - Follow-up: M6.9 builds it. M7 designs the dense syntax with it.
- **Alternatives considered:**
  - A copy of the library for each script crate: a crate could change its own, but each copy costs
    memory and time, and the compiler could still rely on nothing.
  - A setting that a host turns on: most hosts would leave it off, and an agent couldn't tell which
    kind of state its code runs in.
  - A lint rule: it warns the author, and stops nobody.
- **Revisit when:** M6.3 or M7.10 shows models trying to add methods to the library's types and
  failing the task for it.

## ADR-0099 — Give `lunite run` no files and no shell unless a flag grants them

- **Status:** Accepted
- **Date:** 2026-12-25
- **Context:**
  - `lunite run` makes its state with `Options::trusted()`: every library, every file, the shell,
    the environment, and no limits (ADR-0030, ADR-0075), because a person ran their own scripts
    there.
  - Agents now write most of the code (ADR-0093), and often run it before a person has read it. Such
    a script can read any file, a key in the environment included, delete files, and start programs.
  - `--sandbox` takes all of that away at once, and more: `require` finds no file, so a script of
    two files stops with `module 'util' not found`. No flag grants one folder.
- **Decision** (the owner accepted the agent's proposal on 2026-12-25):
  - **`lunite run` is safe by default.** A script gets no files, no shell, and no environment
    variables, and runs within the finite limits of `Limits::default()`.
  - **Each flag grants one thing:** `--read <dir>` lets the script read the files in a folder, and
    `--write <dir>` read and change them. Each may be given more than once.
  - **One flag grants everything,** as `run` does today, for a script its user trusts. The agent
    proposes the name `--trust`.
  - **An error that a missing grant causes names the flag that grants it,** so that an agent can ask
    its user for that flag alone.
  - `--sandbox` stays, and changes nothing that the default doesn't already do.
  - What a script gets without any flag beyond this, such as the modules in its own folder, is
    settled with the owner before M6.11 starts.
- **Consequences:**
  - Good: the shortest command is the safe one, for a person and for an agent.
  - Good: a user sees in the command line what a script can reach.
  - Bad: every script that opens a file needs a flag, and existing commands that relied on full
    access stop working.
  - Bad: a script that runs past the default limit stops, and its user raises the limit with
    `--instructions` or `--memory`.
  - Bad: `lunite run` no longer grants what PUC-Rio's `lua` grants.
  - Follow-up: M6.11 builds it. `Options::trusted()` and `Options::default()` stay as they are.
- **Alternatives considered:**
  - Keeping full access, with `--sandbox` for careful users: an agent types the shortest command, so
    the careful one is the one it leaves out.
  - Asking the user at each access, as some runtimes do: an agent has no one at the terminal to
    answer.
- **Revisit when:** M7.10 shows agents passing `--trust` by habit, which would mean that the narrow
  flags don't cover what tasks need.

## ADR-0100 — Limit a script's output, and let the host check on a running script

- **Status:** Accepted
- **Date:** 2026-12-25
- **Context:**
  - What a script prints counts against no limit. On 2026-12-25, a script under
    `lunite run --sandbox` printed 20 GB in less than 20 s, within every default limit. That fills a
    host's log, or an agent's context.
  - A host can stop a script by its count of instructions, by breaking from its output sink
    (ADR-0079), or by running it as a task in small slices (ADR-0037). It can't stop one after a set
    time, or from another thread. ADR-0079 left that for when a host needs it.
  - ADR-0030 turned down a limit on time, because the clock differs between runs and machines, and
    a script must behave the same on every run (ADR-0018).
- **Decision** (the owner accepted the agent's proposal, a limit on output and one on running time,
  on 2026-12-25):
  - **`Limits` gains a limit on output,** in bytes for each call from the host, on by default. It
    stops a script as the memory and instruction limits do, and no `pcall` catches it.
  - **A host can stop a running script,** after a set time or from another thread.
  - **`lunite run` gains a flag for each:** `--output <bytes>` and `--timeout <seconds>`.
  - The agent chose the rest:
    - **The limit counts every byte that leaves the state through a library:** what goes to the
      output and error sinks, and what a script writes to a file, so a script that may write to a
      folder can't fill the disk.
    - **The VM calls a closure of the host's at points that the count of instructions fixes.** The
      closure returns a `ControlFlow`, as an output sink does, and breaking stops the script with
      `Error::Stopped`. The closure can read a clock, or a flag that another thread sets, so no
      Lunite crate starts a thread.
    - **No time limit is on by default.** A script that nothing stops still gives the same result
      on every run, as ADR-0030 asks.
- **Consequences:**
  - Good: a default state is bounded in memory, work, and output.
  - Good: a server can end a script when its client leaves or its time is up.
  - Bad: a script that prints more than the default on purpose needs a higher limit.
  - Bad: the closure runs between instructions, so a library call that is running ends first. The
    instruction limit bounds how much work one call can do.
  - Bad: a script stopped by the clock stops at a different place on each run.
  - Follow-up: M6.10 builds both. The owner agrees the default number of bytes first.
- **Alternatives considered:**
  - Counting a work unit for each byte printed: no new limit, but 1,000,000,000 bytes is still far
    too much output.
  - Leaving output to the host's sink, which can break today: every host would write the same
    counter, and most would forget.
  - A handle with a flag that the VM reads: enough for another thread, but a time limit would then
    need a thread of its own.
- **Revisit when:** a benchmark shows the closure's checks costing more than 1% of the run time, or
  a host needs to stop a library call halfway.

## ADR-0101 — Give a script crate only the permissions it declares and its host approves

- **Status:** Accepted
- **Date:** 2026-12-25
- **Context:**
  - Every script crate in a state can use every library that the host grants the state
    ([`specs/sandbox.md`](specs/sandbox.md#modules)). A host that needs files for its own script
    gives them to each crate that script depends on, and to all that those depend on.
  - Agents add dependencies often, and a package that turns hostile is a common way to attack a
    project.
  - The VM knows which crate a function belongs to: `require` already uses it to find a crate's own
    modules (`Owner`, M4.4).
  - A crate can be handed a function that it can't reach itself, as the sandbox spec says of
    `require`, so a check of the caller alone isn't enough.
- **Decision** (the owner accepted the agent's proposal on 2026-12-25):
  - **A script crate declares what it needs,** such as files or the shell, in
    `[package.metadata.lunite]` in its `Cargo.toml`.
  - **The host approves it for each crate.** A crate gets what it declares, its host approves, and
    the state itself is granted, and nothing else. A crate that declares nothing gets none of it.
  - The names of the permissions, how `lunite run` approves them, and how the VM enforces them are
    settled with the owner before M9.1 starts.
- **Consequences:**
  - Good: a JSON parser that suddenly asks for files shows it in its `Cargo.toml`, where a reviewer
    sees it.
  - Good: the script crates of a state, which share everything today, gain a boundary.
  - Bad: it adds a key to a file format and a check to each function that reaches outside the state.
  - Bad: it doesn't isolate crates in other ways. They still share memory and limits, and one crate
    can ask another, which has a permission, to use it. A host that runs a crate it doesn't trust
    at all gives it a state of its own.
  - Bad: it covers a crate's Lunite modules only. Its Rust code, and its build script, do what any
    Rust code can.
  - Follow-up: M9.1 and M9.2 build it, after ADR-0098, without which a crate could replace a
    library function that another crate calls.
- **Alternatives considered:**
  - A state for each crate: complete isolation, but crates could no longer share tables and
    functions.
  - Trusting what crates.io publishes: nobody reviews a crate before it is published.
- **Revisit when:** a published script crate needs a permission that the declared names can't
  express.

## ADR-0102 — Turn the JIT on only in a state whose host trusts its scripts

- **Status:** Accepted; how the JIT is built still waits for ADR-0012 and ADR-0013, both proposed,
  and ADR-0114 has the owner decide on them from M6.8's measurements, without waiting for M17.3
- **Date:** 2026-12-25
- **Context:**
  - Every line of Lunite is safe Rust today. The JIT would hold its only `unsafe` code (ADR-0013),
    and the Rust compiler can't check the machine code it makes.
  - [`specs/jit.md`](specs/jit.md#modes) turned the JIT on by default in every state, once a host
    builds `lunite` with the `jit` feature (ADR-0022).
  - A mistake in a JIT is a common way out of a sandbox, because the script chooses what gets
    compiled.
- **Decision** (the owner accepted the agent's proposal on 2026-12-25):
  - **A state made with `Options::default()` runs interpreted,** also with the `jit` feature on.
  - **`Options::trusted()` turns the JIT on** where the feature is on and the target has one. A host
    can set `Options::jit` in either kind of state.
  - **The owner decides on ADR-0012 and ADR-0013 with the interpreter's speed measured,** after
    M17.3, so M17.2 waits for it.
- **Consequences:**
  - Good: a host that sets nothing runs code it doesn't trust with no `unsafe` code of Lunite's.
  - Good: if the interpreter gets fast enough, the JIT may not be worth its risk, and the owner
    decides that with numbers.
  - Bad: a script that isn't trusted runs at the interpreter's speed.
  - Follow-up: M17.4 and M18.5 set the defaults, and M17.8 gives `lunite run` the JIT with `--trust`
    or `--jit`.
- **Alternatives considered:**
  - The JIT on everywhere: faster for every script, but its risk falls on the scripts most likely to
    be hostile.
  - Dropping the JIT now: no `unsafe` code ever, but nobody has measured what the interpreter can
    reach.
- **Revisit when:** a host asks for compiled speed in scripts it doesn't trust, and accepts the
  risk.

## ADR-0103 — Report every wrong name in a chunk before it runs

- **Status:** Accepted
- **Date:** 2026-12-25
- **Context:**
  - An agent pays for each run of its code. On 2026-12-25, a script with three wrong names,
    `xs:push`, `lenght`, and `string.upcase`, stopped at the first, so finding all three takes three
    runs. A file with three syntax errors showed one under `lunite run`, though the parser finds all
    three.
  - M8.3 makes a read of an undeclared name an error before the chunk runs (ADR-0086, ADR-0088). It
    doesn't say how many it reports, and it doesn't cover a field of a library, such as
    `string.upcase`.
  - ADR-0098 makes the library read-only, so the compiler can know what it holds.
- **Decision** (the owner accepted the agent's proposal on 2026-12-25):
  - **A chunk that doesn't compile reports all of its errors,** up to a fixed number: every syntax
    error, or else every wrong name.
  - **A call of a library function that doesn't exist is one of them,** with the closest name as its
    hint. The agent chose to check only a call written with the library's name, as in
    `string.upcase(s)`. Reading a field without calling it stays allowed, so a script can test
    whether a function exists.
  - The first error keeps PUC-Rio's message where Lunite shares it, because `load` returns that one.
- **Consequences:**
  - Good: an agent fixes every wrong name after one run.
  - Good: it needs no type checker, so it comes before the first release. `lunite check` (M12.10)
    comes after it.
  - Bad: a method called on a value, such as `xs.push(4)`, is still found only as it runs, because
    the compiler doesn't know the type of `xs`.
  - Follow-up: M8.4 builds it, after M8.3.
- **Alternatives considered:**
  - Waiting for the type checker: it finds more, but it comes after the first release, and it is a
    separate command that an agent must know to run.
  - Checking every field that is read: it would refuse a script that asks whether a function exists.
- **Revisit when:** M7.10 shows models spending retries on a kind of mistake that the compiler
  could have named.

## ADR-0104 — Serve three tools over the Model Context Protocol, from the `lunite` binary

- **Status:** Accepted
- **Date:** 2026-12-25
- **Context:**
  - The Model Context Protocol (MCP) is how many AI applications give a model tools: a client, such
    as a chat application or an editor, starts a server, and the model calls the server's tools.
  - An agent with a shell can already use every `lunite` command. An agent without one, as in some
    chat applications, can't run Lunite at all.
  - Many clients put the description of every tool into each session, so each tool costs tokens even
    when nobody calls it. A command costs none until it is used.
  - ADR-0095 left such a server for later, to be built on the output of the commands.
  - The [specification](https://modelcontextprotocol.io/specification/latest) still changes. Its
    revision of 2026-07-28 has no `initialize` handshake, which earlier revisions start with. Each
    message is one line of JSON-RPC (a format for calls written in JSON), where the editor protocols
    of ADR-0015 put a `Content-Length` header before each message.
- **Decision** (the owner accepted the agent's proposal on 2026-12-25):
  - **`lunite mcp` serves MCP** over standard input and output. It opens no network port, and it
    uses `lunite-json` and no third-party code.
  - **It has three tools:** `run` runs a script, `check` reports a script's mistakes without running
    it, and `docs` gives the reference or the entry of one library function. Each gives the text
    that the matching command prints.
  - **It is safe by default.** A script gets no files, no shell, and no environment variables. The
    person who starts the server can grant folders, and a tool call can't.
  - **Memory, work, output, and time are always limited.**
  - **The command line stays the main way to use Lunite,** and the language gets no library for
    MCP. A host that wants scripts to reach a server gives them functions of its own.
  - The agent chose the rest:
    - **Each call runs in a new state,** so nothing that one script leaves behind reaches the next.
    - **A script never reaches the server's own standard input or output,** which carry the
      protocol. The server collects what the script prints, and gives it no input.
    - **No flag grants a script the shell,** not even `--trust`, which `lunite mcp` doesn't take. It
      doesn't read `LUNITE_INIT` either.
    - **The server handles one request at a time,** because no Lunite crate starts a thread. It
      reads a client's cancellation only after the running script ends, and the time limit bounds
      that wait.
- **Consequences:**
  - Good: an agent without a shell can run Lunite code, for example to filter data in one script
    instead of many tool calls.
  - Good: the tools reuse the commands' output, so there is one behavior to build and test.
  - Bad: the protocol changes, so the server needs upkeep that the commands don't.
  - Bad: messages from a client are one more input that can be hostile, so the server needs tests
    with hostile input, and a fuzz target.
  - Bad: a script stopped by the time limit can stop at a different place on each run.
  - Follow-up: M7.8 builds the server. M7.10 measures what it costs an agent, compared with the
    shell. M15.1 adds the header of the editor protocols to the same code for messages.
- **Alternatives considered:**
  - No server: nothing to keep up, but agents without a shell are left out.
  - One tool for each command: complete, but the descriptions would cost every session tokens for
    commands that are rarely called.
  - A server over HTTP: it could serve several people at once, but it opens a port, and needs
    authentication and encryption, which Rust's standard library doesn't have.
  - A library for MCP in the language: it would give a script a way out of the sandbox.
- **Revisit when:** M7.10 shows that agents with a shell also spend fewer tokens through the
  server, or a revision of the protocol can't be served over standard input and output.

## ADR-0105 — Teach coding agents Lunite with an Agent Skill, kept in this repository

- **Status:** Accepted
- **Date:** 2026-12-26
- **Context:**
  - An Agent Skill is a folder with a `SKILL.md` file: a name, a description, and instructions. A
    coding agent keeps the description of each installed skill in view, and reads the rest only
    when a task matches it. The [format](https://agentskills.io/specification) is open, and several
    companies' agents read it. New languages such as Mojo and MoonBit publish one.
  - No model's training holds much Lunite, so an agent that isn't told otherwise writes Lua or
    Python from memory. Some of that runs in Lunite without an error and gives a wrong result.
  - ADR-0095 (teach the language from the binary, in as few tokens as possible) puts the reference
    in the `lunite` command. That helps only an agent that already knows to run `lunite primer`,
    and that has the command.
- **Decision** (the owner asked for a skill like those of other new languages on 2026-12-26; the
  agent chose how to build it):
  - **`skills/lunite/` holds one skill, `lunite`.** `SKILL.md` gives the order to work in, the
    mistakes that run without an error, and a whole script, in at most 8,000 bytes. Two more
    pages, which an agent reads only when it needs them, list the library and show how a Rust
    program runs Lunite.
  - **The binary stays the authority.** The skill sends an agent to `lunite primer` before its first
    script, and says that the installed command is right where the two differ.
  - **Tests run what the skill says,** as they do for the pages in the binary (ADR-0085).
  - **`.claude-plugin/marketplace.json` lets Claude Code install it** from this repository. It
    names only the skill's folder, so nothing else in the repository goes along. Any other agent
    that reads the format takes a copy of the folder.
- **Consequences:**
  - Good: an agent learns that the primer exists, and learns to install the command, from the skill
    alone.
  - Good: the skill needs no model of one company, because the format is open and the pages are
    plain Markdown.
  - Bad: the skill repeats part of the primer, so a change to the language can change both. The
    tests fail until the skill agrees.
  - Bad: a copy that someone installed doesn't change with the command, so an old copy can teach
    syntax that a newer command refuses. That is why the skill says that the command is right.
  - Follow-up: M7.5 converts the skill to the dense syntax, M7.6 shortens it once the reference
    and `lunite api` exist, and M7.7 decides whether the `AGENTS.md` of `lunite new` names it.
- **Alternatives considered:**
  - Only the binary, as ADR-0095 has it: nothing to keep in agreement, but an agent has to be told
    that the command exists.
  - A `lunite skill` command that writes the folder: it would always match the binary, but an agent
    without the command couldn't get it. It can still be added.
  - A repository of its own for the skill: a shorter address, but a change to the language and to
    the skill could no longer be one commit, and this repository's tests couldn't check it.
  - Telling users to install it with the third-party `skills` command from npm: it covers many
    agents at once, but `.claude/rules/dependencies.md` allows no instructions that install
    third-party code.
- **Revisit when:** a test with models finds that agents with the skill spend as many tokens and
  retries as those that have only the binary, or an agent that people use for Lunite stops reading
  the format.

## ADR-0106 — Go on with the dense syntax, though each model tested costs less in Python

- **Status:** Accepted
- **Date:** 2026-12-27
- **Context:**
  - ADR-0093 makes AI coding agents the language's users, and judges it by what a finished, correct
    task costs one. ADR-0094 accepted a denser syntax to lower that cost. It asks for a test with
    real models before the parser changes, and for a new look if a model spends more tokens on a
    finished task in that syntax than in Python.
  - M6.3 ran the test on 2026-12-27. Seven models of five makers did eight tasks, each with a
    hidden check, in eight forms: Python, a Python without the parts that Lunite would lack (the
    Python subset), Lua 5.5, today's syntax, the dense syntax, and three variants of it. The compact
    variant drops optional spaces, the indented one has indentation in place of braces, and the
    third has symbols for common words. Two of the models skipped the variants.
    [`experiments/tasks/`](../experiments/tasks/README.md) holds the method, every answer, and every
    count.
  - This table gives the tokens for each finished task, with the page that teaches a form read once
    for each task, and how many tasks were finished:

    | Model | Python | Python subset | Lua 5.5 | Today's syntax | Dense | Compact | Indented | Symbols |
    | :- | -: | -: | -: | -: | -: | -: | -: | -: |
    | Claude Opus 5.6 | 2,291 (16 of 16) | 2,493 (16 of 16) | 2,933 (16 of 16) | 5,094 (16 of 16) | 5,301 (16 of 16) | 5,691 (16 of 16) | 5,494 (16 of 16) | 5,681 (16 of 16) |
    | Claude Haiku 5.5 | 6,983 (24 of 24) | 10,871 (24 of 24) | 16,274 (23 of 24) | 19,351 (24 of 24) | 22,921 (24 of 24) | 26,240 (24 of 24) | 25,579 (23 of 24) | 24,800 (24 of 24) |
    | GPT-6.2 Sol | 1,380 (16 of 16) | 1,533 (16 of 16) | 2,537 (16 of 16) | 3,141 (16 of 16) | 3,445 (16 of 16) | 2,957 (16 of 16) | 3,032 (16 of 16) | 3,944 (16 of 16) |
    | GPT-6 Luna | 2,716 (24 of 24) | 3,879 (22 of 24) | 6,451 (20 of 24) | 16,831 (13 of 24) | 9,675 (17 of 24) | 10,161 (15 of 24) | 14,430 (12 of 24) | 10,885 (16 of 24) |
    | Gemini 4 Hydrogen | 9,608 (16 of 16) | 9,670 (16 of 16) | 12,792 (16 of 16) | 16,389 (16 of 16) | 15,755 (16 of 16) | 15,700 (16 of 16) | 15,746 (16 of 16) | 16,361 (16 of 16) |
    | Kimi K3.1 Pro | 3,112 (16 of 16) | 3,568 (16 of 16) | 6,464 (16 of 16) | 8,198 (16 of 16) | 8,543 (16 of 16) | — | — | — |
    | MAI Code 2 | 2,853 (16 of 16) | 2,458 (16 of 16) | 6,592 (16 of 16) | 7,208 (16 of 16) | 6,428 (16 of 16) | — | — | — |

  - The owner decides by the count for one session of all eight tasks, in which a model reads the
    page once. This table gives the price of such a session, against the same one in Python:

    | Model | Python | Python subset | Lua 5.5 | Today's syntax | Dense | Compact | Indented | Symbols |
    | :- | -: | -: | -: | -: | -: | -: | -: | -: |
    | Claude Opus 5.6 | 1.00 | 1.06 | 1.30 | 1.49 | 1.65 | 1.67 | 1.74 | 1.78 |
    | Claude Haiku 5.5 | 1.00 | 1.27 | 1.73 | 2.44 | 2.60 | 2.90 | 2.62 | 2.79 |
    | GPT-6.2 Sol | 1.00 | 1.09 | 1.73 | 1.31 | 1.45 | 1.20 | 1.20 | 1.63 |
    | GPT-6 Luna | 1.00 | 1.29 | 2.04 | 2.90 | 2.03 | 1.84 | 2.15 | 2.14 |
    | Gemini 4 Hydrogen | 1.00 | 1.00 | 1.32 | 1.55 | 1.50 | 1.49 | 1.49 | 1.56 |
    | Kimi K3.1 Pro | 1.00 | 1.15 | 1.90 | 2.10 | 2.19 | — | — | — |
    | MAI Code 2 | 1.00 | 0.87 | 2.17 | 2.06 | 1.77 | — | — | — |
    | Median | 1.00 | 1.09 | 1.73 | 2.06 | 1.77 | 1.67 | 1.74 | 1.78 |

  - **Python beat the dense syntax, for every model.** A session costs 1.45 to 2.60 times as much in
    the dense syntax. Counted in tokens, it takes 1.50 to 3.04 times as many. No variant changes the
    result, and neither does a lower effort or a real session of all eight tasks in one
    conversation. For each model, at least 95% of 2,000 sessions drawn at random from the tasks cost
    more in the dense syntax than in Python. Each task ran only two or three times for each model
    and form, so a difference of 10% between two forms means little.
  - **Shorter programs hardly lowered the price.** The dense solutions are 32% shorter than those in
    today's syntax, but a session costs 0.70 to 1.10 times as much, with a median of 1.04. A model
    thinks longer before it writes a language that it has never seen: for five models, that is more
    than half of the difference from Python. The two smallest models also fail more. Luna finished
    17 of 24 tasks in the dense syntax, 13 in today's, and all 24 in Python. A better page wouldn't
    be enough: if every first answer had passed, the dense syntax would still have cost 1.14 to 1.65
    times as much as Python for the six models whose answers can be counted one by one.
  - **Python without the parts that Lunite would lack came closest,** at 0.87 to 1.29 times the
    price of Python.
  - On 2026-12-27 the agent gave the owner four ways to go on: a limited Python, which it
    recommended, today's syntax, Lua 5.5, and the dense syntax.
- **Decision** (the owner chose the last of the four on 2026-12-27):
  - **Lunite goes on with the dense syntax of ADR-0094.** M7.1 to M7.10, and every task that
    depends on one of them, stay as planned and in the same order. The overview's goals stay too.
  - **It keeps its braces, its words, and its optional spaces,** because no variant was better for
    every model. ADR-0094 has `lunite fmt` leave out the optional spaces if the test shows that
    models handle that form as reliably. It doesn't show that: Luna finished 15 of 24 tasks in it,
    against 17 with the spaces. So `lunite fmt` writes them.
  - **`max`, `min`, and `sum` are functions, and no longer methods,** because 25 of the 416 first
    answers in the dense forms called them so. Each takes a collection, and `max` and `min` also
    take two or more values. Of the saved answers, 10 that had failed pass with these functions, and
    none that had passed fails.
  - **Named arguments, `{a, b}` as a map, and `def` stay errors.** Apart from 17 answers that were
    whole programs in Python, the first answers held no named argument, no such map, and one `def`.
  - **Two more mistakes get an error that says what to write:** a function with more parameters than
    `sort` gives it, and a field that a type's first line doesn't name.
  - **Six details that the grammar left open are settled as M6.2's translator has them,** and
    [`specs/dense.md`](specs/dense.md) now states them. No answer depends on one:
    - `type` gives `"type"` for a type, and `"null"` for `json.null`.
    - A type prints as `type Vec`.
    - `list`, `tuple`, `set`, and `join` refuse a map.
    - An empty map with a metatable is true, unless the metatable's `__bool` says otherwise.
    - `setmetatable` reads the metatable once, so a later change to it has no effect.
    - An operator asks only the type on its left, apart from `==` and `in`.
  - **The 1,500 tokens of ADR-0095 stand for 4,200 bytes,** which a check in CI can count. The page
    that the models read has 1,483 tokens in 4,149 bytes.
- **Consequences:**
  - Good: the grammar, the library's design, and a translator with tests for both exist, and M7.1
    to M7.4 build from them.
  - Good: programs get shorter. This test's solutions are 32% shorter than in today's syntax, and 8%
    shorter than in Python. That is worth more in a large project than in these tasks of one file,
    because an agent reads more code there than it writes.
  - Good: the median price of a session falls from 2.06 times Python's, in today's syntax, to 1.77.
    It falls for three of the seven models: Luna, Gemini, and MAI Code 2.
  - Bad: goal 12 of the overview, fewer tokens for a task than in Python, isn't met by any model of
    the test.
  - Bad: for the other four models, a session costs up to 10% more than in today's syntax, and
    M7.1 to M7.5 change the parser, the library, and every script.
  - Bad: the smallest models fail more often than in Python, so an agent that runs on one needs more
    tries, or doesn't finish.
  - Bad: a better page and better errors can take away only a part of the difference. For five of
    the seven models, more than half of it is what the model thinks before it writes a language that
    it has never seen.
  - Follow-up: M7.1 to M7.5 build the syntax and its library with the details above. M7.6 keeps
    its page within the limit, and M7.7 gives the mistakes that the test recorded an error that
    corrects them. M7.10 repeats the test with the finished binary, and the owner decides from it
    whether the first release goes ahead.
- **Alternatives considered:**
  - **A limited Python,** which the agent recommended: a subset of Python 3.12 with Python's
    meaning, as the test used it. Every model already writes it, and needs one paragraph on what is
    missing. It is the most work of the four options: strings of characters and not bytes,
    exceptions as classes, named arguments, and a matcher for `re`. Python's own price is then the
    best that Lunite can reach, so goal 12 would have to go.
    [Monty](https://pydantic.dev/docs/monty/), by Pydantic, already runs more of Python in Rust, for
    the same users.
  - **Today's syntax:** it costs 1.31 to 2.90 times as much as Python, and Luna finished only 13 of
    24 tasks. It needs no new parser, and nothing that is built has to change.
  - **Lua 5.5, as PUC-Rio runs it:** it costs 1.30 to 2.17 times as much as Python, and less than
    today's syntax for five of the seven models. The manual is its spec, and the 22 twins of the
    conformance scripts are its first tests. But it undoes much of M2 and M3, such as Python's
    operators, indexes from 0, f-strings, and the rule for truth.
  - **Starlark,** the smaller Python of build tools: by its
    [specification](https://github.com/bazelbuild/starlark/blob/master/spec.md), it has no classes,
    exceptions, or `while`. Of the 128 answers that passed in Python, 80 use one of them.
- **Revisit when:** M7.10 finds that a session costs a median of more than 1.77 times Python's
  price, this test's result, although the models then have the finished errors and page.

## ADR-0107 — Count one work unit for each 64 bytes that the VM copies or compares, and count compiling, collections, and caught errors

- **Status:** Accepted
- **Date:** 2026-12-27
- **Context:**
  - The instruction limit bounds a script's time only if every operation whose work grows with its
    data counts that work. The library's functions count a work unit for each byte or element they
    touch (ADR-0060, ADR-0062 to ADR-0064), and tables count their probe steps (ADR-0020). M3.6
    found that joining strings with `+` counts nothing. On 2026-12-26 the agent found more
    operations like it, for which the owner added M6.4.
  - The agent measured the gap on 2026-12-27, in a release build on x86-64 Linux with a Core
    i7-11800H. A limit of 10,000,000 stops a plain loop after 0.22 s, about 21 ns for each
    instruction. Under far smaller limits, these scripts ran much longer than a plain loop would:

    | Script, in a loop | Limit | Time |
    | :- | -: | -: |
    | Joins two strings into one of 1 MB | 10,000 | 0.52 s |
    | Reads a table with a new key of 1 MB | 10,000 | 2.1 s |
    | Catches an error raised after 65,536 statements | 100,000 | 0.46 s |
    | Compiles a source of 655 KB | 1,000 | 29 s |

  - Some instructions would never have ended. `==` on two tuples of 60 levels, each of which holds
    the level below twice, compares 2^60 pairs of values, and no limit stopped it. No limit stopped
    `<` on such tuples, a lookup with one as the key, or `==` on sets that hold them either.
  - Joining, comparing, searching, or quoting 64 bytes of a string of 64 KB or 1 MB took 3 to 140 ns
    there. So one unit for each 64 bytes makes a limit mean about the same time, whatever a script
    does.
  - Until M8.1, a loop that appends to a string copies the whole string on each pass. Under the
    default limit of 1,000,000,000, a loop that appends one byte at a time stops near 44,000 bytes
    with a unit for each byte, near 357,000 with one for each 64, and near 715,000 with one for each
    256.
- **Decision** (the owner chose the rate on 2026-12-27, from 64 bytes, 1 byte, and 256 bytes. The
  question also said that compiling would count one unit for each byte, and a collection one for
  each object it visits. The agent settled the rest, and added that allocations pay for collections,
  which the question didn't say):
  - **An operator counts one work unit for each 64 bytes that it copies, compares, or reads,**
    rounded down, so an operator on short strings costs only its instruction. That holds for `+`,
    `==`, `is`, `<`, `<=`, and `in` on strings, for the text of an f-string, for the first hash of a
    long key and each comparison with an equal one, and for the names that an error's message
    copies. `<` and its relatives count the length of the shorter string, even when an early byte
    decides them. `==` and `is` count only for two strings of one length.
  - **A value counts as 16 bytes and an instruction as 4,** so four values, or 16 instructions of a
    function's code, are one unit. A call, a return, `...`, and a constructor count the values that
    they move or copy, a closure the variables it captures, and an error the code that is read to
    name its variable. An ordinary call moves no arguments, because they already lie where the
    function reads them. A table that is rebuilt counts its slots and nodes at their sizes in the
    memory spec.
  - **A walk counts one unit for each step:** each pair of elements that a comparison compares, each
    slot and node of a set that an operator goes through, each tuple inside a tuple that is hashed,
    and each step of an `__index` or `__newindex` chain after the first.
  - **A tuple as a key compares each pair of its parts once,** so a lookup takes time in proportion
    to the key's size, even when the key holds one part many times. A lookup can't stop partway,
    because the host makes lookups too, when no budget is left to take from.
  - **A call that no instruction makes counts one unit,** as the instruction would: the calls that a
    library function makes, and those of message handlers and hooks.
  - **Compiling counts one unit for each byte** of the source or the precompiled chunk that a script
    loads, and 16 more, which is about what an empty source takes. A chunk that the host loads
    counts nothing: its length limit bounds it.
  - **A loop collection counts one unit for each object it visits,** and one for each 64 bytes of
    what the object holds. A weak table counts the same each time a collection goes through it,
    which is three times. **The bytes allocated since the last collection pay for one unit each 16
    of them,** and the script pays for the rest. Under the default pause, a scheduled collection
    then normally costs the call that it falls in nothing, because the script has already paid with
    the instructions that allocated. Without that rule, a call would pay for a collection of
    everything that the state holds, and the first call of a new state for the libraries' own
    objects. A script that calls `collectgarbage` in a loop pays for each run. A collection that the
    host asks for takes nothing from the budget of its finalizers.
  - **A finalizer counts one unit before it runs,** on top of its instructions.
  - **Library functions keep one unit for each byte or element,** and those that counted nothing,
    such as `print`, `error`, and `tonumber`, now count the same way. What a function leaves to the
    VM, such as a comparison in `table.sort` or the lookup in `rawget`, counts at the VM's rate.
  - **An operation that knows its work takes the units first,** and the limit stops the script
    before the work starts. A comparison, an operator on sets, and `set` check the limit as they go.
    A call, a rebuild, a collection, and the naming of an error finish what they began, as a lookup
    does, and the limit stops the script at its next instruction.
  - **The end of a budget inside an instruction ends a task that may pause only when the work is
    larger than a whole budget.** ADR-0037 has every such end stop the task. With more operations
    counting, a short `print` near the end of a slice would then stop it. So:
    - a comparison of lists or tuples waits between two pairs of elements, and goes on in the next
      resume;
    - work that grows only as fast as its data, such as a join, a `print`, a load, or the text of a
      list, goes on as long as the call has taken no more than twice its limit when the work starts;
    - work that can make far more than it is given, such as `*` on a list or the padding of an
      f-string's field, runs again with one whole budget of its own;
    - the functions that counted before M6.4, such as `string.rep`, still end the task.
  - **The embedding API counts what it copies out of a state for a Rust function:** one unit for
    each 64 bytes of a string, and one for each element of a collection. What the function does
    itself, the values it returns, and the host's own calls count nothing.

  [`specs/sandbox.md`](specs/sandbox.md#work-units) lists the units of every operation.
- **Consequences:**
  - Good: the instruction limit now bounds the time of every script by the same measure. In a
    release build on the machine above, 268 scripts that each repeat one kind of work took at most
    about 350 ns for each unit, against 12 ns for the shortest loop. The scripts of the table above
    now stop at their limits within 3 ms.
  - Good: every operation ends. The comparisons that no limit stopped now stop at the limit, and a
    lookup with such a key finishes at once.
  - Good: a test fails when a library function is in neither of its two lists, those whose work
    grows and those whose work doesn't, so a new function can't be forgotten.
  - Good: the `interpreter` fuzz target runs 40,000 instructions of each call, up from 10,000, and
    its slowest input takes no longer than before. The harness for browsers takes the same limits
    (ADR-0076).
  - Bad: a script near its limit can stop earlier than before. The default limit is far from what
    most scripts use, and a host that set a tight limit may have to raise it.
  - Bad: `<` on long strings that differ early counts more than it reads.
  - Bad: the VM counts bytes at one rate and the library at another, so `a + b` costs 1/64 of what
    `string.join` does for the same text.
  - Bad: a resume can take up to twice its budget, and then one more operation on data that the task
    already holds, before it pauses.
  - Bad: a loop that does nothing but compare short strings with `==` runs about 5% slower. Seven
    other programs together changed by less than 1%.
  - Follow-up: M6.5 bounds the memory that these operations hold while they run, such as the text
    of an f-string before it becomes a string.
- **Alternatives considered:**
  - **One unit for each byte in operators too,** as the library counts: one rule for everything, but
    a limit would stop a script that joins strings of 64 KB to 1 MB after 1/320 to 1/24 of the time
    that it allows a loop.
  - **One unit for each 256 bytes:** appending to a string could go further before M8.1, but a
    search with `in` or a `!r` could then run for about 25 times as long as the same limit allows a
    loop.
  - **A limit on time instead:** it bounds everything without counting, but a script would stop at a
    different point on each run (ADR-0018).
  - **Refusing a collection that would pass the limit:** the collection would stay due, so every
    later call would stop at the same point.
  - **Counting every collection in full:** one rule fewer, but whether a call reaches a tight limit
    would depend on whether a collection happens to fall in it.
- **Revisit when:** M11.1's benchmarks find that counting costs a budgeted benchmark more than 1% of
  its time, or a script stops at the default limit because of an operator that ran for less than a
  tenth of the time that a loop of as many instructions takes.

## ADR-0108 — Run the website's web apps in its front page, in a module built at each publish

- **Status:** Accepted
- **Date:** 2026-12-29
- **Context:**
  - The front page of the website shows three web apps written in Lunite, each beside a picture of a
    page that it served. On 2026-12-29 the owner asked for the apps to run in the page, so that a
    reader can use them, and Lunite gives each answer.
  - GitHub Pages serves the files of `site/` and runs no program, so Lunite has to run in the
    reader's browser, as WebAssembly. The program that runs the apps is an example of the `lunite`
    crate, in `crates/lunite/examples/web/`, which was only a server until then.
  - Every crate forbids `unsafe`, so a module can export no function but `main`, and import none
    (ADR-0076: a report through repeated calls of the module's `main`). That lets a page read bytes
    from a module, but gives it no way to send one a request.
  - Built for size, the module takes 1,042,548 bytes, and 407,866 once compressed with gzip, as
    GitHub Pages sends it. In the release profile it takes 1,859,361 bytes, and 595,848 compressed.
    A build from nothing takes 11 s on the development machine, a Core i7-11800H with Linux.
  - On 2026-12-29 the agent asked the owner how the module gets onto the website: built by the
    workflow that publishes it, or built by a person and committed.
- **Decision** (the owner chose the first of the two on 2026-12-29; the agent settled the rest):
  - **The Pages workflow builds the module each time it publishes the website,** with
    `cargo xtask apps`, which puts it at `site/apps/lunite.wasm`. Git ignores the file. The profile
    `web` in the root `Cargo.toml` makes it small.
  - **A page writes its request into memory that the module sets aside for it.** The module's first
    answer is the address and the length of that memory. The page writes there, through the memory
    that a module from Rust exports, and then calls `main` until it returns 0. Each call returns one
    byte of the answer. The bytes are `AtomicU8`s in a static array, because the compiler may treat
    plain bytes that the program never writes as constants.
  - **The page and the module say what a browser and a server say.** The first text that the page
    writes is the app's script. Each later one is an HTTP request, which the same code answers as in
    the server, so an app shows the same pages in both.
  - **An app's page can't reach the website's.** It shows in a frame whose `sandbox` attribute gives
    it an origin of its own. The frame's content security policy lets it load nothing, and run only
    one small program of the website's, which puts each page of the app in place without running a
    script in it.
  - **The module loads once a reader comes within a screen of the examples.** Until then, and in a
    browser without JavaScript or WebAssembly, the pictures stay.
  - **CI uses the front page as a reader would,** in the browser harness of ADR-0076, at the widths
    of a computer and of a phone.
- **Consequences:**
  - Good: a reader can use each app, and Lunite gives the answers, run by the program that the page
    shows.
  - Good: the module needs no `unsafe` and no third-party code, and a publish can't put an old
    module beside new pages.
  - Bad: a publish now includes a build, which takes time and can fail. When it fails, the website
    stays as it was.
  - Bad: a push that changes only the crates doesn't publish the website, so its apps run on the
    Lunite of the last publish, until the owner runs the workflow by hand.
  - Bad: on a contributor's machine, the apps stay pictures until `cargo xtask apps` has built the
    module and a web server serves the folder, because a browser doesn't let a page that it opens
    from the disk load the module.
  - Bad: the page calls `main` once for each byte of an answer. Of 200 answers from each app in
    Node.js 26, on the machine above, the median took at most about 0.1 ms, and the slowest 3.3 ms.
  - Bad: the module runs on the page's own thread, so the whole page waits while an app runs. An app
    that never ends stopped at its limit of 10,000,000 instructions after about 0.3 s there.
- **Alternatives considered:**
  - **Committing the module:** a publish would need no build. But each new version adds about 0.4 MB
    to a history of 4.7 MB, a person has to build and commit it after each change to the language,
    and nobody can review it.
  - **A function exported with `#[unsafe(no_mangle)]`:** one call for each request, but it needs an
    exception to the rule against `unsafe`.
  - **A server on the internet that runs the apps:** nothing to download, but someone has to keep it
    running, and what a reader types would leave their computer.
  - **The module in a Web Worker,** a script that runs beside the page's own thread: the page would
    stay usable while an app runs, but it takes more code, and the slowest answer above took 3.3 ms.
- **Revisit when:** the module takes more than 1 MB compressed, an example needs more than 50 ms for
  a page, or an accepted record lets a crate export functions to WebAssembly.

## ADR-0109 — Count the slots a state keeps against its memory limit, and bound its process at 3 times the limit

- **Status:** Accepted
- **Date:** 2026-12-30
- **Context:**
  - The memory limit applies to a count made from fixed charges (ADR-0021: bytes count alike on
    every target), not to the memory that the process takes. ADR-0021 asks to look at its decision
    again when a state's real memory is more than twice its counted bytes. The agent measured such a
    state on 2026-12-26, and the owner added M6.5.
  - The count left out three kinds of memory whose size a script decides: the buffers in which
    operators and library functions build a result, the memory that the compiler takes for a source
    that it has read, and the slots that an arena, the pool that holds a state's objects of one
    kind, keeps after the objects in them are freed.
  - On 2026-12-30 the agent ran hostile scripts in processes of their own, on x86-64 Linux with
    glibc, in a release build under a memory limit of 16 MB. "Allocated" is the most bytes that the
    process had asked the system for at once, and "resident" the most memory that the process had,
    both as multiples of the limit:

    | Script | Allocated | Resident |
    | :- | -: | -: |
    | `warn` with 50 long strings | 33 | 26.1 |
    | One f-string of 64 long parts | 32.5 | 26.6 |
    | `load` with a function that returns long pieces | 19.8 | 12.4 |
    | A number formatted by a very long spec | 10.0 | 10.1 |
    | Many objects of each kind, one kind after the other | 7.2 | 6.6 |
    | `in` with a long string on the left | 4.0 | — |

  - A prototype that counts the kept slots takes the fifth script to 1.75 times the limit
    allocated, and 1.85 resident. Of the scripts that fill the memory with live objects, the worst
    then allocates 2.5 times the limit, most of it in the lists that the loop collector makes for a
    collection.
  - The system's allocator adds memory of its own. A script that frees most of its strings, so that
    a few of them hold on to large regions, took 6.5 times its limit while Lunite had asked for 1.0
    to 1.4 times. One that was written to steer glibc's allocator took 12.7 times a limit of 64 MB,
    while Lunite had asked for 0.4 times. Copying the live strings to new memory from time to time
    didn't bound that script, because glibc gives a copy the place that the last one left. An
    allocator that doesn't move the blocks it gave out always has such a worst case.
- **Decision** (the owner chose the first three points on 2026-12-30, each as the agent recommended;
  the agent settled the rest):
  - **The memory limit counts the slots that an arena keeps** after their objects are freed. It
    counts the room that the table of short strings and the table of object IDs keep in the same
    way. Only the limit sees this memory: `collectgarbage("count")`, the bytes that a host reads,
    and the points at which the loop collector runs stay as they were. An object that takes a kept
    slot needs no new room.
  - **The memory that a state asks the system for is at most 3 times its memory limit,** at any
    moment, on top of what the process takes without the state. That covers everything whose size a
    script decides. It doesn't cover a small fixed part, a host's own Rust values, or what a host's
    Rust function allocates for itself.
  - **The documents say what the bound leaves out:** the gaps that the system's allocator leaves
    between blocks. They tell a host that runs hostile scripts to limit the process too. A limit on
    addresses, such as `ulimit -v`, makes the system refuse memory: a script then gets
    `not enough memory`, and the host goes on. A container's limit makes the system end the process
    instead, which protects the rest of the computer, not the host.
  - **A buffer has to fit under the limit before it is filled,** unless it takes at most 1,024
    bytes. An operation that fills several at once checks them together. A buffer that is held while
    other code allocates counts against the limit for that time, above all while a library function
    calls a script's functions, because up to 200 such calls can be nested. A string of more than 40
    bytes takes over the buffer that it was built in, instead of a copy.
  - **What the embedding API copies out of a state counts in the same way:** the copies of a
    conversion until it ends, the arguments of a Rust function until it returns, and the parts of an
    error. A copy without room gives the host the limit's error in its place.
  - **The compiler checks a bound of the memory that it needs** before it compiles a source, from
    the numbers of the parts of its tree, against what reading the source left of the budget of
    ADR-0042 (reading a source takes at most 176 bytes per byte).
  - **The loop collector's memory isn't counted.** A collection runs when the limit is reached, so a
    limit on its lists would stop it at the moment it is needed. They are a part of the factor 3. A
    collection now keeps one list of 24 bytes for each object that it looks at, where it kept
    several.
  - **Every allocation whose size a script decides returns an error** when the system refuses it,
    after one loop collection and a second try. One that no system can give, of more than 2^47
    bytes, or of 2^31 or more on a 32-bit target, fails without the collection.
  - **A state asks the system ahead for the memory of small blocks,** whose size is fixed, such as
    the box of an error. Rust ends the process when the system refuses one of those. So each time
    the count has moved by 64 KB, the state asks for 96 KB and gives them back, and a refusal there
    is an error of the script. The strings keep a slot free for the message `not enough memory`.
  - **An operation that is refused memory leaves nothing behind.** A load that fails lets go of the
    functions that it made, and a switch between coroutines makes all its room before it changes
    anything.
  - **What no script asked for is put off, not an error.** When the system refuses the memory of a
    collection that the schedule started, or of running the finalizers that wait, the script goes
    on, and the next collection does the work.
- **Consequences:**
  - Good: a host can work out the memory that a state takes at most from the limit that it sets.
  - Good: a script gets the same error at the same point on every target as before, because the kept
    slots are counted by the same fixed charges.
  - Bad: a script that once held many objects of one kind has less room left for the other kinds,
    and may stop at a limit that it stayed under before.
  - Bad: `collectgarbage("count")` can show fewer bytes than the limit counts, so a script that
    reads it can't tell how much room is left.
  - Bad: the bound says nothing about the allocator's gaps, so a hostile script can still take more
    memory than 3 times the limit in a host that doesn't limit its process.
  - Bad: compiling a source counts too, so the longest source of a usual kind that the default limit
    takes falls from about 7 MB to 4 or 5 MB.
  - Bad: once a process has less than 96 KB left in one piece, a state in it gets
    `not enough memory` for everything that needs new memory, though a smaller piece is free.
  - Bad: another thread, or one large block of the state's own, can still take the last memory
    between two of the questions that a state asks ahead, and the next small block then ends the
    process.
- **Alternatives considered:**
  - **Giving the slots back to the system:** an arena can only give back the slots at its end, so
    one live object there keeps all of them. The fifth script above takes as much memory as before
    when it keeps the last object of each kind.
  - **Only documenting the kept slots:** the documents would have to say 7 times or more, which is
    too much for a host to plan with.
  - **A bound of 2 times the limit:** the loop collector would need lists of less than half their
    size, and a table could not be rebuilt near the limit, because its old and its new parts exist
    side by side for a moment.
  - **Memory that Lunite manages itself,** in blocks of fixed sizes whose objects it can move: it
    could bound the gaps too, but it is a new allocator, with a cost for each access to an object.
  - **Counting the kept slots in every number:** `collectgarbage("count")` would no longer fall when
    objects are freed, and every script would collect at other points than before.
- **Revisit when:** a state's process asks the system for more than 3 times its memory limit, or a
  host reports a script that stops at its limit because of slots that it no longer uses.

## ADR-0110 — Fit 200 nested calls in 1 MB of stack, with no large frame waiting while a native function runs

- **Status:** Accepted; ADR-0111 has `Vm::execute` call native functions
- **Date:** 2026-12-31
- **Context:**
  - Some native functions, the ones written in Rust, call a function of the script, as `table.sort`
    calls its comparator. Each such call runs a loop of the interpreter inside the native function,
    so each level of nesting takes a part of the thread's stack, the memory where Rust's functions
    keep their local variables. A script may nest 200 levels (ADR-0053: native functions make plain
    calls, up to 200 deep). When a stack overflows, the system ends the whole process. No `pcall`
    catches that, and the host can't either.
  - The documents said that 200 levels need about 600 KB in a release build. The agent had measured
    that on 2026-12-02, before the standard library existed. On 2026-12-31, for M6.6, it measured 66
    kinds of nested calls: one for each function that calls a script back from Rust, and for each
    thing that the function may call. On x86-64 Linux, 200 levels of one kind took up to 1,585 KB in
    a release build and 6,617 KB in a debug build.
  - Windows gives a program's main thread 1 MB, and in a release build 56 of the 66 kinds needed
    more. Rust gives a new thread 2 MB, and in a debug build 63 kinds needed more. So a script with
    a mistake, such as an `__lt` that sorts again without end, could end its host's process.
  - The largest single part was the frame of `Vm::execute`, which runs the instructions. A frame is
    the part of the stack that one call of a function takes. This one held the temporary values of
    every kind of instruction, 2,520 bytes in a release build, and it waited while a native function
    ran, once for each level. `table.sort` also called itself for one of the two parts into which it
    splits a table, and no limit counted those calls.
- **Decision** (the owner chose the first point on 2026-12-31, as the agent recommended; the agent
  settled the rest):
  - **The limit stays at 200 levels, and the frames get smaller,** until 200 levels of every kind
    fit in the stack that the documents promise. A thread that runs a state needs 1 MB in a release
    build. In a debug build, whose frames are larger because the compiler doesn't optimize them, it
    needs 4 MB.
  - **No large frame waits while a native function runs.** The loop is a small function,
    `Vm::run_loop`. It calls `execute`, which runs instructions until the script needs something
    else, such as a native function, and then returns what that is. The loop calls the native
    function itself, so `execute`'s frame is gone by then.
  - **The library follows the same rule.** A step that needs many variables, before a function calls
    the script or after it, is a function of its own, whose frame is gone during the call. The
    compiler often copies a function into its caller, and the caller's frame then holds the
    variables of both. So these functions have the attribute `#[inline(never)]`, which tells the
    compiler not to.
  - **`table.sort` doesn't call itself.** It keeps the parts that it has still to sort in a list of
    at most 32, and sorts them in the same order as before, which is PUC-Rio's.
  - **`require` finds a module first and runs it afterward,** when the functions that searched for
    it have returned.
  - **One list of scripts checks the promise.** The test kit holds a script for each of the 66
    kinds, which nests one level past the limit and then up to it. The tests run each on a thread
    with exactly the stack that the documents promise for the build, on every target, and the web
    harness runs them in a browser. On Linux, Windows, and macOS, CI also runs them in a release
    build. A new library function that calls a script gets a script of its own in the list.
- **Consequences:**
  - Good: on Linux and Android, the most stack that 200 levels of one kind take is less than half of
    what it was:

    | Where the agent measured it | Release build, before | Now | Debug build, before | Now |
    | :- | -: | -: | -: | -: |
    | Linux on x86-64 | 1,585 KB | 726 KB | 6,617 KB | 2,579 KB |
    | Android on x86-64, in an emulator | 1,584 KB | 722 KB | 6,613 KB | 2,575 KB |
    | Android on AArch64, in the same emulator | 1,665 KB | 769 KB | 7,442 KB | 2,788 KB |
    | V8, the JavaScript engine of Chrome and Node, which has 984 KB | 850 KB | 475 KB | — | — |

  - Good: the other targets should have room too. The agent couldn't run them, so it estimated their
    figures from the frame sizes that the compiler reports: at most 840 KB in a release build, on
    Windows, and about 2,900 KB in a debug build, on macOS. For Android on AArch64, estimates made
    the same way were within 3% of the measured figures in a release build, and 3% to 7% too low in
    a debug build. CI's jobs on those targets run the test itself.
  - Good: 21 scripts, 14 of them benchmarks from `benches/lua/`, take 4.0% fewer processor cycles
    than before, by their geometric mean, on x86-64 Linux.
  - Bad: five of the 21 take more. The largest increases are 5.3%, in a script that compares lists
    and tuples, and 5.1%, in the benchmark `logs`.
  - Bad: Rust has no way to state how large a frame may be. A change to one of these functions, or a
    new release of the compiler, can use up the room that is left, and only the tests show it.
  - Bad: a host's own functions come on top. A Rust function of the host's that calls a script adds
    its frame to every level, so 1 KB of local variables takes 200 KB of stack.
  - Bad: some threads have too little stack unless the program asks for more. A thread that an app
    starts on macOS or iOS has 512 KB, and one that Rust starts has 2 MB, too little for a debug
    build. The documents tell hosts to ask for it
    ([`03-platforms.md`](03-platforms.md#the-same-results-on-every-target)).
- **Alternatives considered:**
  - **A limit of 100 levels,** with the old frames: a script that Lua 5.5 runs would stop, such as
    one that writes a linked list of 150 nodes through a `__tostring` that calls `tostring`, and a
    debug build would still need 4 MB.
  - **A larger stack that hosts must give,** 2 MB in a release build and 8 MB in a debug build, with
    no change to the code: the main thread of a Windows program would always be too small, and a
    host that doesn't know the rule would lose its process to a script.
  - **Native functions that return to the loop** and go on when the script's function has returned,
    as PUC-Rio's `lua_callk` allows: a level would take no stack, but every library function that
    calls a script would be written as steps, which ADR-0053 rejected.
  - **A stack that grows in pieces:** Rust's standard library has none, so it would take `unsafe`
    code or a third-party package.
- **Revisit when:** the test of nested calls fails on a target or with a new release of the
  compiler, or M17's JIT adds frames of its own to each level.

## ADR-0111 — Run the usual instructions in a quick loop beside the general code

- **Status:** Accepted
- **Date:** 2027-01-01
- **Context:**
  - Nobody knew why the interpreter was slow, so ADR-0097 asked for a profile first. On 2026-12-31
    the agent made it, for M6.7. The 15 programs in `benches/lua/` took 6.9 times as long as their
    Lua 5.5 twins on PUC-Rio Lua 5.5.1, by geometric mean. The five that ADR-0097 timed took 10
    times as long.
  - Much of the time went to work around each instruction, not to the instruction. Before each one,
    the interpreter found the function's code in its arena again, counted the instruction against
    the limit, and looked whether a hook is on. After each one, it looked whether a loop collection
    or a finalizer has to run. All of that took 66% of the time in a loop that only adds, 52% in a
    sieve of primes, and 17% to 21% in the three others.
  - The checks have to stay exact. A limit stops a script at one instruction, always the same one,
    and a task pauses at one. A loop collection runs at a point that the program fixes (ADR-0018:
    a deterministic loop collector). But almost no instruction needs any of the checks: a limit is
    reached at most once in a call, and few scripts have a hook.
  - On 2026-12-31 the owner set a target for M6.7 and M17.3: 2.5 times PUC-Rio's time, by geometric
    mean over the 15 programs.
- **Decision** (the owner chose the target on 2026-12-31, and accepted the agent's proposal on
  2027-01-01):
  - **The VM has two ways to run an instruction.** The general code runs any instruction, with every
    check around it, as before. A quick loop runs the usual ones, such as an addition of two
    integers or a read of a table's field, without those checks.
  - **The quick loop does all of an instruction, or none of it.** When a value asks for more, such
    as a metamethod, an error, or a table that has to grow, the loop has changed nothing yet. It
    stops, and the general code runs the instruction from its start.
  - **Both ways give the same.** A script gets the same results, errors, and loop collections, and
    takes the same instructions, work units, and bytes, whichever way runs it.
  - **The quick loop checks the instruction limit only at calls, returns, and jumps, and before it
    takes work units.** It makes sure there that everything up to the end of the function's code
    fits in what is left. When that doesn't fit, the general code runs the instructions one at a
    time, so a limit still stops a script at the same instruction.
  - **A hook turns the quick loop off** for its thread, because a hook may ask to run before any
    instruction.
  - **A native function is called from `Vm::execute`.** ADR-0110 has `Vm::run_loop` call it, so that
    `execute`'s frame, the largest, is gone by then. The largest frames are now those of the
    functions that run the instructions. They have returned before the call, as `execute` had, and
    `execute` keeps a small frame. What ADR-0110 promises stays: 200 nested calls fit in 1 MB of
    stack, or 4 MB in a debug build.
  - **Tests run each program both ways and compare.** One runs 600 generated programs of bytecode,
    and compares everything in the state at each pause and at the end. Another runs 35 conformance
    and extension scripts. A hook that never gets its turn makes the general code run everything.
- **Consequences:**
  - Good: the 15 programs take 2.3 times as long as on PUC-Rio instead of 6.9 times, by geometric
    mean, on the development machine, an Intel Core i7-11800H with Linux. The note on M6.7 in the
    [roadmap](roadmap.md) gives each program's time after each step.
  - Good: the quick loop is safe Rust, with no `unsafe` code and nothing for one kind of processor.
    So every target gets it, and iOS and the web need it most, because they never get a JIT.
  - Bad: each usual instruction has two versions, and a change to one has to change the other. The
    quick loop is about 1,560 lines of code, in `crates/vm/src/vm/quick.rs` and
    `crates/vm/src/quick_paths.rs`. The tests that compare the two ways are there to catch a
    version that was forgotten.
  - Bad: a script with a hook, such as one that a debugger runs, doesn't get the quick loop. With a
    hook that never runs, the 15 programs take 5.8 times as long as on PUC-Rio without one. Before
    this change, they took 7.1 times as long.
  - Bad: an instruction that the quick loop leaves to the general code gains nothing, because the
    loop has to stop before it and start again after it. A loop that only makes closures or tuples
    takes 4% to 6% more processor cycles than before.
  - Bad: 200 nested calls take more stack than ADR-0110 measured, because one more function waits at
    each level: up to 772 KB in a release build and 2,708 KB in a debug build, against 726 KB and
    2,579 KB, on x86-64 Linux.
- **Alternatives considered:**
  - **One loop, with a quick way inside each instruction's code.** Each instruction would stay in
    one place. But the loop would hold the variables of both ways in one large frame, and the
    checks between two instructions would stay. The agent didn't build it.
  - **Specialized instructions first (M17.3).** ADR-0031 rewrites an instruction into a form for the
    kinds of values it sees. That saves looking at the kinds, but not the work around each
    instruction, which took up to two thirds of the time. M17.3 can still add them to the quick
    loop.
  - **`unsafe` code,** to leave out checks of bounds and handles. ADR-0011 keeps the heap in safe
    Rust, so that a fault in it can never read freed memory, and the target is met without it.
  - **The JIT sooner:** it does nothing for iOS and the web, as ADR-0097 says.
- **Revisit when:** the two ways give different results in a program that isn't a test, or M17.3 or
  M17's JIT changes how an instruction runs.

## ADR-0112 — Count a chunk's name once, however many functions share it

- **Status:** Accepted
- **Date:** 2027-01-01
- **Context:**
  - A state counts its memory by fixed charges (ADR-0021: bytes count alike on every target). The
    memory limit and the loop collector's schedule both read that count. The compiler makes a
    prototype, the compiled form of a function, for a chunk's main function and for each function
    nested in it. Each prototype keeps the chunk's name, so that an error can say where it happened.
  - Since ADR-0073 (precompiled chunks), the prototypes of a chunk share one copy of the name. The
    count didn't follow. Each prototype still counted every byte of the name, so that no collection
    log had to change.
  - `load` names a text by the whole text when a script gives no name. So the count for a text grew
    with its length times the number of its functions. M6.8 (the benchmarks) found it in
    `benches/lua/compile.lit`, which loads a text of 1.5 MB with 30,001 functions. The state counted
    45 GB, while the process took 92 MB.
  - A harmless script reached the default memory limit, 256 MB, with a text of 87 KB that defines
    3,091 small functions.
- **Decision** (the owner chose it on 2027-01-01, as the agent recommended):
  - **A chunk's name counts once.** Its bytes count from when the heap holds the first prototype
    that has the name until it frees the last one. Any of them may be the last, because a function
    keeps its own prototype alive, and not the one that it is defined in.
  - **A prototype shares the name of the one it is nested in** when both hold the same copy of it.
    They do in every chunk that `load` compiles, and in a precompiled chunk that holds its name
    once. A name of its own counts on its own. Only a host or a precompiled chunk can give a nested
    function one.
  - **A prototype's fixed charge stays 256 bytes.** It now also covers the small object that holds
    the name and the number of prototypes that have it. The room for that object comes from the
    prototype's lists. A loaded prototype never grows, so its lists don't record a capacity any
    more. A chunk of one function therefore counts what it did before.
  - **`string.dump` follows the same rule.** It makes room for a shared name once. The writer of the
    chunk also looks first whether two prototypes hold the same copy of the name. Before, it
    compared the bytes of the name again for each function, and counted no work for it.
- **Consequences:**
  - Good: what a state counts for a text grows with the text's length, and not with its length times
    its functions. The text of `compile.lit` counts 15 MB, and the program runs under the default
    limits.
  - Good: `string.dump` takes 7 ms instead of 393 ms for a text of 560 KB with 20,000 functions.
    Each is the fastest of eight runs on the development machine, an Intel Core i7-11800H with
    Linux.
  - Bad: `collectgarbage("count")` gives less for every script with nested functions, and some loop
    collections run at another instruction. 18 of the 22 stored collection logs changed. In each,
    the first collection counts less than before by the name's length times the number of nested
    functions, and every collection frees the same objects. Seven collections run 2 to 44
    instructions earlier. A collection runs once the bytes allocated since the last one pass `pause`
    percent of the bytes in use, which are fewer now.
  - Bad: each chunk takes one more small piece of memory from the system, 40 bytes on a 64-bit
    target.
- **Alternatives considered:**
  - **Leave the count as it was.** It counted too much and never too little, so the limit still
    protected the process. But it stopped harmless scripts, with an error that blames their memory.
  - **Count the name with the main function alone, or a share of it with each function.** A function
    that outlives the rest of its chunk keeps the whole name. The state would count nothing for it,
    or a small share, and a script could keep thousands of such names.
  - **Ask the shared copy how many hold it,** with `Arc::strong_count`. Errors and the prototypes of
    a host hold the copy too, so that number isn't the number of prototypes in the heap.
  - **Keep a table of names in the heap.** It would need a search for each prototype, when it loads
    and when it goes, for the same count.
  - **Give a text without a name a short one.** `debug.getinfo` would then give another `source`
    than PUC-Rio Lua 5.5.1 does, and a script that passes a long name itself would still meet the
    fault.
- **Revisit when:** prototypes share something else whose size a script decides.

## ADR-0113 — Measure Lunite against Monty, Rhai, and mlua, in packages outside the workspace

- **Status:** Accepted
- **Date:** 2027-01-01
- **Context:**
  - The website compared Lunite with PUC-Rio Lua, LuaJIT, Python, Ruby, Perl, and JavaScript, each
    run by its own command. But someone who picks a scripting language for a Rust program looks for
    a crate. The owner named three that target the same niche as Lunite: Monty, an interpreter for a
    part of Python, made to run code that AI models write; Rhai, a language of its own; and mlua,
    which embeds Lua. The owner also asked to compare the dependencies that each one adds to a
    project.
  - All three come from crates.io. ADR-0002 (no third-party code) rules them out, and there is no
    way around them: what the benchmarks measure is that code itself.

    | Crate | License | Owners on crates.io | Crates in an x86-64 Linux build, itself included |
    | :- | :- | :- | -: |
    | `monty` 1.7.0 | MIT AND Python-2.0.1 | `samuelcolvin` | 165 |
    | `rhai` 1.28.1 | MIT OR Apache-2.0 | `sophiajt`, `luciusmagn`, `schungx` | 25 |
    | `mlua` 0.12.3 | MIT | `khvzak` | 23 |

- **Decision** (on 2027-01-01 the owner chose the four languages, the exception, and the test on AI
  models, as the agent recommended):
  - **The website compares four languages:** Lunite, Monty, Rhai, and mlua. The other six leave its
    graphs, and so do the texts that quote their numbers. `cargo xtask bench` still measures Lunite
    against PUC-Rio Lua.
  - **These three crates are an exception to ADR-0002,** at the versions above, with the crates they
    bring in, and only to be measured. Each has a small Rust program in a package of its own, in
    `benches/hosts/`. The packages stay outside the workspace, name exact versions, and keep their
    `Cargo.lock` in Git. Nothing that Lunite ships, tests, or checks builds them, and CodeQL skips
    their folder.
  - **Every language runs in such a program, Lunite too,** built as Cargo builds a release by
    default, with the crate's default features. mlua has no default language, so its program embeds
    Lua 5.5, compiled from the source that mlua brings. Two of them have another engine that a
    project can choose: LuaJIT in mlua, and in Rhai `grain`, which compiles a script to bytecode.
    The page's text gives the times of both.
  - **What a language adds to a project is measured too,** from real builds: its crates, those of
    other projects among them, the lines of code in them, the time of a build from nothing, and the
    size of the program.
  - **The test on AI models covers Rhai and Monty too,** through the same programs. mlua runs Lua
    5.5, so the results of Lua 5.5 stand for it.
- **Consequences:**
  - Good: a reader sees the choice that they have, and can repeat every number with the same
    versions.
  - Good: the dependencies show what Lunite's own code is for. A build with Lunite takes in no crate
    of another project.
  - Bad: this repository names 212 third-party crates in its lock files. GitHub counts them among
    its dependencies, and may report security problems in them. They change only by hand, so they
    fall behind.
  - Bad: whoever runs the comparison downloads and builds all of that code, and needs a C compiler
    for mlua.
  - Bad: the page no longer says how Lunite compares with the languages that most readers know.
- **Alternatives considered:**
  - **Keep the other six languages in the graphs.** Ten bars in each of more than 30 graphs hide the
    choice that a reader has.
  - **Keep the three programs out of the repository.** Nobody could then repeat the numbers, or
    check that the programs treat each language fairly.
  - **Make them dev-dependencies of `lunite`.** Each `cargo test` would then build 212 crates, and
    the check that Lunite's own build holds no third-party crate would fail.
  - **Time each language's own command.** mlua has none, and a command says nothing about what a
    Rust project pays for the language: the crates in its build, and the time of each call.
- **Revisit when:** one of the three has a new major version, or Lunite has its first release, after
  which the numbers should come from released versions of all four.

## ADR-0114 — Build specialized instructions only with the JIT

- **Status:** Accepted
- **Date:** 2027-01-01
- **Context:**
  - ADR-0031 (instructions specialized in place) has the interpreter rewrite an instruction that
    keeps seeing the same kinds of operands into a faster form for them. ADR-0097 (speed up the
    interpreter before the language changes) put that work ahead of the first release, and ADR-0102
    (the JIT runs only in a state whose host trusts its scripts) has the owner decide on the
    just-in-time (JIT) compiler after it.
  - The owner's target for the interpreter is 2.5 times the time of PUC-Rio Lua 5.5.1, by geometric
    mean over 15 programs. ADR-0111 (a quick loop) reached 2.34 times without that work.
  - On 2027-01-01 the agent counted the samples that `cargo xtask bench` takes of its 18 programs,
    on the benchmark machine. Each row gives the time that the programs would save if the work in
    the first column took none:

    | Work | Geometric mean of the 18 programs | The program that would save the most |
    | :- | -: | :- |
    | Finding a field in a table | 4.2% | `planets`, 25.9% |
    | Arithmetic and tests | 4.0% | `loop`, 15.3% |
    | Both | 8.3% | `planets`, 38.0% |
    | Both, and the rest of each read, write, and method lookup | 16.2% | `matrix`, 49.6% |

    A specialized form saves only a part of that. It still checks its assumption, reads or stores
    the value, and counts its reference.
  - ADR-0031 asks to be revisited when the gain is less than 10%.
- **Decision** (the owner chose the first point from three options on 2027-01-01, as the agent
  recommended, and the other two with it):
  - **Specialized instructions move to M17, as M17.3,** right after the owner's decision on the JIT
    in M17.2. They are built only if the owner accepts the JIT, which would read them as its record
    of the types that each instruction saw. Their design in ADR-0031 stays as it is.
  - **The owner decides on ADR-0012 and ADR-0013 from the measurements of M6.8.** This replaces the
    third point of ADR-0102.
  - **The first release doesn't wait for them.**
- **Consequences:**
  - Good: the first release comes sooner, and with fewer instructions, each of which needs tests
    against its generic form.
  - Good: if the JIT comes, its record of types has a design already.
  - Bad: iOS and the web never get a JIT, and would have gained from these forms. Without the JIT,
    they get neither.
  - Bad: `links`, `objects`, and `trees` still take 21% to 27% longer with some hash seeds than with
    others. A read that remembers where it found its key would save that time.
- **Alternatives considered:**
  - **Build them now.** They would add many opcodes, for a gain that is small in most programs.
  - **Keep them in M6, for later.** The first release and the decision on the JIT would both wait
    for work that the speed target doesn't need.
- **Revisit when:** a host's script spends more than a quarter of its time looking up fields, or the
  owner rejects the JIT.
