# The translator from the dense syntax to today's Lunite

This package runs programs in the dense syntax of [`docs/specs/dense.md`](../../docs/specs/dense.md)
before Lunite's parser can read it. It translates each program to today's syntax, line by line. The
[roadmap](../../docs/roadmap.md)'s M6.3 tested the new syntax on [AI models](../tasks/README.md)
with it. M7.5, which moves Lunite to that syntax, deletes this folder.

The package stands outside the workspace and has no dependencies. The checks of the workspace, its
coverage, and CI leave it out.

## Run a program

From the root of the repository, translate the program, and then run it after `library.lit`:

```bash
cargo run --quiet --manifest-path experiments/dense/Cargo.toml -- braces experiments/programs/dense-library/cache.txt > target/cache.lit
```

```bash
LUNITE_INIT=@experiments/dense/library.lit cargo run --quiet -p lunite-cli -- run target/cache.lit
```

The program prints `1`, `nil`, and `3`. The first argument of the translator names the variant:

| Argument | What it reads |
| :- | :- |
| `braces` | The dense syntax, with or without its optional spaces |
| `indented` | The variant whose bodies are held by indentation |
| `symbols` | The variant that writes symbols in place of the most common words |

A mistake that the translator finds goes to standard error, as the program's name and line, what is
wrong, and for a common mistake what to write instead. It finds the mistakes that the grammar
refuses and the names that no line declares. A wrong number of arguments, a missing field, and a
wrong type are found as the program runs.

## The parts

| Path | What it holds |
| :- | :- |
| `src/` | The translator: it reads tokens, builds a tree, finds what each name means, and writes today's syntax |
| `library.lit` | What a translated program needs beside today's library: maps and sets that keep their order, types, the functions that the translated code calls, whose names start with `__`, and the denser library. All are in a table of its own, which a translated program uses as its globals, because no script changes the standard library (ADR-0098) |
| `tests/translator/` | The tests, which build the workspace's `lunite` and run translated programs with it |
| `tests/programs/` | The six programs of `experiments/programs/`, in the variants `indented` and `symbols` |
| `tests/scripts/` | Programs that check their own results, and lists of mistakes, each with its error |

## Where a translated program differs

A translated program prints what the design says, with these differences:

- **`lunite run` shows the translated line.** Its message has the right line number, but the source
  line, the carets, and any hint below the message belong to today's syntax. Show a model the
  message with the line of its own program.
- **It is slower than the final syntax will be.** Each call checks its number of arguments in the
  translated code, and each map is a table with a list of its keys beside it. Its times say nothing
  about the design.
- **It counts other work.** The library's functions are Lunite code here, so each counts the
  instructions it runs, not the units that the design gives.
- **A few messages name today's functions.** `"a".rep("x")` says
  `bad argument #2 to 'string.rep'`, which counts the string itself as an argument.
- **`sum`, `min`, and `max` are methods too.** The design has only the functions (ADR-0106), and the
  test had only the methods, so the translator takes both, and the test's answers still run. An
  answer that failed because it called one as a function may pass now: 10 of the 968 saved programs
  in a dense form do, and every other one ends as it did in the test.
- **An error of a running program has no hint.** The design gives one to a function with too many
  parameters for `sort`, for example, and to a field that a type lacks.
- **`require` loads modules in today's syntax,** and `load` isn't declared.
- **It needs the `debug` library to drop extra arguments.** Library functions such as `gsub` pass a
  function every value they have. Lunite code can tell that no line of the program wrote them only
  with `debug`, so `lunite run --sandbox` raises an error for them.
- **It nests at most 50 levels,** and a chain of operators such as `a + b + c` holds at most 200, so
  that the translator can't overflow its stack on a program that a person or a model writes.

## Test it

```bash
cargo test --manifest-path experiments/dense/Cargo.toml --locked
```

The tests run each example of the design and of
[`experiments/reference.md`](../reference.md), and compare what it prints with its comments. They
run the six programs in every form, and compare what each prints with its version in today's syntax.
They take a few seconds once the workspace's `lunite` is built.
