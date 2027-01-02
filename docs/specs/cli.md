# Subsystem: `lunite-cli`

`lunite-cli` builds the `lunite` command: one binary that runs scripts, checks them, creates script
crates, and starts the editor servers, for Linux, Windows, and macOS on x86-64 and AArch64
(ADR-0027: six platforms, where the library alone serves Android, iOS, and the web). It parses its
own arguments, with no third-party parser (ADR-0002). It is the only crate that reads environment
variables, writes to standard output and standard error, or starts another program: `cargo`, to list
the crates of a project (ADR-0081: Lunite packages are Rust crates, managed by Cargo). The first
command, `parse`, came in M1.10, `run` in M2.19, the interactive prompt, which `lunite`
starts without a command, in M3.24, `new`, `init`, and `sync` in M4.6, `explain` in M5.6,
`primer` in M5.7, and `test` in M5.9; each later command lands with its milestone.

## Why one binary

Users install one program and learn one set of conventions: the same flags for paths, output
format, and configuration on every command, and the same exit codes. Each command is a thin layer
over a library crate, so the binary holds little logic of its own and its behavior is tested where
the logic lives.

## Commands

| Command | Does | Lands in |
| :- | :- | :- |
| `lunite parse <file>` | Reports syntax errors; `--tree` prints the lossless tree, and `--format json` reports the errors as JSON | M1.10, M5.5 |
| `lunite run [options] <script> [args...]` | Runs a Lunite script with every library, like PUC-Rio's `lua`, with `arg` set the same way; `-W`, `-e`, `-l`, `--sandbox`, `--seed`, `--memory`, `--instructions`, `--format json`, and `--jit`. With no script, inside a script crate, runs its `src/main.lit`. From M6.11 on, a script gets files and the shell only from a flag | M2.19, M3.23, M4.6, M5.3, M5.5, M6.11 |
| `lunite test [options] [paths...]` | Runs each script directly in `tests/`, or each path given, as a test, in a state of its own; `--seed`, `--memory`, `--instructions`, and `--format json` | M5.9 |
| `lunite check [paths...]` | Type checks files and reports `P`, `C`, and `T` diagnostics | M12.10 |
| `lunite lint [paths...]` | Runs the lint rules; `--fix` applies certain fixes | M13.6 |
| `lunite fmt [paths...]` | Formats files in place; `--check` reports instead | M13.6 |
| `lunite sast [paths...]` | Runs the security rules | M14.6 |
| `lunite lsp` | Starts the language server on standard input and output | M15.7 |
| `lunite dap` | Starts the debug adapter on standard input and output | M16.5 |
| `lunite new <path>` | Creates a script crate in a new folder: `Cargo.toml`, `src/lib.rs`, `src/scripts.rs`, `src/init.lit`, and `src/main.lit` | M4.6 |
| `lunite init` | Makes the current folder a script crate, leaving its files as they are; in a folder with a `Cargo.toml`, adds the `[package.metadata.lunite]` table and the dependency on `lunite-package`, keeping its comments and layout | M4.6 |
| `lunite sync` | Writes the crate's `src/scripts.rs` from its `Cargo.toml` and its modules | M4.6 |
| `lunite explain <code>` | Prints the page of a diagnostic code | M5.6 |
| `lunite primer` | Prints one page on how Lunite differs from Lua and from Python; from M7.6 on, a reference of at most 4,200 bytes, about 1,500 tokens | M5.7 |
| `lunite api [name]` | Lists the library's modules, or prints one function's signature and an example (ADR-0095) | M7.6 |
| `lunite outline <file>` | Prints a file's signatures without its bodies (ADR-0095) | M7.6 |
| `lunite mcp` | Serves three tools to an AI application on standard input and output (ADR-0104) | M7.8 |
| `lunite [options]` | Without a command, starts an interactive prompt when standard input is a terminal or `-i` asks for it, and otherwise runs standard input as a script (ADR-0033); `--sandbox`, `--seed`, `--memory`, and `--instructions` | M3.24, M5.3 |

The checking commands share `--format text|json|sarif` and `--settings <file>`, which names a
`Lunite.toml`. With no paths, they check the files that `include` in its `[tools]` names; in a
script crate without it, its `src/`, `tests/`, and `examples/`; and otherwise every `.lit` file
under the current directory.

