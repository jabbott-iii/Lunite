# Subsystem: `sandbox`

This spec is the contract between a host and the scripts it runs: which libraries a script can
reach, which limits stop it, and what a hostile script can and can't do. The VM is the sandbox
(ADR-0014: hosts allowlist libraries, and the VM enforces limits that `pcall` can't catch).
`lunite-vm` enforces the limits, `lunite-stdlib` honors the library choices, and `lunite`
exposes both to hosts. M3.5 built the limits, and M3.21 the library allowlist.

## Why the VM is the sandbox

Hosts embed Lua to run code they didn't write: game mods, user plugins, rules in a server. An
operating system sandbox, such as a separate process, is strong but heavy for a host that runs
thousands of small scripts, and differs on every platform. Lunite instead gives a script only the
functions its host grants, and counts every resource a script uses inside the VM, including the
work done inside library functions, so a host never depends on a script's cooperation. The cost is
a check on each counted resource, and a limit error that `pcall` can't catch, unlike PUC-Rio Lua's
catchable `not enough memory`.

## Libraries

A host picks each state's libraries when it creates the state. Nothing outside this table exists in
a state unless the host registers it.

| Library | Default | Notes |
| :- | :- | :- |
| Base | On | `load` reads text only; `dofile` and `loadfile` exist only when `io` is granted; `print` writes to the host's output, which defaults to discarding it |
| `string` | On | `string.dump` exists only when precompiled chunks are allowed |
| `table`, `list`, `tuple`, `set`, `math`, `utf8`, `coroutine` | On | Pure computation |
| `os` time functions | On | `os.time`, `os.clock`, `os.date`, and `os.difftime` |
| Rest of `os` | Off | `os.execute`, `os.remove`, `os.rename`, `os.tmpname`, `os.getenv`, `os.setlocale`, and `os.exit` |
| `io` | Off | Granted with a file access policy, below |
| `require` | On | Finds only the modules the host added with `add_module` and `add_source_module` (ADR-0036: modules a host adds for `require`), and the script crates it installed with `add_packages`, each within the namespaces its `Cargo.toml` gives (ADR-0038: packages and modules; ADR-0081: packages are Rust crates) |
| `package` | Off | Granted with a module loader the host supplies, whose searchers `require` tries after the host's modules; never loads C modules (ADR-0017) |
| `debug` | Off | Can read and change any local and upvalue, so it breaks every other boundary |
| Precompiled chunks | Off | `load` with mode `"b"` and `string.dump` (ADR-0010) |

Built in M3.20, as `Libraries::BINARY_CHUNKS` since M3.21 (ADR-0073: precompiled chunks only when
the host grants them). With it, `load`, `loadfile`, `dofile`, and `require` read a precompiled
chunk when their mode allows `b`, and the string library has `dump`. Without it, each reads text
only, whatever its mode, and a precompiled chunk gives
`attempt to load a binary chunk (mode is 't')`. A host's own `Lua::load` reads text unless the host
asks for another mode with `Chunk::mode`, whatever the grant, so a host that passes a script's
bytes on never runs a binary chunk it didn't ask for. Every chunk is verified before any of it
runs, and reading one takes at most 64 bytes of memory for each byte, within the memory limit
([`bytecode.md`](bytecode.md#chunk-format)). A verified chunk whose code breaks a rule about what a
register holds, which the verifier can't check, ends the host's call with an internal error that
no protected call catches, `InvalidCode` (ADR-0051).

Two presets cover common cases: `Libraries::SAFE`, the defaults above, and `Libraries::ALL`,
everything, which the `lunite run` command uses because its user runs their own script, and since
M5.9 `lunite test`, for each test. Since M3.23, `lunite run --sandbox` runs a script in a state made
with `Options::default()` instead, so a person can see what a script does with the defaults
([`cli.md`](cli.md#lunite-run)). Since M5.3, `--memory` and `--instructions` each set one limit of
`lunite run`, with or without `--sandbox`
([`cli.md`](cli.md#runs-that-repeat-and-their-limits-adr-0084)). Since
M3.22, `Options::trusted()` grants `Libraries::ALL` with `FileAccess::Unrestricted` and no limits,
as [Limits](#limits) describes (ADR-0075: a trusted state reaches every file).

Built in M3.21 as `lunite::Libraries`, a set of flags that `|` combines and `-` takes apart,
which `Options::libraries` sets, `SAFE` by default (ADR-0074: libraries granted with a set of
flags, beside one file access policy and a loader). Each row of the table above has a flag, so a
host can turn off a library that is on by default too, and no two flags grant the same function:

| Flag | Grants |
| :- | :- |
| `BASE` | The base library, without `dofile` and `loadfile` |
| `STRING`, `TABLE`, `LIST`, `TUPLE`, `SET`, `MATH`, `UTF8`, `COROUTINE` | Each library, with the metatable that gives its type methods, for `string`, `list`, `tuple`, and `set` |
| `OS_TIME` | `os.clock`, `os.date`, `os.difftime`, and `os.time` |
| `OS_SYSTEM` | The rest of `os` |
| `IO` | `io`, `dofile`, and `loadfile` |
| `PACKAGE` | `package`, and the searchers `require` tries after the host's modules |
| `DEBUG` | `debug` |
| `BINARY_CHUNKS` | Precompiled chunks: `string.dump` with `STRING`, and binary chunks for `load` with `BASE`, for `dofile` and `loadfile` with `IO`, and for `require` with `PACKAGE` |

`SAFE` holds the flags from `BASE` to `OS_TIME`, `ALL` all 15, and `NONE` none, which leaves a
state `require` alone. A state has the `os` table when it has either `os` flag. What `IO`,
`OS_SYSTEM`, and `PACKAGE` reach is set apart from the flags, below, so `ALL` alone reaches no
file.

### File access

A host that grants `io` also picks a policy: no files, read-only under one directory, read-write
under one directory, or unrestricted. Under a directory policy, every path is resolved to an
absolute path with symbolic links followed, and refused unless it is inside the directory. A path
that leaves it, such as `../secret`, raises an error. Between that check and the open, another
process could replace a directory with a symbolic link; Lunite documents this race rather than
claim to close it. On the web the standard library has no file system, so a host that grants `io`
there supplies its own loader.

Built in M3.16 as `lunite_stdlib::FileAccess` (ADR-0068: the paths a directory policy allows),
which `Options::file_access` takes, `NoFiles` by default. Since M3.21 it grants no library: it
sets the files that every function that names one reaches, those of `io`, `dofile`, `loadfile`,
and `os`, and the modules of `package` unless the host gives a loader of its own (ADR-0074):

- `NoFiles` raises `no file access` for every path, though `io.stdin`, `io.stdout`, and
  `io.stderr`, which go through the host, still work. `ReadOnly(dir)` raises `path is read-only`
  for a write, and `ReadWrite(dir)` allows reading, writing, making, renaming, and removing files
  in the directory. `Unrestricted` reaches what the process may, as PUC-Rio's `io` and `os` do.
- Under a directory policy, the longest part of a path that exists is resolved with its symbolic
  links followed, and must lie inside the directory, and at most one name after it may be new, so a
  script can make a file but follows no symbolic link that points nowhere. A path that leaves the
  directory raises `path outside the allowed directory`, an argument error of the function that
  named it. A path ends at its first zero byte, as C reads it, and an empty path meets the system's
  error, as `fopen("")` does.
- `io.popen`, `io.tmpfile`, `os.tmpname`, and `os.execute` with a command reach outside any
  directory, so only `Unrestricted` allows them; under a directory policy they raise
  `no unrestricted file access`, and `os.execute()` gives `false`, as on a system without a shell.

### Modules

A host that grants `package` gives it a loader, which opens the files that `require` and
`package.searchpath` look for. Built in M3.17 as `lunite_stdlib::Loader`, which `FileAccess`
implements (ADR-0070: the host's loader, the default path, and two searchers). Since M3.21,
`Libraries::PACKAGE` grants `package`, and its loader is the one `Options::loader` gives, or else
the `Options::file_access` policy (ADR-0074):

- A file the loader can't open is a file that isn't there, so a module outside a directory policy's
  directory, whatever form its path takes, is not found, and under `NoFiles` no file is, though the
  loaders a script puts in `package.preload` still run. A host on the web implements `Loader` over
  the sources it holds.
- `package.loadlib` never loads a library, and `package.searchers` has no C searcher (ADR-0017).

Every state has `require`, which finds the modules the host added first. Built in M3.18 as
`Lua::add_module` and `Lua::add_source_module` (ADR-0036: modules a host adds for `require`;
ADR-0071: their cache, and the error of a module not found):

- Without `package`, `require` finds the host's modules and no others but those of the script crates
  below: a library such as `string` is a global, not a module, so `require("string")` isn't found.
  With `package`, it looks through `package.loaded` and `package.searchers` after them.
- The host's modules load into a table in the registry that no script reaches, so a script can't
  replace or unload one, even through `package.loaded`. A script can still test which names its
  host added, by calling `require`.
- A source module is read as a file's module is: at most the state's source length, with a work
  unit for each byte, and with room made under the memory limit before the source grows. Its bytes
  stay outside the memory the state counts until a script requires it.
- A name no module answers raises `module 'x' not found`, with what `package`'s searchers said
  after it when the state has `package`. When the error leaves the script, its kind is
  `ModuleNotFound`, and its hint names the module the host added whose name is closest, such as
  ``did you mean `game`?``; a script that catches it gets the string of its message.

A host can also install script crates, Rust crates that hold Lunite modules, as M4.4 built them
(ADR-0038: packages and modules; ADR-0081: Lunite packages are Rust crates, managed by Cargo;
[`package.md`](package.md#how-a-state-uses-the-graph)):

- `require` finds their modules after the host's, in every state. The host's program holds their
  source, so they need no file access.
- Code in a crate finds its own crate's modules, the ones that its dependencies export, and the
  host's modules, and no others, even with `package`. The crate is that of the closest Lua function
  that called `require`, so no library function, coroutine, or chunk from `load` lets a crate act as
  another.
- A crate whose own function calls a function it is given, with arguments it is given, can be handed
  `require` and a name. The call is then that crate's, so it returns a module of that crate's names,
  a private one included. `private` therefore keeps a crate's internals out of its API, and doesn't
  hide them from hostile code in the same state.
- The modules load into a table in the registry that no script reaches, so a crate can't replace a
  module of another, even through `package.loaded`.
- The crates of a state aren't isolated from each other in any other way. They share the globals,
  the libraries' tables, and the state's limits, and a module that returns a table lets every crate
  that requires it change the table. A host that runs crates it doesn't trust side by side gives
  each a state of its own.

### Exiting

`os.exit` never ends the host process. It stops the script and returns an exit error with the
status to the host, which the command-line tool turns into the process's exit status.

Built in M3.16 as `lunite::Error::Exit { status, close }` (ADR-0068): like a limit's error, it
passes every protected call, coroutine, metamethod, and finalizer, with no message handler or
`__close` run for it, and the state takes another call afterward. `close` is the truth of
`os.exit`'s second argument, which asks the host to drop the state, running its finalizers, before
it ends.

The host can stop a script too: since M3.26, an output sink that returns `ControlFlow::Break`
stops the script with `lunite::Error::Stopped`, which passes every protected call, coroutine,
metamethod, and finalizer as `Error::Exit` does (ADR-0079: an output sink may stop the script).

## Limits

| Limit | Counts | Default without a host limit |
| :- | :- | :- |
| Memory | Bytes that the state holds, keeps for reuse, and works in ([What the memory limit bounds](#what-the-memory-limit-bounds)) | 256 MB. Without a limit, as under `Options::trusted()`, an allocation that the system refuses runs the loop collector, then raises a catchable `not enough memory` |
| Instructions | Bytecode instructions one call from the host runs, plus the [work units](#work-units) of the work inside them | 1,000,000,000 |
| Call depth | Nested calls, Lua and native | PUC-Rio Lua 5.5.1's fixed limits: 1,000,000 stack slots, and 200 nested calls of native functions, metamethods, and finalizers |
| String size | Bytes in one string | `2^63 - 1`, limited by memory in practice |
| Source size | Bytes of one chunk passed to `load` | 16 MB, 16,777,216 bytes |
| Output, from M6.10 on | Bytes that one call from the host writes to the output and error sinks and to files (ADR-0100) | Not agreed yet |
| Nesting depth | Nested blocks and expressions in the parser | 197 levels, PUC-Rio Lua 5.5.1's limit for `load` called from a script, which no host can raise |

These defaults come from ADR-0030 (finite limits by default), so a host that sets no limits still
bounds every script. `Options::trusted()` sets no memory, instruction, or source-size limit, grants
every library, and reaches every file, for a host that runs only its own scripts, and each limit
error names the setting that raises it. With no source-size limit, a chunk may still be at most
4,294,967,294 bytes, the most `lunite-syntax` reads. The nesting depth has no setting, because
the parser calls itself for each level, and a call stack that overflows would end the host's
process (ADR-0041: 197 levels of nesting everywhere, and a host's limit on a source's length;
[`syntax.md`](syntax.md#limits)).

Reading a source takes memory of its own, at most 176 bytes for each byte of source, so reading a
16 MB chunk takes at most 2.75 GiB (ADR-0042: reading a source takes at most 176 bytes per byte,
counted by a state's memory limit; [`syntax.md`](syntax.md#the-memory-of-reading-a-source)).
`lunite-syntax` counts it by fixed charges, as the heap is counted, against a budget of bytes,
and refuses a source whose reading would pass it
([`syntax.md`](syntax.md#the-budget-for-the-memory-of-reading-a-source)). Since M6.5, compiling the
source comes out of the same budget: the compiler works out the most that it can need from the parts
of the source's tree before it starts ([`compiler.md`](compiler.md#the-memory-of-compiling)). A
typical script needs about 50 to 60 bytes for each of its bytes in all, so the default limit takes
one of about 4 to 5 MB.

`Lua::load` and `load` pass the bytes the memory limit leaves as that budget, after a loop
collection when the first reading is refused, and report a refusal as the memory limit's error.
`load` stops calling a reader function once its pieces pass the source size, so a reader that never
ends is refused like a source that is too long.

An instruction or a library function whose work grows with its data counts that work against the
instruction limit too, in work units, so no script runs long on few instructions.
[Work units](#work-units) says what each operation counts. Since M6.5, the memory limit covers the
buffers of such work too.

From M6.10 on, a host can also give a state a closure that the VM calls between instructions, at
points that the count of instructions fixes. The closure returns a `ControlFlow`, and breaking stops
the script with `Error::Stopped`, so a host can end a script after a set time or from another thread
(ADR-0100: a limit on output, and a host's check on a running script). No time limit is on by
default, because a script must behave the same on every run (ADR-0018).

The instruction limit counts each call from the host on its own (ADR-0021: instructions are limited
per call, a collection's finalizers included, and bytes are counted alike on every target). Its
count starts at zero when the host calls into a state that is running nothing: `exec`, `eval`, a
call of a Lua function or a resume from Rust, or `Lua::collect`. Everything that call runs counts
against it, including the finalizers that run during it and the Lua code that the host's Rust
functions call in turn. Since M3.14, a task that the host made with `pause_on_limit` pauses where
the budget runs out between two instructions, instead of stopping, and goes on in the host's next
resume with that call's budget (ADR-0037: scripts that wait on the host;
[`lunite.md`](lunite.md#tasks-as-m314-built-them)). [Tasks that pause](#tasks-that-pause) says what
happens when the budget runs out inside an operation. The host can change the limits between calls,
so a collection can have a budget other than its scripts'. The memory limit counts the bytes the
state holds, across calls.

The call depth has no setting (ADR-0059: no Lua code runs after a limit stops a call, a stopped
call's finalizers wait for the next collection, a dropped state's finalizers run under its limits,
and call depth keeps PUC-Rio's fixed limits). Its errors, `stack overflow` and `C stack overflow`,
are ordinary errors that `pcall` catches, and the memory and instruction limits bound deep
recursion for a host. A string is limited by the memory limit alone, and the nesting depth by the
parser.

**A host gives the thread that runs a state a stack of 1 MB, or 4 MB in a debug build.** The 200
nested calls of native functions use that stack, and they fit in it (ADR-0110: 200 nested calls in
1 MB of stack). On a smaller one, a script can overflow it before it reaches the limit, and then the
system ends the host's process. A Rust function of the host's that calls a script adds its own frame
to each level. [`03-platforms.md`](../03-platforms.md#the-same-results-on-every-target) lists the
threads that have less than 1 MB unless the program asks for more.

Built in M3.5 as described here, and the defaults in the table in M3.22 (ADR-0075: a trusted state
reaches every file, every heap starts at the finite defaults, and a limit's error names its
setting). `lunite::Limits`, which re-exports `lunite_vm::Limits`, holds the memory limit in
bytes, the instruction limit, and the source size; `Options::limits` sets them when a state is made,
and `Lua::set_limits` between calls ([`lunite.md`](lunite.md)). `Limits::default()` holds the
defaults, 268,435,456 bytes of memory, 1,000,000,000 instructions, and 16,777,216 bytes of source,
and a new heap starts with them, so a `lunite_vm::Vm` is bounded as a `Lua` is. `Limits::none()`
holds no memory or instruction limit and a source size of 4,294,967,294 bytes; `Options::trusted()`
sets it, with `Libraries::ALL` and `FileAccess::Unrestricted`, as PUC-Rio's `lua` gives a script
every library and file. A host that only wants the limits off sets `Limits::none()` on
`Options::default()`, which keeps `Libraries::SAFE` and `FileAccess::NoFiles`.

### What the memory limit bounds

**A state asks the system for at most 3 times its memory limit at any moment, on top of what the
process takes without it.** A host can therefore work out the limit from the memory that it can
spare: with 768 MB for a state, it sets 256 MB, which is the default (ADR-0109: the memory limit
counts the slots a state keeps, and bounds its process at 3 times the limit). Built in M6.5.

The limit is checked before each allocation, against fixed charges, so a script stops at the same
point on every target. It covers three kinds of memory, whose sum never passes it
([`memory.md`](memory.md#what-the-memory-limit-counts)):

- the objects that the state holds, which `collectgarbage("count")` shows;
- the slots of freed objects, which the state keeps for the next ones of the same kind;
- the buffers in which an operation builds its result, and the copies that the embedding API makes
  for a host's Rust function.

The rest of the 3 times is memory that a state needs for a moment on top of the limit: the lists of
a loop collection, which runs when the limit is reached; the old parts of a table while a larger one
takes their place; and the room to grow that a list of the VM's gets when it doubles. Of 34 scripts
written to need as much as they can, and all 364 operators and library functions on data as large as
the limit allows, the worst asked for 2.5 times its limit, on x86-64 Linux with limits of 4 to
28 MB.

The bound leaves out some memory:

- **A fixed part**, which doesn't grow with the limit: the program's own code and data, a new
  state's 48 KB, and less than 1 MB for small buffers and for asking the system ahead.
- **What the host makes:** its Rust values, what its Rust functions allocate, the values that it
  gets from a state, and the collection log that it turns on.
- **The gaps of the system's allocator.** Every allocator that never moves a block leaves gaps
  between the blocks in use, and a script can steer it to leave many. One that frees most of its
  strings, but keeps a few on each page, took 6.5 times its limit while Lunite had asked for 1.4
  times, and one written against glibc's allocator took 12.7 times a limit of 64 MB. No check in
  Lunite can bound this.

So a host that runs hostile scripts limits its process as well:

- **A limit on addresses**, such as `ulimit -v` on Linux, makes the system refuse memory. The script
  then gets `not enough memory`, which `pcall` catches, and the host goes on. Two cases can still
  end the process, because Rust ends it when a small block of a fixed size finds no memory: another
  thread takes the last memory at that moment, or the main thread's stack has to grow and can't.
  Leave the host itself some room above what its states may take.
- **A limit on a container**, or on a Linux control group, doesn't refuse memory. When the process
  passes it, the kernel ends the process. This protects the rest of the computer, not the host, so
  run hostile scripts in a process that may end.

### Work units

A work unit stands for about as much work as an instruction: copying 64 bytes, reading one element,
or compiling one byte. The instruction limit counts both together, so it bounds a script's time,
whatever the script does. On January 1, 2027, a release build on x86-64 Linux with a Core i7-11800H
ran 268 scripts, most of them a loop of one kind of operation, under a limit of 1,000,000
instructions and 200 MB of memory. A plain loop took 2.4 ns for each instruction, and the slowest
script about 300 ns for each instruction or unit. On that machine, a script therefore reaches the
default limit of 1,000,000,000 after about 2 s to 5 minutes.

M3 built the counts of tables, collections, and most library functions, and M6.4 those of
everything else whose work grows with its data (ADR-0107: one work unit for each 64 bytes that the
VM copies or compares, and counts for compiling, collections, and caught errors). The units come
from lengths, element counts, and the charges of [`memory.md`](memory.md#charges-and-growth), and
are counted in 64 bits, so a script takes the same number on every target. That holds on the web
too, where a length has 32 bits, for a script that asks for more work than 32 bits can count.

The VM counts these units, on top of the instruction itself:

| Operation | Units |
| :- | :- |
| `+` on strings | One for each 64 bytes of the result |
| `==`, `!=`, `is`, and `is not` on strings | One for each 64 bytes of their length, when two separate strings have the same length |
| `<`, `<=`, `>`, and `>=` on strings | One for each 64 bytes of the shorter string |
| `in` and `not in` a string | One for each 64 bytes of both strings |
| Each part of an f-string, and `!r` | One for each 64 bytes of a string |
| An f-string's field with a spec, and `format` | One for each byte of the spec, and of the text it writes |
| The text of a list, a tuple, or a set | One for each byte, and for each member of a set |
| `+` and `*` on lists and tuples | One for each element of the result |
| `==` and the orderings on lists and tuples | One for each pair of elements, besides what comparing the pair counts |
| `\|`, `&`, `-`, `^`, `==`, and the orderings on sets | One for each slot and node of the sets they go through |
| Any lookup in a table or a set | One for each probe step past the first (ADR-0020: keys crafted to collide are stopped like a loop) |
| A long string or a tuple as a key | One for each 64 bytes, or each four elements, when it is first hashed, and one for each tuple inside it; and one for each 64 bytes, or each pair of elements, when a lookup finds an equal key that is another object |
| A store that makes a table grow | One for each 64 bytes of its old and its new parts |
| A chain of `__index` or `__newindex` | One for each step after the first |
| A call, a return, `...`, a constructor, a resume, and a yield | One for each four values that they move |
| A function's closure | One for each four variables that it captures |
| A call that no instruction makes: by a library function, of a message handler, or of a hook | One, as the instruction of a call counts one |
| An error | One for each 16 instructions, or 16 local variables, that are read to name the value at fault; and one for each 64 bytes of its message, the variable's name, and the chunk's name |
| Compiling a chunk that a script loads | 16, and one for each byte of the source text or the precompiled chunk |
| A loop collection | One for each object it visits, and one for each 64 bytes of what the object holds, less one for each 16 bytes allocated since the last collection ([`memory.md`](memory.md#schedule)) |
| A finalizer | One, besides the instructions that it runs; one for each 64 bytes of the message of an error that it raises, which goes into a warning; and when the state has weak tables, those of finding what they must let go of first ([`memory.md`](memory.md#schedule)) |
| A change of a table's metatable, when its mode is weak before or after | One for each 64 bytes of what the table holds |

A count for each 64 bytes, or for each few values, is rounded down, so an operation on little data
costs its instruction alone. A chunk loaded without a name is named by its whole source, so an
error in it counts one unit for each 64 bytes of the source.

A library function counts one unit for each byte or element that it reads, copies, or makes, on top
of what the VM counts for the work it hands over, such as a comparison in `table.sort`:

| Library | Units |
| :- | :- |
| Base functions | One for each byte that `print` writes; of the message of `error`, `assert`, and `warn`; of the string of `tonumber`; of the name and the mode of `load`, and of what its reader function returns; and of a file that `loadfile` and `dofile` read |
| `string` | One for each byte that a function makes or searches, for each value that `string.byte` returns, for each step of the pattern matcher, and for each `%` of a replacement string; for `string.pack` and its relatives, one for each item of the format, and one more for each further 64 bytes of a longer item |
| `table` | One for each element read or written, for each byte that `table.concat` makes, and for each slot that `table.create` makes |
| `list`, `tuple`, `set` | One for each element or member read, written, moved, or compared |
| `math` | One for each argument of `math.max` and `math.min` after the first |
| `utf8` | One for each byte read or made |
| `io` | One for each byte read, skipped, or written, and of each file name, mode, and command |
| `os` | One for each byte of a file name, a command, or a variable's name and value; for `os.date`, one for each byte that it writes, or for each two bytes of its format when those are more |
| `package`, and `require` | One for each byte of a name, and for each that the search compares or makes; one for each searcher tried; and one for each byte of a module's source, which then counts once more as it is compiled |
| `debug` | One for each level of the stack read, for each byte of a traceback, a chunk's name, a variable's name, or an option string, and for each line of `activelines` |
| An argument error, in any library | One for each loaded name that is searched to name the function, and for each byte of the names in its message |

[`stdlib.md`](stdlib.md#libraries) gives each library's rules in full. A pattern built to make the
matcher backtrack is stopped like a loop.

A Rust function that a script calls counts what the embedding API hands it: one unit for each 64
bytes of a string, and one for each element of a list, a tuple, a set, or a table that it converts.
What the function does itself, the values it returns, and everything else the host does count
nothing.

Four kinds of work count nothing, because something else bounds them: freeing an object, which takes
as long as making it did; a stack or a buffer that doubles as it grows; a collection, as far as
allocations paid for it; and a chunk that the host loads, whose length the source size limits.

An operation takes its units before it starts, where it knows them, so the limit stops a script
before the work: `[0] * n` stops before it allocates. A comparison of collections, an operator on
sets, a sort, and the pattern matcher check the limit as they go. A key lookup, a table that grows,
a call, a collection, and the naming of an error finish what they began, and the script stops at its
next instruction. Each takes time in proportion to the data that exists: a tuple as a key compares
each pair of its parts once, even one whose levels each hold the level below twice.

### Tasks that pause

A task made with `pause_on_limit` pauses between two instructions. Work inside an instruction would
end it instead, so these rules let a task with a small budget go on (ADR-0107):

- A comparison of lists or tuples pauses between two pairs of elements, and goes on from there in
  the next resume.
- An operator on strings, a chunk that a script loads, the text of a collection, and a library
  function that began to count in M6.4, such as `print`, finish what they began. Each piece of such
  work starts only while the call has taken at most twice its limit. One resume can therefore take
  up to twice its budget, and then one more piece, whose size is that of data that the task already
  holds.
- An operator on lists, tuples, or sets, and an f-string's field with a spec, which can make far
  more than they are given, get one whole budget of their own.
- A finalizer that the budget has no unit for waits for the next collection.

Three things still end the task: an operation that needs more than those rules give it; a library
function that counted before M6.4, such as a long `string.rep`; and a budget that runs out inside a
finalizer, a metamethod that a library function calls, or any other place where a coroutine can't
yield.

### When a limit is reached

Before the memory limit stops a script, the VM runs the loop collector once, so garbage loops
never cause a limit error. The VM then stops the script and returns `Error::Limit` to the host,
naming the limit. `pcall` and `xpcall` don't catch it, so a script can't catch the error and keep
going. The operation that needed the memory leaves nothing behind: a library function's buffers, a
chunk that was partly loaded, and the values of a coroutine's switch are all released. Since M3.22,
each limit's message names the method of `Limits` that raises it (ADR-0075):

- `memory limit of 268435456 bytes reached (Limits::memory)`;
- `instruction limit of 1000000000 reached in one call (Limits::instructions)`;
- `source of 16777217 bytes is longer than the limit of 16777216 bytes (Limits::source_len)`, for a
  source that `Lua::load` refuses, as a syntax error, or that `load` refuses, as its message.

The nesting depth has no setting, so its `C stack overflow` names none.

No Lua code runs in a call after a limit stops it (ADR-0059):

- The blocks the call leaves don't call their `<close>` variables' `__close`, and `xpcall`'s
  message handler doesn't run for the limit's error. The values the call held are released.
- The finalizers that wait when a limit stops a call, those that releasing its values queues, and
  the rest of a stopped collection's are held, in their order, for the next collection: the next
  `Lua::collect`, `collectgarbage`, or collection the schedule or the memory limit runs. It runs
  them first, before its own, and no other call's safe point runs them
  ([`memory.md`](memory.md#finalizers)).
- Dropping a state runs the held finalizers, the waiting ones, and those of every object still
  marked as one call under the limits set last. When a limit stops them, its error goes to the
  warning sink as `error in __gc (` and its message and `)`, as a finalizer's error does, and the
  rest are skipped. Every object is still freed.

After a limit error, the host may call into the state again, with the same limits or others.

## Isolation

`lunite mcp`, which M7.8 builds, will run each script it is sent in a state of its own, with no
files unless the person who starts it grants a folder (ADR-0104).

No script changes the standard library, not even in its own state (ADR-0098: a read-only standard
library, built in M6.9). A write to a library's table, to the metatable of a type, or to a global
that names the library raises an error, so one script crate can't change what another one's call of
`string.upper` does. [`stdlib.md`](stdlib.md#a-library-that-no-script-changes-adr-0098) says what
stays writable. A host can let a script around the rule in two ways, so it does neither for a script
that it doesn't trust:

- It grants `debug`, which changes any metatable and any upvalue.
- It gives scripts a Rust function that stores with `Table::raw_set` in a table that they pass it.
  Such a store is the host's, and the host may change the library, so a script could pass `string`.

From M9.2 on, a script crate will reach files, programs, and the environment only with a permission
that it declares and its host approves (ADR-0101).

States share nothing. Each has its own registry, globals, string metatable, loaded modules, and
string hash seed, so what a script may change, such as its globals or `package.path`, changes in its
own state alone. By default the seed comes from the standard library's `RandomState`, so a script
can't predict hash collisions to slow its table lookups. A host that fixes the seed with
`Options::hash_seed` keeps that defense as long as it sets an instruction limit: each probe step
past the first counts against it (ADR-0020), so no set of keys makes one table operation run long.
On `wasm32-unknown-unknown`, where the standard library has no source of randomness, a state given
no seed takes the fixed seed 0, so a web host that runs scripts it didn't write passes one from the
browser's `crypto.getRandomValues`, or relies on its instruction limit (ADR-0028, ADR-0067). No
output reveals a memory address: objects print as IDs (ADR-0019), so a script learns nothing about
where the host's memory is.

## Invariants

1. A script reaches no library function its host didn't grant.
2. Each limit stops the first script that passes it by one unit.
3. A limit error passes through every `pcall` and `xpcall` to the host.
4. Under a directory policy, no path outside the directory opens, whatever its form.
5. `os.exit` never ends the host process.
6. A change to one state's globals, metatables, or modules is invisible to every other state.
7. Nothing a script can print or compute contains a memory address.
8. Each call from the host starts its instruction count at zero, and a finalizer counts against
   the call it runs in.
9. A state made with `Options::default()` stops an endless loop at the instruction limit and an
   endlessly growing table at the memory limit.
10. A module in a script crate reaches only the modules its crate's namespaces hold, and no script
    can read or replace a module another crate loaded (ADR-0038).
11. An operation whose work grows with its data counts that work against the instruction limit, and
    a script takes the same number of instructions and work units on every target.
12. A state asks the system for at most 3 times its memory limit, on top of a fixed part and of what
    the host makes for itself.
13. When the system refuses memory whose size a script decides, the script gets `not enough memory`,
    `pcall` catches it, and the process goes on.
14. On a thread with a stack of 1 MB in a release build, or 4 MB in a debug build, no script
    overflows the stack through Lunite's own functions: nested calls end with `C stack overflow`,
    and the process goes on.
15. No script in a state without `debug` changes the standard library. Each write to a library's
    table, to the metatable of a type, or to a global or an entry of `package.loaded` that holds the
    library raises an error that names it, and the library then works as before.

## Tests

`crates/lunite/tests/hostile_sandbox.rs` holds the escape attempts, each with its exact error:

- Invariant 1: for every function in the full standard library, a script in a `SAFE` state checks
  that it is absent unless the table above lists it. Built in M3.20 for precompiled chunks: a
  state without the grant has no `string.dump` and reads no binary chunk with `load` in any mode,
  and a chunk whose code breaks a rule of the verifier never runs. Built in M3.21 for every
  library: the host lists every global of a `SAFE` state and every field of its libraries'
  tables, and they are exactly the names written in the test from this spec and
  [`stdlib.md`](stdlib.md#libraries); a script finds each of the 48 other names of the full
  library absent; each flag alone, `NONE`, and `ALL` give exactly their names; a string, a list, a
  tuple, or a set has methods only with its library; and a script reaches no withheld library
  through `require`, `_ENV`, `rawget`, the string metatable, `load`, or a coroutine.
  `crates/lunite/tests/libraries.rs` checks how the sets combine and print.
- Invariant 2: for each limit, scripts at the limit and one past it; for instructions, an infinite
  loop, deep recursion, and a backtracking pattern in each pattern function.
- Invariant 3: limits reached inside `pcall`, inside `xpcall` with a handler that loops, inside a
  metamethod, and inside a coroutine.
- Invariant 4: `..`, absolute paths, symbolic links that leave the directory, empty paths, and paths
  with NUL bytes, and on Windows also drive letters, backslashes, `..\`, and `\\?\` prefixes
  (ADR-0028: the targets, host services, math, and tests of the six platforms). Built in M3.16 for
  every function that names a file, under `ReadWrite`, `ReadOnly`, and `NoFiles`, with the
  symbolic links on Unix. M3.26 adds paths outside the directory whose folders don't exist, on
  every target, and a test that runs only on Windows, with `..\`, both separators in one path,
  drive letters, a path from the root of the drive, and `\\.\` and `\\?\` prefixes.
  `tests/extensions/files.lit` prints the refusals of a folder's policy in a script, against
  output written from this spec. Built in M3.17 for `package.searchpath` and `require` with
  `ReadOnly` and `ReadWrite` as the loader, each of which finds no file outside the directory, and
  `tests/extensions/package.lit` prints one in a script.
- Invariant 5: `os.exit` with and without a status, inside `pcall` and a coroutine. Built in M3.16,
  with the status of `true`, `false`, and integers past 32 bits, and `os.exit` inside `xpcall`, a
  `<close>` block, `coroutine.resume`, a function of `coroutine.wrap`, `__index`, `__tostring`, a
  finalizer, a chunk from `load`, `string.gsub`'s replacement function, and a Rust function that
  returns the error of the Lua function it called.
- Invariant 6: two states in one test, one changing shared names, the other checking them. Built
  in M3.18 for the host's modules: in `crates/lunite/tests/modules.rs`, a module one state adds
  and loads is not found in another. Built in M3.21 for the rest: one state changes globals, the
  metatable of the globals, `package.loaded`, `package.preload`, `package.path`, and
  `package.searchers`, and another sees none of it. Until M6.9 the first state also changed the
  string library and the metatables of strings and lists. Now it tries to, and gets the error of
  each write.
- Invariant 7: scripts pass every kind of object to `tostring`, `print`, `string.format` with
  `%p` and `%s`, `debug.upvalueid`, and error messages, and check that no result contains an
  address of the test process, read from `/proc/self/maps`. Built in M3.21 as described, with
  f-string fields, `error`'s value, `debug.traceback`, and the host's error messages too, on
  Linux and Android, which have `/proc/self/maps`: each run of decimal or hexadecimal digits in a
  result is read as a number, and none lies in a mapped range.
- Invariant 8: a script that runs just under the limit in each of several calls; and a
  `Lua::collect` whose finalizers pass its limit, one of them looping forever, which stops at the
  limit, after which the host's next call runs none of the rest and the next `Lua::collect` runs
  them first, in order.
- Invariant 9: `hostile_sandbox.rs` runs both scripts in a state made with `Options::default()`, and
  checks each error and the setting it names. Built in M3.22 as described: the endless loop is
  `while true do end`, and the table stores a string of 1 MB in each pass. Since M6.7, a test build
  runs about 50 million instructions a second on x86-64 Linux, so the loop alone would take about
  20 s to reach 1,000,000,000; `string.rep` of a 64 KB piece first counts 999,948,288 work units in
  about 0.7 s, a unit for each byte it makes, and the loop runs the rest (ADR-0075). The same file
  runs a script past each default limit, memory, instructions, and source size, in a state made with
  `Options::trusted()` to its end, after the same script stops at that limit in a default state.
- Invariant 10, for the names that a module's own code requires: a module requires a private module
  of a dependency, a crate its `Cargo.toml` doesn't list, and a module after changing
  `package.loaded`, and each fails or changes nothing. Built in M4.4, in a `SAFE` state and in one
  with `package`: a hostile crate calls `require` through `pcall`, `xpcall`, `coroutine.wrap`,
  `coroutine.resume`, `string.gsub`'s replacement function, a metamethod, and a chunk from `load`;
  tries names shaped like paths and like the cache's keys; and writes to `package.loaded`,
  `package.preload`, and `package.searchers`.
- Invariant 11, built in M6.4: `crates/lunite/tests/work_units.rs` runs each operator and each
  library function whose work grows with its data on large data under a limit of 1,000, and does the
  same for lookups, calls, constructors, compiling, and a loop collection with its finalizers. Each
  must stop. It lists the operations whose work doesn't grow, which must finish, and fails when a
  library function is in neither group. It also stops work on tuples and lists of 60 levels that
  each hold the level below twice, which would take 2^60 steps. For the same count on every target,
  the test kit holds 21 scripts with the exact number of instructions and work units that each
  takes. Seven of them ask for more than 2^32 units, and four of those must then stop at a memory
  limit, which 32 bits don't hold either. A test checks them wherever Rust's tests run, and the web
  harness in a browser ([`../04-quality.md`](../04-quality.md#lunite-testkit)).
  [`vm.md`](vm.md#tests), [`memory.md`](memory.md#tests), [`stdlib.md`](stdlib.md#tests), and
  [`lunite.md`](lunite.md#tests) list the tests of each part's units, and of the tasks that pause.
- Invariant 12, built in M6.5: `crates/lunite/tests/process_memory.rs` runs hostile scripts on
  Linux, each in a process of its own, and compares the peak of the memory that the process had,
  which the system reports, with 3 times the limit. One test runs 46 scripts that fill the memory
  with objects, or make buffers of the size of the limit, under a limit of 8 MB. Another runs the
  364 operators and library functions of `crates/lunite/tests/operations/mod.rs` under a limit of
  512 KB, on data of three sizes, up to 87% of the limit.
- Invariant 13, built in M6.5: two tests of the same file start each process under `ulimit -v`,
  with 256 MB of addresses. The process reserves all but a few of them and gives its state no memory
  limit. With 4 MB left, 30 scripts fill the memory with objects, and each must get
  `not enough memory` through `pcall`. Two more scripts check what a refusal puts off: a loop
  collection that the system refuses changes nothing, and a later one frees the loops; and a
  finalizer whose look at the weak tables it refuses runs once a later collection has the memory.
  With 1 MB left, the 364 operators and library functions run on data of 45% and 85% of it, and each
  must finish or get that error. The process, and in the first test the state too, must then go on.
- Invariant 14, since M6.6: the test of nested calls, which [`vm.md`](vm.md#tests) describes for its
  invariant 23, runs each kind of nested call past the limit on a thread with exactly that stack.
  Threads of 256 KB hold the parser and the compiler at their nesting limits
  ([`syntax.md`](syntax.md#tests)).
- Invariant 15, built in M6.9: `hostile_sandbox.rs` tries to change every name of the library, in a
  state with each flag of `Libraries` beside `BASE` and in one with `ALL`. It sets each name to
  `nil`, to a number, and to another function in six ways: by an assignment to the name, by an
  index, with `rawset`, in a chunk of `load` as source text and as binary, and through the
  `__newindex` of another table. It does the same to a new field of each library, and to the
  metatables of the types. Each write must raise its exact error, every value must be the same
  afterward, and a call of each library must work. The same file checks the settings of `package`
  that a script may change; the host's changes before, between, and during its calls; that only
  `debug` gets a script around the rule; and that a hostile script crate can't change what another
  one's call of `string.upper` does. `tests/extensions/read_only.lit` prints each kind of error in a
  script, and [`stdlib.md`](stdlib.md#tests) and [`vm.md`](vm.md#tests) list the tests of each
  part.
- Invariants 2 and 12, for each operation: `crates/lunite/tests/memory_limits.rs` runs the same
  364 on every target under many memory limits, from none left to just enough. Each run must end
  with its normal result or the limit's error, and leave the state as large as a run without a
  limit does. `crates/lunite/tests/room.rs` does this for the embedding API's conversions.

Built in M3.5 for invariants 2, 3, and 8, apart from the patterns, which M3.7 built, and a
coroutine that a script resumes, which M3.13 built with the `coroutine` library. M3.7 stops a
pattern that backtracks 2^25 ways at the instruction limit in `find`, `match`, `gmatch`'s iteration
function, and `gsub`, each inside `pcall`, and runs the same pattern to its match where the first
way it tries matches. For each of the
memory and instruction limits, `hostile_sandbox.rs` finds the least limit that a piece of work runs
within, by bisection, in a plain call, inside `pcall`, inside `xpcall` with `print` as its message
handler, and inside a `__tostring` metamethod, and since M3.13 inside a coroutine that
`coroutine.resume` runs and one that a function of `coroutine.wrap` runs. The host calls `pcall`,
`xpcall`, `tostring`, `coroutine.resume`, and the wrapped function itself, so the only Lua code the
call runs is the work's, and one unit less stops it inside them.
It stops endless loops, recursion, a doubling string, and growing tables in each context, keys
crafted to collide under a known seed, and a list repeated past the limit before it is made. Every
allocation of scripts that make tables, closures, cells, strings, IDs, lists, tuples, sets, and
frames stops at the memory limit under 1,024 limits in a row. It also checks the source size
through `Lua::load` and `load`, a reader that never ends, the memory of reading a source, a
finalizer that counts against the call it runs in, and the warning of a dropped state whose
finalizers a limit stops. Since ADR-0112 (a chunk's name counts once), a default state loads a text
of 10,001 functions that is its own name, and a script that keeps one function of each long text
still stops at the memory limit. `crates/vm/tests/coroutines.rs` checks both limits one unit past a
coroutine that the host resumes, and limits inside a coroutine inside protected calls.
