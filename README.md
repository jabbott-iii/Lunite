# ![Lunite](docs/assets/banner.svg)

Lunite is a small scripting language, and the virtual machine that runs it, for Rust programs to
embed. It is made for AI coding agents to write and read, so its design aims to finish a task in few
tokens (the pieces of text that a model reads and writes). The program that embeds it decides what
each script may reach and how much it may use.

**Status:** in development, before the first release. Scripts run today, and Rust programs can embed
them. A new, shorter syntax will replace today's before that release. In December 2026, seven AI
models did eight tasks in it and in Python, and [each one cost less in
Python](experiments/tasks/README.md). The project's owner chose to go on with the new syntax all the
same. The newest change in the [roadmap](docs/roadmap.md), its task M6.9, is a standard library that
no script can change, so that one script can't alter what another one calls. The next step is M6.10:
a limit on how much a script writes, and a check with which a host stops a running script.

## What it looks like

Today's language has Lua's statements with Python's operators, collections, and f-strings. Indexes
start at 0, and a range stops before its end.

```lua
function count_words(text)
  local counts = {}
  for word in text:lower():gmatch("%a+") do
    counts[word] = (counts[word] or 0) + 1
  end
  return counts
end

local counts = count_words("The moon rose, and the tide followed the moon.")
for word in ["the", "moon", "tide"] do
  print(f"{word:<5} {counts[word]}")
end
```

```text
the   3
moon  2
tide  1
```

A mistake gets an error that points at it. This one is a habit from Python:

```text
lunite: oops.lit:2: attempt to call a nil value (global 'len')
 --> oops.lit:2:7
2 | print(len(xs))
  |       ^^^
  = hint: use `#x` for the length of `x`
```

If you know Lua or Python, the [primer](crates/cli/pages/primer.md) shows on one page what differs.

## Can I use it today?

- **To try it out: yes.** Run scripts, type at a prompt, or embed it in an experiment.
- **For code you want to keep: not yet.** The syntax will change before the first release, and
  scripts in today's syntax will then stop running.
- **For scripts you don't trust: not yet.** The sandbox stops an endless loop or a growing table,
  but its security review is still to come.
- **Where speed matters: not yet.** In January 2027, 15 small programs took about 2.5 times as long
  as in mlua, which runs Lua 5.5 inside Rust programs, on an x86-64 Linux laptop. Two other
  languages for Rust programs were slower: Monty took about 1.9 times as long as Lunite, and Rhai
  4.3 times. [The website](https://lunite-lang.org/#benchmarks) shows every number in a graph.
- **To save tokens: not yet.** Those 15 programs take as many tokens in today's syntax as in the
  Python that Monty runs, counted as OpenAI's models split text, but eight tasks for agents take
  34% more. [Seven AI models](experiments/tasks/README.md) did those tasks in December 2026 and
  January 2027, and each paid less in Monty: 0.44 to 0.88 times the price in today's Lunite. The
  new syntax cost about as much as today's.
- **For code that an agent gets right at once: not yet.** In the same test, the models' first answer
  was right in 73% of the runs in today's syntax, 76% in Lua 5.5, 82% in Rhai, and 91% in Monty.
  Within five tries, they finished 93% in today's syntax, and 95% to 99% in the others. [The
  website](https://lunite-lang.org/#accuracy) shows both in graphs.

### What works

- **The language:** functions and closures, lists, tuples, sets, and tables, f-strings, coroutines,
  metatables, error handling, and modules.
- **The standard library:** the libraries of Lua 5.5, such as `string`, `table`, `math`, `io`, and
  `os`, and Lunite's own `list`, `tuple`, and `set`.
- **The `lunite` command:** it runs scripts and tests, starts a prompt, lists every syntax error in
  a file, explains error codes, and writes errors as JSON for other programs.
- **Clear errors:** most point at the code at fault, and many say what to write instead.
- **Embedding:** a Rust program can run scripts, give them Rust functions and types, exchange
  values with them, and pause and resume them.
- **Permissions and limits:** the program picks each script's libraries and files, and limits its
  memory, its instructions, and the size of its source.

### What works with gaps

- **Platforms:** the tests run on Linux, Windows, macOS, Android, iOS, and the web. For Android on
  AArch64, which most phones use, the tests are built but not run. The `lunite` command is for
  Linux, Windows, and macOS only.
- **Script crates:** a Lunite library is a Rust crate that also holds Lunite modules. `lunite new`
  creates one, and `lunite run` runs it. Its Rust code doesn't compile yet with the version of
  `lunite-package` on crates.io, which is too old.
- **crates.io:** version 0.1.0 of each crate only reserves its name, and holds older code. Use this
  repository instead.

### What isn't built yet

- the new, shorter syntax with its library, and the short reference that teaches it to a model
- optional types, and errors for undeclared variables and wrong argument counts
- limits on output and on running time
- the type checker, the linter, the formatter, the security scanner, the language server, and the
  debugger
- the just-in-time (JIT) compiler, which will turn the code that runs most into machine code

## Try it

You need Git and [Rust](https://rustup.rs/). Rustup installs the version that this repository
pins, Rust 1.100.1, when you first build.

1. Get the code, and install the `lunite` command from it:

   ```bash
   git clone https://github.com/jabbott-iii/Lunite.git
   cd Lunite
   cargo install --path crates/cli --locked
   ```

2. Save the first script above as `words.lit`, and run it:

   ```bash
   lunite run words.lit
   ```

`lunite run` gives a script every file and the shell, as Python does. Add `--sandbox` to give it
neither, and to set limits on its memory and instructions.

These commands help you find your way:

| Command | What it does |
| :- | :- |
| `lunite` | Starts a prompt that shows the value of each line you type |
| `lunite run --sandbox words.lit` | Runs a script under limits, without files or the shell |
| `lunite test` | Runs each `.lit` file directly in `tests/` as a test, which passes if it ends without an error |
| `lunite parse words.lit` | Lists every syntax error in a file |
| `lunite explain P0026` | Says what an error code means and how to fix it |
| `lunite primer` | Prints the primer |
| `lunite --help` | Lists every command and option |

## Teach your coding agent

AI models have seen little or no Lunite, so an agent tends to write Lua or Python instead. The
[Lunite skill](skills/lunite/SKILL.md) corrects that: it is a folder of instructions that an agent
reads when it works on Lunite.

In Claude Code, add this repository as a source of plugins, then install the skill:

```text
/plugin marketplace add jabbott-iii/Lunite
/plugin install lunite@lunite
```

For another agent that reads [Agent Skills](https://agentskills.io/), such as Codex, copy the folder
`skills/lunite` from this repository to `.agents/skills/lunite` in your project, or to wherever that
agent looks for skills.

An installed copy can fall behind the language. The skill tells the agent to run `lunite primer`,
which always matches your version of the command.

## Embed it in a Rust program

Add the `lunite` crate from this repository to a project that builds with Rust 1.100 or later:

```bash
cargo add lunite --git https://github.com/jabbott-iii/Lunite
```

This program gives a script a Rust function, then stops another script that never ends:

```rust
use lunite::{Error, Limits, Lua, Options};