`lunite` has no commands for dependencies: `cargo add`, `remove`, `update`, `tree`, `vendor`, and
`publish` do that work (ADR-0081). ADR-0082 settles `new`, `init`, `sync`, the settings in
`Lunite.toml`, and how `lunite` runs Cargo. The commands that ask Cargo for a project's crates share
`--locked`, which fails instead of changing `Cargo.lock` or `src/scripts.rs`, and `--offline`, which
starts no network operation. Both go to Cargo as they are, as
[`package.md`](package.md#how-lunite-finds-the-crates) describes.

## Help and usage errors

Built in M1.10 as described here, in `crates/cli/src/args.rs`. `lunite --help`, or `-h`, prints
the help on standard output and exits with 0, and so does `--help` among a command's options. A
command line that names no command `lunite` has, or gives a command an option it doesn't know or
an argument too many or too few, is a usage error: the binary prints `lunite:`, what is wrong,
and the help on standard error, and exits with 2. So is an option of `run` that takes an argument,
`-e` or `-l`, with none after it, or with one that starts with `-`, as in `lua`:
`option '-e' needs an argument`. Since M5.3, `--seed`, `--memory`, or `--instructions` with nothing
after it gives the same message. Each takes the next argument, which must be a whole number in
decimal, digits only, that an unsigned 64-bit integer holds. Any other argument, such as one with a
sign, a point, an exponent, or a space, is a usage error too:
`option '--seed' needs a whole number from 0 to 18446744073709551615, not '-1'`. `--seed=7` is an
unknown option. Since M5.5, `--format` takes the next argument too, and any but `text` and `json`
is the usage error `option '--format' needs 'text' or 'json', not 'xml'`.

Since M3.24, a command line that is empty, or starts with an option of the prompt, names no command:
it starts the prompt or runs standard input, as
["The interactive prompt"](#the-interactive-prompt-adr-0033) says. Those options are `-i` and
`--sandbox`, and since M5.3, `--seed`, `--memory`, and `--instructions`. Among them, `--help`
prints the help, any other option is the usage error `unknown option`, and an argument that isn't
an option is the usage error `unexpected argument 'x': the prompt takes no file`, since a script
runs with `lunite run`. Since M4.6, `new` without a path is the usage error
`no path for the new crate`, one with two is `unexpected argument 'b': new creates one crate`, and
an argument of `init` or `sync` is
`unexpected argument 'game': init works on the crate of the current folder`. A path of `new` that
starts with `-` goes after `--`. Since M5.6, `explain` without a code is the usage error
`no code to explain`, one with a code that no page has is `unknown code 'P9999'`, and one with two
is `unexpected argument 'P0002': explain prints the page of one code`. Since M5.7, `primer` with an
argument is `unexpected argument 'lua': primer prints one page`.

The arguments are `OsString`s, so a file's name need not be valid UTF-8; a message shows each run
of bytes in a name that isn't valid UTF-8 as U+FFFD. An argument that starts with `-` and has more
after it is an option, so a lone `-` is a file's name, not standard input.

## `lunite parse`

Built in M1.10 as described here, in `crates/cli/src/parse.rs`. `lunite parse <file>` reads the
file as `lua` reads a script, so a UTF-8 byte order mark and a first line that starts with `#` are
trivia, the bytes between tokens that the parser skips, as it skips spaces and comments. It
reports each of the file's lexical and syntax errors on standard error, in the text format of
[`diagnostics.md`](diagnostics.md#the-text-format):

```text
broken.lit:2:1: error[P0013]: 'then' expected near 'print'
2 | print(x)
  | ^^^^^
```

- Since M5.1, an error that Python's syntax caused, such as `elif`, also shows what to write
  instead, after `= hint:` (ADR-0083: hints for Python's syntax and names, beside messages that
  don't change). [`syntax.md`](syntax.md#pythons-syntax-adr-0083) lists them.
- The errors come in the order PUC-Rio Lua 5.5.1's parser meets them, so the first is the one
  PUC-Rio's `lua` reports for the same file. The command exits with 1 when the file has an
  error, and prints nothing and exits with 0 when it has none.
- It reads under the default limits of `lunite-syntax`, the sandbox's, so a file over 16 MB,
  16,777,216 bytes, is one it can't read, with status 2. It stops reading one byte past the limit,
  so a file that never ends, such as `/dev/zero`, takes no more memory than that. A file whose
  lexing and parsing would take more memory than the default budget, 2,952,790,016 bytes, is
  refused the same way, with the syntax crate's message, such as
  `lunite: cannot read 'f.lit': reading the source takes more memory than the budget of
  2952790016 bytes`. Every kind of 16 MB input without an error that was measured reads within it,
  but one with an error in every two bytes, such as `x;` repeated, doesn't
  ([`syntax.md`](syntax.md#the-budget-for-the-memory-of-reading-a-source)).
- `--tree` prints the lossless tree on standard output, before the errors, for a file with errors
  too. That is the syntax tree that keeps every byte of the file, which the formatter and the
  language server will read ([`syntax.md`](syntax.md#lossless-tree)). Each node, token, and piece
  of trivia takes a line, indented two spaces for each node it is in. A node's line gives its
  kind, and a token's its kind, its span in bytes, and its bytes, quoted; the token's leading
  trivia, then its trailing trivia, follow it one level deeper, in the same form. The tree of
  `local x = 1` and a line break is:

  ```text
  Chunk
    Block
      LocalStat
        Local 0..5 "local"
          trailing Whitespace 5..6 " "
        AttNameList
          AttName
            Name 6..7 "x"
              trailing Whitespace 7..8 " "
        Equal 8..9 "="
          trailing Whitespace 9..10 " "
        ExprList
          LiteralExpr
            Integer 10..11 "1"
    Eof 12..12 ""
      leading LineBreak 11..12 "\n"
  ```

  The kinds are the names of the variants of `NodeKind`, `TokenKind`, and `TriviaKind` in
  `lunite-syntax`. In the quotes, `"` and `\` are escaped, each character a terminal wouldn't
  show as itself is written as Rust's `char::escape_debug` writes it, such as `\n` or `\u{feff}`,
  and each byte that isn't part of valid UTF-8 as `\x` and two hexadecimal digits, such as `\xff`.
  So writing out the quoted bytes in order, each token's leading trivia first, gives back the file.
  The printer walks the tree with a stack of its own, so no depth of nesting can overflow the call
  stack.
- The options and the file come in any order, and after `--`, every argument is the file, so
  `lunite parse -- --tree` reads a file named `--tree`.

A command's output, such as the help and the tree, goes to standard output, and its diagnostics and
errors go to standard error once that output is written, as `rustc` and `luac` write theirs. So
`lunite parse --tree f.lit > tree.txt` saves the tree and still shows the errors. Standard output
is buffered, and a write to it that fails, such as to a pipe whose reader has closed, ends the
command with `lunite: cannot write the output:` and the reason, and status 2.

## `lunite run`

Built in M2.19 as described here, in `crates/cli/src/run.rs` (ADR-0057: a chunk's arguments, and a
script run as `lua` runs one). `lunite run [options] <script> [args...]` runs a script as
PUC-Rio's `lua` runs one, in a state with the base library, the only library built then, made with
the embedding API's `Options::default()`. Since M3.22 it makes the state with `Options::trusted()`:
every library, every file, and no memory, instruction, or source-size limit, as `lua` has them
(ADR-0030: finite limits by default, with `Options::trusted()` for `run`; ADR-0075: a trusted
state reaches every file). The script's own file is still read under `lunite-syntax`'s default
limits, as the next points say.

- The options come before the script: `-e`, `-l`, and `-W`, which the points below describe,
  `--sandbox`, `--help`, which prints the help, and since M5.3, `--seed`, `--memory`, and
  `--instructions`, which
  ["Runs that repeat, and their limits"](#runs-that-repeat-and-their-limits-adr-0084) describes. The
  script's name ends them, and every argument after it goes to the script, whatever it looks like,
  so `lunite run main.lit --help` gives `--help` to `main.lit`. After `--`, the next argument is the script. Without a script, `run` runs
  the code of its `-e` options and ends, as `lua -e` does. Since M4.6, without an `-e` either, it
  runs the program of the script crate that the current folder is in, as
  ["Script crates"](#script-crates-new-init-sync-and-run-adr-0082) says, and outside one, it is the
  usage error `no script to run`. A lone `-` names a file, as the rule above says, where `lua` reads
  standard input. `lua`'s `-i`, `-v`, and `-E` are not options of `run`, so each is the usage error
  `unknown option`.
- It reads the script as `parse` reads a file, so a file over 16 MB is one it can't read, with
  status 2. As `lua` does, it skips a UTF-8 byte order mark and a first line that starts with `#`,
  such as a `#!` line, and keeps that line's line feed, so line numbers stay the file's. The chunk's
  name is `@` and the path as the command line gives it, so messages name the script as the user
  wrote it: `lunite run src/main.lit` reports `src/main.lit:3:`.
- The global `arg` holds the command line as `lua` sets it: the script at `arg[0]`, the arguments
  after it at `arg[1]` and up, and the program's name and the arguments before the script at
  `arg[-1]` and down (ADR-0024: `arg` keeps Lua's layout). Without a script, the program's name is
  at `arg[0]`, and every argument after it at 1 and up, as `lua` puts them. The script also gets
  the arguments after it as `...`, read back from `arg` once `LUNITE_INIT` and the options have
  run, as the points below say. Each is a string of the bytes the operating system gives, so an
  argument that isn't valid UTF-8 keeps its bytes on Unix. For `lunite run -W main.lit a b`,
  `...` holds `a` and `b`, and `arg` holds:

  ```text
  arg[-3]  lunite
  arg[-2]  run
  arg[-1]  -W
  arg[0]   main.lit
  arg[1]   a
  arg[2]   b
  ```

- What the script prints goes to standard output as each `print` ends, as `lua` flushes its output
  after each, and the finalizers that run when the script ends print too. A write that fails, such
  as to a pipe whose reader has closed, stops the script, and the binary ends with
  `lunite: cannot write the output:`, the reason, and status 2, and the finalizers still waiting
  don't run. `lua` stops there too: the signal `SIGPIPE`, which Unix sends a program that writes to
  a pipe with no reader, ends it. Since M3.26, the output sink stops the script by returning
  `ControlFlow::Break`, and the binary returns from `main` (ADR-0079: an output sink may stop the
  script).
- Warnings start off, as in `lua`. With `-W`, or after `warn("@on")`, each goes to standard error
  as `Lua warning: ` and the warning, and `warn("@off")` turns them off again. As `lua` does, `run`
  turns them off once `LUNITE_INIT` has run, whatever it did with them, and `-W` turns them on
  where it stands among `-e` and `-l`, so `-e "warn('x')" -W` shows no warning.
- A script that doesn't compile, or raises an error that nothing catches, writes `lunite:` and
  the message to standard error, after its output, and exits with 1, and so does the code of `-e`,
  `-l`, or `LUNITE_INIT`, which then stops the run before the script. `lua` adds a stack
  traceback, which `run` doesn't print.
- Built in M3.16 (ADR-0068: `lunite run` grants every file and the rest of `os`, and exits with
  the status of `os.exit`): the state gets `FileAccess::Unrestricted` and the rest of `os`, so the
  script reaches every file, command, and temporary file the process may, as under `lua`. What it
  writes to `io.stdout` or with `io.write` goes to standard output in order with what it prints,
  what it writes to `io.stderr` goes to standard error, and `io.stdin`, `io.read`, and `dofile` or
  `loadfile` without a name read standard input. `os.exit(n)` ends the binary with the low 8 bits of
  n as its status, on every system, so `os.exit(-1)` gives 255 (ADR-0078: the low 8 bits of
  `os.exit`'s status on every system, so that the binary returns from `main`). With
  `os.exit(n, true)` the state is dropped first, which runs the finalizers still waiting, as
  `lua_close` runs them; without it, none runs, as C's `exit` ends `lua`. Either way, `os.exit`
  writes what the open files' buffers hold first.
- Built in M3.17 (ADR-0070: the host's loader, the default path, and two searchers): the state gets
  `package` and `require` with `FileAccess::Unrestricted` as its loader, so `require` finds a
  script's modules in `./?.lit` and `./?/init.lit` from the current folder, as `lua` finds them,
  but not the modules of a Lua 5.5 installation, which `lua`'s default path also searches.
- Built in M3.19 (ADR-0072: the `debug` library, granted with `Options::debug`): the state gets
  `debug`, as `lua` has it. `debug.debug` reads its commands from standard input and writes its
  prompt and errors to standard error, and a traceback of the script's main thread ends with
  `[C]: in ?`, as under `lua`.
- Built in M3.20 (ADR-0073: precompiled chunks only when the host grants them): the state gets
  precompiled chunks, so the script may load and dump precompiled chunks, and the script
  itself may be one, as `string.dump` writes it, read with `ChunkMode::TextOrBinary`. As
  `luaL_loadfilex` does, `run` drops the line feed of a first line that starts with `#` when a
  precompiled chunk follows it, so `#!` and a chunk make a script that runs. A precompiled script
  holds no source, so its errors show their message and hint without a source line.
- Built in M3.21 (ADR-0074: libraries granted with a set of flags): the state gets
  `Libraries::ALL`, every library, with `FileAccess::Unrestricted` as the policy of every
  function that names a file, which grants what the four items above describe.
- Built in M3.23, in the order of `lua`'s `pmain`: `run` sets `arg`, runs `LUNITE_INIT`, takes
  the options `-e`, `-l`, and `-W` in the order given, and only then reads the script, compiles
  it, reads its arguments from `arg`, and runs it. So an `-e` can write the script's file, and a
  script that can't be read is reported after the options' output.
- Built in M3.23: `-e code` runs the code in a chunk named `=(command line)`, as text only, as
  `lua`'s `dostring` reads it, so its errors read `(command line):1:`. The code may follow the
  option at once, as in `-eprint(1)`, and so may the name of `-l`.
- Built in M3.23: `-l mod` calls the global `require` with `mod`, and stores its first result in
  the global `mod`, and `-l g=mod` stores it in `g`. Without `=`, a version after the name's first
  `-` is left out of the global's name, as Lua 5.5.1's `lua` leaves it out, so `-l json-2` stores
  `require("json-2")` in `json`. `run` calls `require` itself, as `lua` calls it from C, so an
  error it raises names no place: `lunite: module 'x' not found:` and the paths it tried. It sets
  the global with the global table's metamethods, as `lua_setglobal` does. Since M6.9 no code
  changes `require` or a global that names a library (ADR-0098: a read-only standard library). So
  `-l string`, whose global holds the library already, sets nothing, and `-l string=mod` gives
  `cannot set 'string': the standard library is read-only`.
- Built in M3.23 (ADR-0024: `run` reads `LUNITE_INIT`): the code of `LUNITE_INIT` runs after
  `arg` is set and before the options, in a chunk named `=LUNITE_INIT`, as text only. When the
  value is `@` and a file's name, `run` reads that file as it reads a script, a precompiled chunk
  included, in a chunk named `@` and the name, and a file it can't read ends the run with status 2.
  On Windows, a name that isn't valid Unicode names no file. `run` reads neither `LUA_INIT_5_5` nor
  `LUA_INIT`.
- Built in M3.23: the script gets as `...` the values of `arg` from `arg[1]` to `arg[#arg - 1]`,
  read raw, as `lua`'s `pushargs` reads `arg[1]` to `arg[#arg]`, since `#` counts from 0 here
  (ADR-0023: indexes that start at 0). So `-e "arg[1] = 'x'" main.lit a` gives `main.lit` the
  argument `x`. `arg` is read as a global, and its length with `__len`, as `lua` reads them, so an
  `arg` that isn't a table gives `'arg' is not a table`, and a length that isn't an integer gives
  `object length is not an integer`. `run` reads no more than 1,000,000 arguments, PUC-Rio Lua
  5.5.1's `LUAI_MAXSTACK`, and refuses more with `stack overflow (too many arguments to script)`,
  the message of `lua`'s `luaL_checkstack`. Fewer can still overflow the VM's stack of 1,000,000
  slots, which holds the function, its arguments, and the registers of the script's chunk (the
  slots for its locals and temporary values), and then give `stack overflow`: a chunk of three
  registers takes 999,996 arguments, and fails with 999,997. The point where one message gives way
  to the other differs from `lua`'s, which also counts the slots its stack already uses, a number
  the embedding API doesn't show.
- Built in M3.23 (ADR-0030: `--sandbox` uses the defaults): `--sandbox` makes the state with
  `Options::default()`: `Libraries::SAFE`, no file, and the finite limits, 256 MB of memory,
  1,000,000,000 instructions for each call `run` makes into the state, such as the one that runs
  the script, and 16 MB of source for a chunk the script loads. It keeps the process's standard
  streams, so `print` still writes to standard output. A sandboxed script has no `io`, so
  `io.open` raises `attempt to index a nil value (global 'io')`, and its `require` finds no file,
  so `-l mod` gives `module 'mod' not found`. `run` reads the script and the file of
  `LUNITE_INIT` as text only, as a default state reads every chunk, so a precompiled one gives
  `attempt to load a binary chunk (mode is 't')`. `LUNITE_INIT` still runs, in the sandboxed
  state.
- Built in M2.20, in `describe` in `crates/cli/src/run.rs`: after a runtime error's message come
  where it points in the script and its hint, in the text format of
  [`diagnostics.md`](diagnostics.md#the-text-format) (ADR-0029: runtime errors with their source
  line, a caret, and a hint):

  ```text
  lunite: main.lit:3: attempt to index a nil value (local 't')
   --> main.lit:3:7
  3 | print(t.x)
    |       ^^^
  ```

  The location's offsets count from where the code starts, after a byte order mark and a `#` line,
  so the lines are the file's, but a byte order mark takes no column, where `parse` counts its
  three bytes. Only an error in the script's own chunk shows a source line, since `run` holds no
  other chunk's source: an error in a chunk the script loaded with `load` shows its message and its
  hint alone, and so does an error in the code of `-e`, every chunk of which shares one name, or of
  `LUNITE_INIT`. A chunk that the script loads under the script's own chunk name, `@` and its
  path, can't be told apart from the script, so an error in it shows the script's line at its
  offsets.
- Built in M5.1, in `Uncompiled` in `crates/cli/src/run.rs`: a syntax error that keeps a chunk from
  compiling shows its place, its source line with carets, and its hint after its message, in the
  same format:

  ```text
  lunite: main.lit:4: 'then' expected near 'end'
   --> main.lit:4:1
  4 | end
    | ^^^
    = hint: write `then` in place of the `:` at the end of line 2
  ```

  `run` has the text of each chunk that it compiles itself, so the code of `-e` and of
  `LUNITE_INIT`, and the file that `LUNITE_INIT` names, show theirs too, with the name that the
  message gives them. The state's error holds only the message, so `run` reads the text again to
  find the rest, which happens only after an error. An error that the compiler finds and the parser
  doesn't, such as a `goto` with no label, shows its message alone, and so does an error in a
  precompiled chunk or in a file that `require` or `load` reads.

## Script crates: `new`, `init`, `sync`, and `run` (ADR-0082)

A script crate is a Rust crate that also holds Lunite modules
([`package.md`](package.md#script-crates-and-modules)). ADR-0082 (what script crates leave open,
settled) gives `lunite` four commands for one, and leaves everything else to Cargo. Built in M4.6
as described here, in `crates/cli/src/project.rs` and `crates/cli/src/create.rs`.

**Finding the crate.** `sync`, `run` without a script and without `-e`, and since M5.9 `test`, work
on the crate of the closest `Cargo.toml`, in the current folder or a folder above it. When that file
has no `[package.metadata.lunite]` table, or there is no such file, the folder isn't in a script
crate: `run` gives its usage error, `sync` fails with a hint that names `lunite init`, `test` runs
the tests of the current folder, and none starts Cargo. A file that `lunite-toml` can't read may
still be one that Cargo reads, so `lunite` then asks Cargo. In a workspace, the crate is the member
whose folder it is, not the whole workspace.

**`lunite new <path>`** creates the folder, and any above it that are missing, and writes five
files:

| File | Holds |
| :- | :- |
| `Cargo.toml` | The package, named after the folder, an empty `exports`, and the dependency on `lunite-package` at the version of this `lunite` |
| `src/lib.rs` | The two lines that expose the modules: `mod scripts;` and `pub use scripts::PACKAGE;` |
| `src/scripts.rs` | The list of the modules, as `lunite sync` writes it |
| `src/init.lit` | The root module, which returns a table with one function, `greeting` |
| `src/main.lit` | The program, which prints `Hello, world!` with that function |

- It refuses a path that exists, a path that ends in `..`, which gives the crate no name, and a
  folder whose name no script crate can have, such as `my.game` or `string`, before it writes
  anything.
- It adds no `.gitignore`, starts no Git repository, and doesn't add the crate to the `members` of a
  workspace around it. Cargo's own message says how to do the last.

**`lunite init`** makes the current folder a script crate. It changes no file that is there, except
that it adds two entries to a `Cargo.toml`: the `[package.metadata.lunite]` table with an empty
`exports`, and `lunite-package` under `[dependencies]` unless it is there. Every other byte of that
file stays, comments and layout included.

- It writes the files of `new` that are missing. The two `.lit` files go only in a crate that has no
  module and no program yet.
- It never edits a Rust library that is there. When the library lacks `mod scripts;`, `init` prints
  the lines to add. It reads the library's path and name from `[lib]`.
- It refuses a folder that is a script crate already, a `Cargo.toml` that names no package, such as
  that of a workspace, one that `lunite-toml` can't read, and a library whose name is a standard
  library's.

`new` and `init` don't start Cargo, so both work without a network. They write `Cargo.toml` last, so
a failure before that leaves no crate that is half made. The list that `init` writes names no
dependency, because only Cargo can say which of them are script crates: the next `run` or `sync`
adds them.

**`lunite sync`** writes `src/scripts.rs` and says whether that changed it.
[`package.md`](package.md#the-crates-rust-side) gives the file's text.

- It writes the file only when its text would change. A file whose lines end as on Windows, which
  Git can cause, counts as the same text.
- It never replaces a file that doesn't start with the line that `lunite sync` writes, and never
  writes through a symbolic link.
- With `--locked`, a file that is out of date is an error that names it, and nothing is written.

**`lunite run`** without a script does what `sync` does, without saying so, and then runs
`src/main.lit` as it runs a script. The differences from a script are:

- The program belongs to its crate, so its `require` finds the crate's modules, private ones
  included, those that its dependencies export, and nothing in `package.path`.
- Its path, in `arg[0]` and in messages, is relative to the current folder when the file is inside
  it, such as `src/main.lit`. The options of `run` are before it in `arg`, `--locked` and
  `--offline` included. The command line has no place for arguments to the program, since the first
  argument that isn't an option is a script.
- An error in the program shows its source line. An error in one of the crate's modules shows its
  message and hint alone, as one in any chunk that `run` doesn't hold.
- A crate without `src/main.lit` fails, with a hint.

`lunite run <script>` runs any script by its path as a loose script, even one inside a script crate.
To find the crate, it would start Cargo in the project's folder, where Cargo's settings can name a
program to run, even with `--sandbox`. `lunite test <path>` runs a script that needs its crate.

`--locked` and `--offline` are options of `run`, `test`, and `sync`. With a script or `-e`, `run`
starts no Cargo, so they do nothing there.

**Errors.** Cargo writes its messages to standard error itself. When it fails, `lunite` adds nothing
and exits with 1. An error in a crate's `Cargo.toml` or layout is a diagnostic with an `M` code, at
the closest key that the file holds:

```text
Cargo.toml:9:1: error[M0003]: `exports` names `rules`, but the crate `game` has no such module
9 | exports = ["rules"]
  | ^^^^^^^
  = hint: add the file `src/rules.lit`, or take the name out of `exports`
```

In a `Cargo.toml` that `lunite-toml` can't read, the message ends with the key, such as
``(at `package.metadata.lunite.exports`)``, and the place is the start of the file.

## The interactive prompt (ADR-0033)

ADR-0033 (an interactive prompt in M3) gives learners a place to try code before they write a file.
Built in M3.24 as described here, in `crates/cli/src/prompt.rs`:

- `lunite` without a command starts the prompt when standard input is a terminal, which
  `std::io::IsTerminal` tells, or when `-i` asks for it, as `lua -i` does, so tests can pipe lines
  into it. Otherwise it runs standard input as a script, as the last point describes.
- The state is made as `lunite run` makes it, with `Options::trusted()`, or with the defaults
  under `--sandbox` (ADR-0030: finite limits by default, with `Options::trusted()` for `run`), and
  since M5.3 with the seed and the limits that `--seed`, `--memory`, and `--instructions` set. Its
  `arg` holds the program's name at 0 and the options after it, as `lua` sets it without a script,
  and `LUNITE_INIT` runs before the first prompt; an error in it ends the binary with status 1
  before the prompt starts. Each chunk gets no arguments as `...`.
- The prompt writes a banner, `Lunite` and the binary's version, then `>>> ` before each chunk
  and `... ` before each line that continues one, as Python's prompt does. The banner, the prompts,
  and the errors go to standard error, as Python writes them, and standard output holds only what
  the code prints and the values the prompt writes, so piped output holds no prompt. `lua` writes
  its prompts, `> ` and `>> `, and its banner to standard output; it writes its banner with `-i`
  too, as the prompt here does.
- The prompt reads a line at a time, without its line feed, or carriage return and line feed. It
  tries the chunk first as an expression list after `return`, as `lua`'s `addreturn` does, and
  then as statements. When that fails with a syntax error whose message ends with `<eof>`, the
  chunk ended too soon, as `lua`'s `incomplete` decides, so the prompt reads another line after
  `... ` and tries again, as `lua`'s `multiline` does. `1 +` alone is a syntax error, as in `lua`,
  and `(1 +` continues. A chunk the input ends inside is reported with its error.
- Each chunk compiles with `TopLevel::Globals`, the option of `lunite-compiler` that makes the
  names its main function assigns globals, as if `global *` covered its top level but not the
  functions in it, which keep local scoping inside. Its `_ENV` is the session's table, an empty
  table whose `__index` is the state's globals, made before `LUNITE_INIT` runs. So `x = 1` on
  one line stores `x` in the session's table, and `x` on the next reads it there, while a name
  the session hasn't assigned, such as `print`, comes from the state's globals. A `local` stays
  local to its chunk, and `global` and `nonlocal` declarations work as in a file. From M8.3 on,
  reading a name that neither table holds is a compile error, and a name that an earlier line
  assigned counts as declared (ADR-0088: a name counts as declared when the environment holds it).
  The user chose this compiler option on 2026-12-11, over `global *` in each chunk, which would also
  make the names that the chunk's functions assign global.
- The values of a chunk that returns some are written on one line, separated by tabs, each as an
  f-string's `!r` writes it: a string quoted, as `string.format("%q")` writes it, and any other
  value as `tostring` writes it, `__tostring` included. A chunk that returns nothing writes no
  line. An error that writing a value raises is reported as a chunk's error is.
- Each chunk is named `<stdin-N>`, where N counts the chunks from 1, and a chunk's error is
  written without the program's name, as `lua`'s prompt writes it: its message, then where it
  points, its source line with carets, and its hint (ADR-0029: runtime errors with their source
  line, a caret, and a hint), as `run` writes a script's error. A chunk that doesn't compile shows
  its syntax error the same way since M5.1. The prompt keeps the source of the
  newest chunks, up to 16 MB in all, so an error in a function that an earlier chunk defined
  shows that chunk's line. After an error, the prompt goes on with the next chunk.
  `lua` names every chunk `stdin`, and shows no line.
- A chunk holds at most 16 MB, `lunite-syntax`'s default source length, its continued lines
  joined by line feeds. A longer one ends the binary with status 2 and
  `lunite: cannot read standard input: the input is longer than the limit of 16777216 bytes`,
  and standard input that can't be read ends it with status 2 and
  `lunite: cannot read standard input:` and the system's error.
- `os.exit` ends the binary with its status. The end of the input ends the prompt with status 0,
  after a line feed on standard error, where `lua` writes one to standard output.
- `io.stdin` reads the same standard input a line at a time, as it reads a terminal, so a chunk
  that calls `io.read` reads the lines after it, and the prompt reads the lines after those. Part
  of a line that `io.read` leaves stays in `io.stdin`'s buffer for the next read; `lua`'s prompt,
  when it reads with `fgets` from C's `stdin`, which `io.read` reads too, reads it as its next line
  instead.
- Line editing is the terminal's own: arrow-key history needs raw mode, which takes `unsafe`
  system calls, and the backlog holds it.
- When the prompt doesn't start, `lunite` reads standard input to its end, as `lua` does with
  no script and an input that isn't a terminal, and runs it as a chunk named `stdin`, with no
  arguments, after `arg` and `LUNITE_INIT`. It reads the input as `run` reads a script: at most
  16 MB, a byte order mark and a first line that starts with `#` skipped, and a precompiled chunk
  run, except under `--sandbox`, which reads text only. An error shows its source line, as a script's does:

  ```text
  lunite: stdin:3: attempt to index a nil value (local 't')
   --> stdin:3:7
  3 | print(t.x)
    |       ^^^
  ```

## A run that grants nothing by default (ADR-0099)

Today `lunite run` gives a script every file, the shell, and the environment. M6.11 makes the safe
run the default (ADR-0099: no files and no shell unless a flag grants them), and M6.10 adds the two
limits (ADR-0100):

| Flag | Grants or sets |
| :- | :- |
| `--read <dir>` | Reading the files in a folder; can be given more than once |
| `--write <dir>` | Reading and changing the files in a folder; can be given more than once |
| `--trust` | Everything that `run` grants today; the name is the agent's proposal |
| `--output <bytes>` | The most bytes a script may write |
| `--timeout <seconds>` | The longest a run may take |

- Without a flag, a script gets the finite limits of `Limits::default()`, and no files, no shell,
  and no environment variables.
- An error that a missing grant causes will name the flag that grants it.
- `--sandbox` stays, and changes nothing that the default doesn't do.
- Five points are open, and the owner settles them before M6.11 starts: whether `require` finds the
  modules in the script's own folder; whether the standard streams and `os.exit` work; whether the
  same default holds for the prompt, `-e`, standard input, and `lunite test`; what `--trust` is
  called; and in which folder Cargo starts for a script crate
  ([`package.md`](package.md#how-lunite-finds-the-crates)).

## Runs that repeat, and their limits (ADR-0084)

ADR-0084 (the errors of `run` as JSON, with flags for its seed and limits) lets a person or a tool
repeat a failure, and run code nobody has read yet. Built in M5.3 as described here, in
`options` in `crates/cli/src/run.rs`, three flags work with `lunite run`, for a script, the code of
`-e`, or the program of a script crate, and with `lunite` without a command, for a script on
standard input and at the interactive prompt. Since M5.9, they work with `lunite test` too, for
each test:

| Flag | Sets |
| :- | :- |
| `--seed <n>` | `Options::hash_seed`, which fixes the order `pairs` gives a table's keys in and the numbers `math.random` gives; without it, each run draws a new seed |
| `--memory <bytes>` | `Limits::memory`, the most bytes the state may hold |
| `--instructions <n>` | `Limits::instructions`, the most instructions and work units for each call into the state, such as the one that runs the script |

- Each flag takes a whole number in decimal, from 0 to 2^64 − 1. A missing or malformed one is a
  usage error, with status 2. Of a flag given twice, the last counts.
- Each limit flag sets its own limit and leaves the others as they are: none without `--sandbox`,
  and the defaults with it.
- A script that passes a limit ends with the limit's message and status 1, and no `pcall` catches
  the error ([`sandbox.md`](sandbox.md)):

  ```text
  lunite: instruction limit of 1000 reached in one call (Limits::instructions)
  ```

- `LUNITE_INIT`, each `-e`, the script, and each chunk at the prompt are calls of their own, so each
  gets the whole instruction limit. The memory limit is one for the state, and what the state holds
  before the script counts too, such as its libraries and `arg`. At the prompt, a chunk that passes
  a limit ends with the message, and the prompt goes on with the next chunk.
- A seed fixes nothing outside the state. A script that reads the time, a file, or a program's
  output can still differ between two runs with one seed.
- Until M6.11, use `--sandbox` to run code that nobody has read: the limits alone leave the script
  every file and every command. Its instruction limit also bounds the work of a script written to
  make table keys collide under a seed its author knows.

## JSON output of `run` and `parse` (ADR-0084)

Built in M5.5 as described here. With `--format json`, `run` and `parse` write each syntax
diagnostic, runtime error, or limit error as one JSON object, on one line of standard error, in the
form [`diagnostics.md`](diagnostics.md#the-json-format) gives. `--format text` is the default, and
of a flag given twice, the last counts. `run` takes the flag for a script, the code of `-e`, and a
script crate's program. The prompt always writes text, so `lunite` without a command doesn't take
the flag.

- Standard output holds the same bytes as without the flag, and the exit status is the same too.
- Without `--seed`, `run` draws the seed itself, and the object of an `error` or a `limit` reports
  it. Running the script again with that seed, the same arguments, and the same input gives the same
  object, unless the script reads something that changed.
- The script writes to standard error too, through `io.stderr` and warnings. `run` writes its object
  after everything the script wrote there, on a line of its own, so when the script left a line
  unfinished, `run` ends it first. It can't see what a program that the script started wrote, with
  `os.execute` for example, so an object can follow a line that such a program left unfinished.
- A script can write a line that looks like an object, and end with the status 1 by `os.exit(1)`. So
  a program that runs a script it doesn't trust can't be sure that an object came from `run`.
- `os.exit` ends the script without an error, so it writes no object. A usage error, a file that
  can't be read, output that can't be written, and what Cargo or a script crate's `Cargo.toml` gets
  wrong keep their text.

## `lunite test` (ADR-0085)

ADR-0085 (a test is one file in `tests/`) makes a test an ordinary script, which checks what it
needs with `assert`. A test passes when it ends without an error. Built in M5.9 as described here,
in `crates/cli/src/test.rs`:

```text
ok tests/open.lit
FAILED tests/score.lit
lunite: tests/score.lit:4: the bonus counts twice
output:
score: 30
1 passed, 1 failed
```

- **Which files.** With no paths, `lunite test` runs each `.lit` file directly in `tests/`: the
  crate's folder in a script crate, and otherwise the one in the current folder. It doesn't look in
  the subfolders of `tests/`, which hold the helpers that tests share, as in Cargo. A path names a
  file to run, wherever it is and whatever its extension, and a path to a folder is a file that
  can't be read. The options and the paths come in any order, and after `--` every argument is a
  path.
- **Order.** The tests run one after another, in the order of their paths, so two runs list them the
  same way. The command reads every file before it runs the first, so a mistyped path runs nothing.
- **State.** Each test gets a new state, made as `lunite run` makes one, with every library, every
  file, and the shell. `LUNITE_INIT` runs in it first. `arg` holds what it would for that test
  alone: the path at 0, and `test` before it. The tests share the current folder, the files, and
  standard input.
- **Crate.** In a script crate, a test sees the crate as a dependent does, with the crate's
  dev-dependencies too ([`package.md`](package.md#how-a-state-uses-the-graph)), and so do the
  helpers it finds through `package.path`. The command first does what `lunite sync` does, as `run`
  does, and takes `--locked` and `--offline`.
- **Limits and seed.** `--seed`, `--memory`, and `--instructions` apply to each test on its own, so
  an endless loop stops at its limit and the next test still runs. Without `--seed`, each test draws
  its own.
- **`os.exit`** ends only the test that calls it. The test passes when the status would be 0 for a
  process, and otherwise fails with `the test called os.exit with status 3`.
- **Text.** Each test gets a line on standard output as soon as it ends, and the last line counts
  them. Under a test that failed comes the error, as `run` shows one, and then what the test wrote
  through `print`, `io`, and warnings, in the order it wrote it. What a test that passed wrote isn't
  shown.
- **A long output.** Only its last 16 KB show, after a line that says how many bytes were left out,
  and the command holds no more than 48 KB of it. What a program that the test starts writes itself,
  as with `os.execute`, isn't held, so it shows at once.
- **JSON.** With `--format json`, each test is one object on a line of standard output, as
  [`diagnostics.md`](diagnostics.md#the-json-format) describes. No line counts them. A program that
  a test starts writes to the same standard output, so its lines can come between the objects unless
  the test sends them elsewhere.
- **Status.** The command exits with 0 when every test passes, with 1 when one fails, and with 2
  when it finds none, so a wrong folder can't look like success.

`lunite test` has no `--sandbox`. M6.11 asks the owner whether a test gets the safe default that
`lunite run` will have.

## `lunite explain` and `lunite primer` (ADR-0085)

Both print a page that is built into the binary, on standard output, so they work without a network
and without the repository. The pages are Markdown files in `crates/cli/pages/`, inside the crate,
because Cargo publishes only the files in a crate's folder.

- `lunite explain <code>`, built in M5.6 as described here, in `crates/cli/src/explain.rs`, prints
  the page of one diagnostic code, as `rustc --explain` does: what the code means, code that gives
  it, and that code fixed. Each code in the [registry](diagnostics.md#registry) has a page,
  `pages/codes/<code>.md`. The code's letter can be of either case, as with `rustc --explain`, so
  `p0026` works too. A code that doesn't exist is a usage error, with status 2.
- `lunite primer`, built in M5.7 as described here, in `crates/cli/src/primer.rs`, prints
  `pages/primer.md`, one page for a reader who knows Lua or Python, a coding agent included. It
  lists what differs from Lua, then what differs from Python, and each example is followed by the
  exact output or error it gives. It takes no argument but `--help`.

### The shape of a code page

A terminal shows the page as it is, with its Markdown, so its prose stays within 80 columns. Every
page has the same parts, in this order, and the tests read them:

1. The title, `# <code>: <name>`, with the name from the registry.
2. What the code means, the usual causes, and how to fix each.
3. `## Code that gives it`: the code, then the exact text that `lunite` reports for it, in a `text`
   block after `` `lunite parse` reports: `` for a `P` code and `` `lunite sync` reports: `` for
   an `M` code. The first line of the text has the page's code.
4. `## Fixed code`: the same code without the mistake.

The code of a `P` page is one script, in a `lua` block. The code of an `M` page is a script crate,
and the page shows only what matters. A `toml` block is the start of its `Cargo.toml`, a `text`
block of paths that start with `src/` lists its files, and a `rust` block is its `src/lib.rs`. In a
list of files, a line that is only `…` stands for the files with the numbers between those around
it, and a `…` in a path stands for a name of 100 letters. The tests add what the page leaves out:
the tables that every script crate needs, after those of the page, and each crate that a dependency's
`path` names.

### The shape of the primer

The primer is at most 12 KB (12,000 bytes), so that an agent can read it whole before it writes any
code, and like a code page, its prose stays within 80 columns. The tests read these parts:

1. `## If you know Lua` holds what differs from Lua, and `## If you know Python`, after it, what
   differs from Python. The first column of each table there holds what the reader would write in
   the other language, and the last column what to write in Lunite.
2. An example is a `lua` block, a whole script, and a `text` block right after it, with nothing
   between them but an empty line. The text is what `lunite run main.lit` writes, standard output
   and then standard error. The page has no other blocks.

The page names each Lua habit in the table of [`lint.md`](lint.md#library-positions), and each
Python habit that gets a hint: the names in [`vm.md`](vm.md#errors), and the syntax in
[`syntax.md`](syntax.md#pythons-syntax-adr-0083). It describes the binary it is part of, so a task
that changes what the page says changes the page too. M7.6 rewrites it as a reference that compares
Lunite with no other language (ADR-0095). That reference holds at most 4,200 bytes, which ADR-0106
sets to stand for 1,500 tokens.

## `lunite mcp` (ADR-0104)

M7.8 builds this command, for agents that have no shell. It serves the Model Context Protocol
(MCP), with which an AI application gives a model tools, on standard input and output (ADR-0104:
three tools over MCP). The application starts it, and the model calls its tools:

| Tool | Argument | What it gives |
| :- | :- | :- |
| `run` | The text of a script | What `lunite run` writes for it: its output, and its error if it fails |
| `check` | The text of a script | Every error found before a script starts, without running it. From M12.10 on, what `lunite check` prints |
| `docs` | A name, or nothing | What `lunite api` prints for the name, or without one, `lunite primer` |

- **Grants:** a script gets no files, no shell, and no environment variables. `--read` and
  `--write` grant folders, as for `lunite run`, to every script of the session. Only the person who
  starts the server can pass them. There is no `--trust`.
- **Limits:** memory, instructions, output, and time are limited in each call. The flags of
  `lunite run` change the limits, and a tool's arguments can't.
- **Separate runs:** each call runs in a new state. A script gets an empty standard input, and what
  it prints goes into the tool's result, because the server's own streams carry the protocol.
  `os.exit` ends the script and not the server.
- **One call at a time:** the server starts no thread, so it reads a message that cancels a call
  only after the script ends. The time limit bounds that wait.

## Exit status

| Status | Meaning |
| :- | :- |
| 0 | Success, and no diagnostic at error severity |
| 1 | A diagnostic at error severity, a script that raised an error, or a command on a script crate that failed: Cargo missing or failing, a file that `--locked` kept from changing, or a request that `new`, `init`, `sync`, or `run` refused, such as a path that exists. Since M5.9, a test that failed |
| 2 | A usage error, a file or standard input that couldn't be read, a file that couldn't be written, or output that couldn't be written, such as to a pipe whose reader has closed. A file of a script crate that `lunite` refuses to read, such as a link that leaves the crate, counts as one that couldn't be read. Since M5.9, no tests to run |
| n | `lunite run`, and `lunite` without a command, pass on the low 8 bits of the status from `os.exit(n)` |

## Environment

`lunite` reads `NO_COLOR`, which turns off colored output, and, since M3.23, `LUNITE_INIT` for
`lunite run`, since M3.24 for `lunite` without a command, and since M5.9 for each test of `lunite
test`. It works as `LUA_INIT` does for PUC-Rio's `lua`: a chunk of Lunite code, or `@` followed by a
file name, run before the options and the script. It doesn't read `LUA_INIT_5_5` or `LUA_INIT`,
which hold Lua 5.5 code (ADR-0024: the details Python's operators and 0-based indexes leave open).
In a script crate, since M4.6, `lunite` starts `cargo` from the `PATH`, which reads its own
variables, such as `CARGO_HOME`. The commands that only read a project, from M12.10, will also read
`CARGO_HOME`, and when it isn't set, `HOME`, or `USERPROFILE` on Windows, to find the folder they
start Cargo in ([`package.md`](package.md#how-lunite-finds-the-crates)). `lunite` reads no other
environment variable.

## Invariants

1. Every command exits with a status from the table above.
2. No argument list makes the binary panic.
3. `lunite run` prints what PUC-Rio's `lua` prints for the script's Lua 5.5 twin and the same
   arguments.
4. At the interactive prompt, a name one line assigns has its value on every later line.
5. No command runs a crate's Rust code or build script, and the commands that only read a project
   start no program that the project names.
6. With `--locked`, no command changes `Cargo.lock` or `src/scripts.rs`, and with `--offline`, no
   command starts a network operation.
7. Two runs of a script with the same seed, limits, arguments, and input write the same output, when
   the script reads nothing else that changes (M5.3).
8. `--format json` changes no byte of a script's standard output, and every object it writes parses
   (M5.5).
9. No global, loaded module, or changed library of one test that `lunite test` runs reaches another
   test. A file that one test writes does (M5.9).
10. Every example in the code pages and the primer gives what its page says (M5.6, M5.7).
11. `lunite mcp` writes only messages of its protocol to standard output, whatever a script does
    (M7.8).

## Tests

- End-to-end tests in `crates/cli/tests/` run the built binary with real arguments and files, and
  check its output and exit status. `tests/parse.rs` runs `parse` on valid and broken files, with
  and without `--tree`, every script in `tests/conformance/`, a missing file, and a folder.
  Since M5.1, it checks the hint under each error that Python's syntax causes.
  `tests/hostile_parse.rs` gives it a file of exactly 16 MB and one a byte longer, `/dev/zero`, a
  file whose name isn't valid UTF-8, a file with a sequence that would clear a terminal, and one
  line of 20,000 errors, whose text stays within a few hundred bytes for each. `tests/run.rs` runs
  `run` on scripts that read `arg` and `...`, with an argument that isn't valid UTF-8, that warn
  with and without `-W`, that raise an error or don't compile, that start with a `#` line or a byte
  order mark, that are precompiled chunks, alone or after a `#` line, and that leave finalizers for
  the end; on runtime errors with and without a hint, on an operand's line after the message's, in a
  chunk the script loaded, under a path the message cuts, and on a line that is 20,000 bytes long
  and holds an escape sequence; on a missing file, a folder, and a file of exactly 16 MB and one a
  byte longer; and with a standard output that is a closed pipe. It also checks that a line shows as
  soon as the script prints it. Since M3.16, it checks the status of `os.exit` with and without a
  code, its low 8 bits on every system, the finalizers that run only when the script asks to close
  the state, and a file's buffer written before the binary ends; standard input read by `io.read`,
  `io.lines`, `dofile`, and `loadfile`, standard error written by `io.stderr`, and `io.write` in
  order with `print`; a file outside the script's folder, `os.execute` and `io.popen` with exit
  codes and a signal, `os.tmpname`, and `io.tmpfile`; and a missing folder for temporary files and a
  command too long to start, on Unix and, since M3.26, on Windows. Since M3.26, it also checks a
  finalizer at the end whose output fails. Since M3.23, it checks `-e` and `-l` in the order given,
  with their argument in the option itself, `-e` without a script, `-l` with `g=mod` and with a
  version, a module it can't find, and a global table whose `__newindex` refuses the module, and
  since M6.9 `-l` with a library's name, with a global that names a library, and after code that
  tries to take `require` away; an error in `-e`; a script that `-e` writes, and one missing
  after `-e` printed; the arguments read back from `arg`, an `arg` that isn't a table, a length that
  isn't an integer or is past the limit, and the metamethods of the global table and of `arg`;
  warnings turned off before the options and on at `-W`; `LUNITE_INIT` as code, as a file, as a
  file that fails, and as one that is missing, and `LUA_INIT` and `LUA_INIT_5_5` ignored; and with
  `--sandbox`, `io.open` refused, each default limit, `-l` that finds no file, and precompiled
  chunks refused. Since M5.3, it checks what invariant 7's point below describes, and each limit
  flag in the code of `-e` and `LUNITE_INIT` and with a limit of 0. Since M5.1, it checks the
  place, source line, and hint of a syntax error in a
  script, after a byte order mark and a `#` line, in the code of `-e` and `LUNITE_INIT`, and in the
  file that `LUNITE_INIT` names; the message alone for a compiler's error and a damaged precompiled
  chunk; and a script that uses `elif` and `def` as names. The binary pass runs each conformance
  script from a copy in a folder of its own, where the files it makes go, and since M3.17 beside a
  copy of the folder of the modules it requires, named after it. `tests/cli.rs` checks the help, each usage error, `-e` and `-l` among
  them, and those of the prompt's options since M3.24, empty standard input without a command, and a
  standard output that is a closed pipe, both when the buffer is flushed and while the tree is
  written. Since M3.24, `tests/prompt.rs` pipes lines into `lunite -i`: a name one line assigns,
  a line that continues, an error and the next line, `--sandbox`, `os.exit`, `LUNITE_INIT` that
  runs and one that fails, `arg`, `io.read` of the lines after a chunk, a chunk of exactly 16 MB and
  one a byte longer, standard input that can't be read, and a standard output that is a closed pipe.
  It also pipes scripts into `lunite`: one that runs, empty input, a runtime error with its line,
  a syntax error with its line, and with its hint since M5.1, a `#` line, a precompiled chunk,
  refused under `--sandbox`, `os.exit`, input of
  exactly 16 MB and a byte longer, and, since M3.26, a standard output that is a closed pipe. Unit
  tests beside the code check the argument parser, the text format, the tree printer, the bounded
  read, and the parts of `run`: where a script's code starts, what `arg` gets, with and without a
  script, the chunk's name, the global and the module that `-l` names, and the warnings. Since
  M3.24, they also check the prompt's session on input of its own: the choice to start it, values as
  `!r` writes them, chunks that continue or end inside a function, runtime and syntax errors, errors
  in a function an earlier chunk defined, the chunks forgotten past the limit, a hint from the
  state's globals, lines that end with a carriage return or with nothing, a chunk of the limit and
  one a byte longer, `os.exit`, input that can't be read, the reads of `io.stdin` that stop at a
  line's end, since M3.26, a value whose write stops the session and a state whose output sink stops
  it, and, since M5.1, the hint for Python's syntax and a compiler's error with its message alone.
  Every test that runs the binary removes `LUNITE_INIT` from its environment, so the
  tests don't depend on the environment they run in.
- Script crates, since M4.6: `crates/cli/tests/crates.rs` runs `new`, `init`, `sync`, and `run` on
  crates in folders of its own, whose Cargo takes `lunite-package` from this repository and stays
  off the network. It checks the template's greeting, that Cargo compiles a new crate, a changed
  one, and one that `init` adapted, each with warnings as errors, and that `cargo fmt --check`
  accepts the generated file. It also checks a new module with and without `--locked`; `Cargo.lock`
  with `--locked`, and a missing dependency with `--offline`; what a program can require, its `arg`,
  its errors, and its status; a crate without a program; a workspace; a `Cargo.toml` that only Cargo
  can read; a diagnostic at its key; a `PATH` without `cargo`; and each file that `init` keeps and
  each request that `new` and `init` refuse. `crates/cli/tests/hostile_crate.rs` gives the commands
  hostile crates, as [`package.md`](package.md#tests) describes. Unit tests beside the code check
  each limit on a crate's files at its value and one past it, the place of each kind of diagnostic,
  the file that `sync` writes, and the folder that Cargo starts in.
- Invariants 1 and 2: the property test `exits_with_a_status_from_the_table_for_every_argument_list`
  in `crates/cli/tests/cli.rs` runs the binary in a script crate on 256 generated lists of up to
  five arguments, built from every command and option, `-e`, `-l`, `--sandbox`, `-i`, `--seed`,
  `--memory`, `--instructions`, `--format`, `--locked`, and `--offline` among them, and from a
  number, the names of the formats, a diagnostic code, and files of each kind `parse` and `run`
  meet, and checks that each exits with 0, 1, or 2, never with the 101 of a panic.
- Invariant 3: the conformance runner's binary pass,
  `every_conformance_script_prints_what_puc_rio_printed_for_its_twin` in `crates/cli/tests/run.rs`,
  runs each conformance script through the binary from the script's folder, and checks that it
  prints its twin's `.out` file, writes nothing to standard error, and exits with 0.
- Invariant 4: `keeps_a_name_one_line_assigns_for_the_next_with_i` in `crates/cli/tests/prompt.rs`
  pipes `x = 1` and `x + 1` into `lunite -i` and checks that it prints `2`, and
  `crates/compiler/tests/resolve.rs` checks that `TopLevel::Globals` makes what the main function
  assigns global and leaves locals, nested functions, and declarations as they are.
- Invariants 5 and 6: end-to-end tests run the commands on script crates in local folders that the
  tests create, as [`package.md`](package.md#tests) describes for its invariants 5 and 7 (M4.6).
- Invariant 7: end-to-end tests in `tests/run.rs` and `tests/prompt.rs` run a script that prints a
  table's keys and numbers of `math.random` twice with one seed and compare the output, and stop an
  endless loop and a growing table with each limit flag, with and without `--sandbox`, inside a
  `pcall` (M5.3). `tests/crates.rs` does so with the program of a script crate, and `tests/cli.rs`
  checks each flag with a missing and a malformed number. A unit test in `src/run.rs` checks that
  each flag changes its own setting of the state and no other.
- Invariant 8: `tests/json.rs` runs scripts with and without `--format json` and compares their
  standard output and status, output that isn't valid UTF-8 among it. It checks the whole object of
  a runtime error, a limit, a syntax error in `run` and in `parse`, and an error of the compiler,
  and replays a failure with the seed its object reports. It also checks the place of an error after
  a byte order mark and a `#` line, applies the edits of a fix to the file, and gives `run` a
  hostile message and lines that the script left unfinished on standard error. `tests/crates.rs`
  does so with the program of a script crate, and `tests/cli.rs` checks a missing and an unknown
  format (M5.5).
- Invariant 9, and the rest of `lunite test`: in `crates/cli/tests/test_command.rs`, one test
  changes a global, the `string` library, the strings' metatable, `package`, the registry, and the
  warnings, and the next checks that all are as new. The file also checks which files run and in
  what order, a failed `assert`, each limit, `os.exit`, that each error is the one that `run` gives,
  the output shown and cut, the JSON objects, a failure replayed with the seed it gives, a folder
  without tests, a file that can't be read, `LUNITE_INIT`, and what a test of a script crate can
  require. Unit tests in `crates/cli/src/test.rs` compare the end that is kept of an output with the
  output itself, at the limit and past it, however it was written. They also fill the output at
  each byte of a report, and `tests/cli.rs` closes it, to check that no more tests run (M5.9).
- Invariant 10: `crates/cli/tests/explain.rs` runs the code of every code page through the binary:
  `parse` on each script and `sync` on each script crate. It compares all of the output with the
  page's, and checks that the fixed code gives no error and, for a script, runs. `M0018` needs
  10,000 crates, so a unit test in `crates/cli/src/explain.rs` gives the module graph the output
  that Cargo would print for them. Other tests compare the names of the pages with the registry,
  print each page outside the repository, and check each page's shape (M5.6).
  `crates/cli/tests/primer.rs` runs every example of the primer and compares all of the output with
  the text after it. It also checks the page's size and width, that it names each habit in the
  tables of `lint.md` and `vm.md` and each header that a `:` can end, and that `lunite primer`
  prints it outside the repository (M5.7).