fn main() -> Result<(), Error> {
    // By default, a script gets no files and no shell. This limit is on the work of each call.
    let limits = Limits::default().instructions(1_000_000);
    let mut lua = Lua::new(Options::default().limits(limits))?;

    let area = lua.create_function(|_, (width, height): (i64, i64)| Ok(width * height))?;
    lua.globals()?.raw_set(&mut lua, "area", area)?;

    let size: i64 = lua.load("return area(6, 7)").eval()?;
    println!("area: {size}");

    if let Err(error) = lua.load("while true do end").exec() {
        println!("stopped: {error}");
    }
    Ok(())
}
```

```text
area: 42
stopped: instruction limit of 1000000 reached in one call (Limits::instructions)
```

What a script prints is discarded until the program sets a place for it, with
`Lua::set_output_sink`.

For a larger example, [`crates/lunite/examples/web`](crates/lunite/examples/web) is a small web
server for apps written in Lunite, with three of them. This command, in this repository's folder,
serves a to-do list at `http://127.0.0.1:8080`:

```bash
cargo run --release -p lunite --example web -- crates/lunite/examples/web/todo.lit
```

[The website's front page](https://lunite-lang.org/#examples) runs the same three apps in your
browser, where Lunite is compiled to WebAssembly.

The [embedding spec](docs/specs/lunite.md) describes the rest of the API, and the
[sandbox spec](docs/specs/sandbox.md) each library and limit.

## What sets it apart

- **The host is in charge.** The host is the program that embeds Lunite. A script reaches only the
  libraries, files, and Rust functions that its host gives it.
- **Memory is freed at predictable points.** A value goes as soon as nothing refers to it. Values
  that refer to each other in a loop go when a collector runs, at points that the script's own work
  decides, not a timer.
- **Runs can be repeated.** With the same input and the same seed (a number that `--seed` sets), a
  script does the same thing in the same order. Lunite has its own math functions, so that results
  match on every platform.
- **It is all safe Rust.** The build refuses `unsafe` code in every crate. Only the JIT compiler
  will need some.
- **It brings no other code.** Lunite uses only Rust's standard library, so a build with it takes in
  no crate of another project. On Linux, one with Monty 1.7.0 takes in 160, one with Rhai 1.28.1
  takes in 23, and one with mlua 0.12.3 takes in 19. [The
  website](https://lunite-lang.org/#dependencies) also compares the lines of code, the time to build
  them, and the size of the finished program.

## What comes next

1. **A safer and faster interpreter.** Limits will cover what they miss today, and `lunite run` will
   give a script files or the shell only when you say so (milestone M6).
2. **The new syntax,** then optional types, and errors for undeclared variables and wrong argument
   counts (M7 and M8). A second test with AI models follows, on the finished command.
3. **The first release on crates.io,** after a security review (M10).
4. **The tools:** the type checker, linter, formatter, security scanner, language server, and
   debugger (M12 to M16).
5. **The JIT compiler** (M17 to M19).

The [roadmap](docs/roadmap.md) lists every task, and how each one is checked.

## Documentation

- [Overview](docs/00-overview.md): the goals, what the project won't do, and its risks
- [Architecture](docs/01-architecture.md): the crates, and how they fit together
- [Language](docs/specs/language.md): how today's language differs from Lua 5.5
- [Standard library](docs/specs/stdlib.md): every function
- [The `lunite` command](docs/specs/cli.md): every command and option
- [Script crates](docs/specs/package.md): sharing Lunite code through Cargo
- [Platforms](docs/03-platforms.md): what runs where
- [Decisions](docs/decisions.md): why the project works the way it does

## Contributing

[`CONTRIBUTING.md`](CONTRIBUTING.md) describes how to set up, check, and propose a change. Report
security problems privately, as [`SECURITY.md`](SECURITY.md) describes.

## License

Lunite is released under the [MIT License](LICENSE).
