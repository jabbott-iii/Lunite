# Subsystem: `diagnostics`

This spec is the contract every Lunite tool follows when it reports a problem in Lua code: the
syntax checker, the compiler, the type checker, the linter, the formatter, the SAST tool, and the
checks of script crates. It defines the diagnostic type, the codes, the output formats, suppression
comments, and the tool settings in `Lunite.toml` (ADR-0038: the tools' settings in TOML; ADR-0082: a
file for those settings alone).
`lunite-syntax`, which every tool depends on, defines the type, and each tool adds its codes as
it lands.

## Why one contract

A user meets every tool through the same terminal, editor, and CI log. One diagnostic shape lets
the command line print them alike, lets the language server send them to any editor, and lets
SARIF upload them to code scanning. Stable codes let a project turn a rule off by name, and keep
that setting working across releases: renaming or reusing a code is a breaking change, as
`.claude/rules/commits.md` says.

## The diagnostic

Built in M1.6 as described here, in `crates/syntax/src/diagnostic.rs`:

```rust
#[non_exhaustive]
pub struct Diagnostic {
    pub code: Code,             // such as L0003
    pub severity: Severity,     // Error, Warning, or Note
    pub message: String,        // one sentence, no trailing period
    pub span: Span,             // file and byte range of the main problem
    pub labels: Vec<Label>,     // other spans, each with a short message
    pub notes: Vec<String>,     // help and background
    pub fixes: Vec<Fix>,        // text edits that resolve it, when one is certain
}
impl Diagnostic {
    pub fn new(code: Code, severity: Severity, message: impl Into<String>, span: Span) -> Self;
}

pub struct Code { /* a Tool and a number from 1 to 9,999 */ }   // displays as P0013
impl Code {
    pub const fn new(tool: Tool, number: u16) -> Code;   // panics outside 1..=9,999
}
pub enum Tool { Parser, Compiler, TypeChecker, Linter, Formatter, Sast, Manifest }   // the letter
pub enum Severity { Error, Warning, Note }

pub struct Label { pub span: Span, pub message: String }
pub struct Fix { pub message: String, pub edits: Vec<Edit> }
pub struct Edit { pub span: Span, pub text: Vec<u8> }   // replaces the span's bytes
```

`Diagnostic` is marked `#[non_exhaustive]`, so another crate can't build one from its fields, and
a field added later breaks no tool. A tool makes one with `Diagnostic::new`, which leaves the
labels, notes, and fixes empty, and then adds to them. Each `Tool` gives its codes their letter,
from the table below. `Code::new` panics on a number out of range, and Rust evaluates each
`const` item while it compiles, so a `const` code with such a number fails to compile. An edit's
text is bytes, like the source it goes in, which need not be valid UTF-8.

## Codes

A code is one letter for the tool and four digits, numbered from `0001` in the order codes are
added:

| Prefix | Tool | Severity |
| :- | :- | :- |
| `P` | Syntax errors from the parser | Always an error |
| `C` | Compile-time checks: undeclared variables and `<const>` rules | Always an error |
| `T` | Type checker | Error by default; configurable |
| `L` | Linter | Warning by default; configurable |
| `F` | Formatter: a file that isn't formatted | Configurable |
| `S` | SAST | Warning or error by rule; configurable |
| `M` | Script crates ([`package.md`](package.md)) and the settings in `Lunite.toml` | Always an error |

A code is never renamed, and a removed code's number is never reused. Each task that adds a
diagnostic adds its row to the registry below, in the same change.

Each kind of lexical and syntax error in `lunite-syntax` has a `P` code of its own (the owner's
choice, 2026-11-26), so a code can have a page of its own that explains it. Since M15.6, each code
in the registry has one, in `crates/cli/pages/codes/`, which `lunite explain` prints
([`cli.md`](cli.md#the-shape-of-a-code-page)), and each task that adds a diagnostic adds its page in
the same change. The lexer's kinds come first, then the parser's, each in the order its enum lists
them. Each message is PUC-Rio Lua 5.5.1's where the syntax is Lua's;
[`syntax.md`](syntax.md#syntax-errors) says how the diagnostics are made from the errors.

The `M` codes of script crates come from `lunite-package`. Every script crate depends on it, so it
depends only on `lunite-json` (ADR-0082: what script crates leave open, settled) and can't use
`Diagnostic` from `lunite-syntax`. Its `ManifestError` gives the number of the code, the message,
the hint, the path of the crate's `Cargo.toml`, and the path of keys to the value at fault. The tool
that reports it makes the `Diagnostic`, and finds the span of the key with `lunite-toml`, as
`lunite run` and `sync` do ([`cli.md`](cli.md#script-crates-new-init-sync-and-run-adr-0082), M14.6).
M6.3 adds the codes for `Lunite.toml`.

### Registry

| Code | Name | Meaning | Lands in |
| :- | :- | :- | :- |
| `P0001` | `malformed-number` | `malformed number`: a numeral that is neither an integer nor a float, such as `0x` | M1.6 |
| `P0002` | `unfinished-string` | `unfinished string`: a short string or f-string with no closing quote before its line or the source ends | M1.6 |
| `P0003` | `unfinished-long-string` | `unfinished long string (starting at line N)`: a long string or f-string with no closing bracket | M1.6 |
| `P0004` | `unfinished-long-comment` | `unfinished long comment (starting at line N)`: a long comment with no closing bracket | M1.6 |
| `P0005` | `invalid-long-string-delimiter` | `invalid long string delimiter`: `[` and `=` signs without a second `[` | M1.6 |
| `P0006` | `invalid-escape` | `invalid escape sequence`: a backslash that starts no escape, such as `\q` | M1.6 |
| `P0007` | `hex-digit-expected` | `hexadecimal digit expected`: `\x` without two hexadecimal digits, or `\u{` without one | M1.6 |
| `P0008` | `missing-opening-brace` | `missing '{'`: `\u` without `{` | M1.6 |
| `P0009` | `missing-closing-brace` | `missing '}'`: `\u{` and its digits without `}` | M1.6 |
| `P0010` | `utf8-value-too-large` | `UTF-8 value too large`: `\u{...}` with a value above `7FFFFFFF` | M1.6 |
| `P0011` | `decimal-escape-too-large` | `decimal escape too large`: `\ddd` with a value above 255 | M1.6 |
| `P0012` | `single-closing-brace` | `single '}' in f-string`: a `}` in an f-string's text that isn't part of `}}` and ends no field | M1.6 |
| `P0013` | `expected` | `X expected`, such as `'then' expected`: a token of that kind must come next | M1.6 |
| `P0014` | `unclosed` | `X expected (to close Y at line N)`: the token that closes a construct opened on an earlier line must come next | M1.6 |
| `P0015` | `unexpected-symbol` | `unexpected symbol`: a token that can start no expression where one must start, or no statement | M1.6 |
| `P0016` | `syntax-error` | `syntax error`: a statement that is an expression but neither a call nor an assignment, or an assignment to something that isn't a name, a field, or an index | M1.6 |
| `P0017` | `equal-or-in-expected` | `'=' or 'in' expected`: a `for` loop's first name followed by neither | M1.6 |
| `P0018` | `name-or-vararg-expected` | `<name> or '...' expected`: a parameter that is neither | M1.6 |
| `P0019` | `function-arguments-expected` | `function arguments expected`: a method's name after `:` without arguments | M1.6 |
| `P0020` | `break-outside-loop` | `break outside loop`: a `break` that no loop of its function holds | M1.6 |
| `P0021` | `vararg-outside-vararg-function` | `cannot use '...' outside a vararg function` | M1.6 |
| `P0022` | `unknown-attribute` | `unknown attribute 'x'`: an attribute other than `const` and `close` | M1.6 |
| `P0023` | `multiple-to-be-closed` | `multiple to-be-closed variables in local list`: two `<close>` variables in one `local` statement | M1.6 |
| `P0024` | `global-to-be-closed` | `global variables cannot be to-be-closed`: a `<close>` attribute in a `global` declaration | M1.6 |
| `P0025` | `lua-concatenation` | `'..' is not an operator: use '+' to join strings`: Lua's `..` after an expression | M1.6 |
| `P0026` | `lua-not-equal` | `'~=' is not an operator: use '!=' to test inequality`: Lua's `~=`, with a fix that writes `!=` | M1.6 |
| `P0027` | `lua-bitwise-xor` | `'~' is not a binary operator: use '^' for bitwise XOR`: Lua's binary `~`, with a fix that writes `^` | M1.6 |
| `P0028` | `nesting-too-deep` | `C stack overflow`: blocks and expressions nested one level past the parser's limit of 197 levels | M1.8 |
| `M0001` | `unknown-key` | `[package.metadata.lunite]` holds a key other than `exports`, such as `export` | M14.10 |
| `M0002` | `wrong-type` | `[package.metadata.lunite]` isn't a table, or its `exports` isn't an array of strings | M14.10 |
| `M0003` | `unknown-export` | `exports` names a module that the crate doesn't have | M14.10 |
| `M0004` | `no-library` | A script crate has no Rust library, so nothing can depend on it | M14.10 |
| `M0005` | `missing-lunite-package` | A script crate doesn't depend on `lunite-package` | M14.10 |
| `M0006` | `incompatible-lunite` | A script crate depends on a version of `lunite-package` that isn't compatible with the tool's | M14.10 |
| `M0007` | `optional-dependency` | A dependency on a script crate is optional | M14.10 |
| `M0008` | `platform-dependency` | A dependency on a script crate is limited to some platforms | M14.10 |
| `M0009` | `reserved-crate-name` | A script crate has the name of a standard library, such as `string` | M14.10 |
| `M0010` | `reserved-dependency-name` | A script crate gives a script crate it depends on the name of a standard library | M14.10 |
| `M0011` | `invalid-crate-name` | A script crate's name isn't a Lua name | M14.10 |
| `M0012` | `invalid-dependency-name` | The name a script crate gives a script crate it depends on isn't a Lua name | M14.10 |
| `M0013` | `duplicate-dependency-name` | A script crate uses one name for two crates: for two dependencies, or for a dependency and itself | M14.10 |
| `M0014` | `duplicate-crate-name` | Two script crates of one workspace have one name | M14.10 |
| `M0015` | `duplicate-module` | Two files hold one module, such as `src/a.lit` and `src/a/init.lit` | M14.10 |
| `M0016` | `module-name-too-long` | A module's name is longer than the limit, 256 bytes by default | M14.10 |
| `M0017` | `too-many-modules` | A script crate holds more modules than the limit, 10,000 by default | M14.10 |
| `M0018` | `too-many-crates` | A project uses more script crates than the limit, 10,000 by default | M14.10 |

## Output formats

| Format | Flag | Use |
| :- | :- | :- |
| Text | (default) | People: the code, the message, and the source line with the span underlined |
| JSON Lines | `--format json` | Programs: one JSON object for each diagnostic or error, each on a line of its own, with stable field names |
| SARIF 2.1.0 | `--format sarif` | Code scanning: one Static Analysis Results Interchange Format (SARIF) log, which GitHub accepts as an upload |

### The text format

Built in M1.10 as described here, in `crates/cli/src/text.rs`, for `lunite parse`. A diagnostic
takes three lines: its place, severity, code, and message, in the `file:line:column:` shape that
editors and terminals turn into a link; the source line its span starts on; and a caret under each
character of the span on that line, or one caret where an empty span is, such as the end of the
source. Since M15.1, each of its notes follows on a line of its own, after `= hint:`, with the `=`
under the bars.

```text
broken.lit:2:1: error[P0013]: 'then' expected near 'print'
2 | print(x)
  | ^^^^^
main.lit:3:6: error[P0016]: syntax error near 'b'
3 | elif b then
  |      ^
  = hint: did you mean `elseif`?
```

- Lines and columns count from 1, and columns count bytes, as `LineMap::line_col` does.
- The source is untrusted, so the text shows at most 100 bytes of the source line, at most 40 of
  them before the span, and marks each end it cuts with `...`. So a minified file of one long line
  can't make each of its diagnostics as long as the file.
- A run of bytes that isn't valid UTF-8 shows as U+FFFD, the replacement character. In the message
  and in the source line alike, each character a terminal wouldn't show as itself, other than a
  tab, shows as Rust's `char::escape_debug` writes it, such as `\u{1b}` for escape or `\u{feff}`
  for the byte order mark. So neither can move the cursor or change the colors, and a line break in
  a message, which the text of a long string after `near` can hold, stays on its line as `\n`.
- A tab before the span stays a tab below it, so the carets line up. A character a terminal shows
  two columns wide, such as `界`, gets one column below it, so carets after one fall a column short:
  measuring each character's width needs the Unicode width tables, which Lunite doesn't hold.
- It shows no labels or fixes yet. No `P` diagnostic has a label, and a fix says what the message or
  the note already says. Only the errors that Python's syntax causes have a note (ADR-0083: hints
  for Python's syntax and names, beside messages that don't change), and its characters are escaped
  as a message's are.

`lunite run` and the prompt show a syntax error that keeps a chunk from compiling as they show a
runtime error, below, since M15.1: PUC-Rio's message first, then the place, the source line, the
carets, and the notes, with no code or severity.

```text
lunite: main.lit:4: 'then' expected near 'end'
 --> main.lit:4:1
4 | end
  | ^^^
  = hint: write `then` in place of the `:` at the end of line 2
```

Runtime errors from a running script aren't diagnostics. They keep PUC-Rio Lua 5.5.1's wording,
because scripts match on them, and they have no code or severity. The `lunite` command prints
them in the text format all the same, and the debugger will from M10.3 (ADR-0029: runtime errors
with their source line, a caret, and a hint). `lunite::RuntimeError` gives them the location and
the hint ([`lunite.md`](lunite.md#the-minimal-api)).

Built in M2.21 as described here, in `render_details` in `crates/cli/src/text.rs`, for
`lunite run`. A runtime error takes up to five lines:

```text
lunite: game.lit:1: attempt to call a nil value (global 'pirnt')
 --> game.lit:1:1
1 | pirnt("hi")
  | ^^^^^
  = hint: did you mean `print`?
```

- The message comes first, after `lunite:`, as PUC-Rio's `lua` writes it after `lua:`: the chunk
  and the line of the instruction that raised the error, then what went wrong.
- ` --> ` follows, with the file and the line and column where the error's span starts, in the
  `file:line:column` shape that terminals turn into a link. That line can differ from the
  message's, which is the line of the instruction that raised the error: for `a +` at the end of
  one line and `bb` on the next, the span is `bb`, on the second line, and the message names the
  first, where the `+` is.
- The source line and its carets follow, cut and escaped as a diagnostic's are.
- `= hint:` and the hint come last, when the error has one, with the `=` under the bars, and with
  its characters escaped as a message's are.

An error that points at no place in the file, such as one that `error` raised, shows only the lines
it has: its message alone, or its message and then its hint, after two spaces.

### The JSON format

Built in M15.5 as described here, in `crates/cli/src/json.rs`, for `lunite run` and `lunite parse`
(ADR-0084: the errors of `run` as JSON on standard error). `lunite check` will reuse its writer
(M6.10), and since M15.8 `lunite test` writes an object for each test, on standard output. Each
object is on one line, which ends with a line feed. Its `type` says what it reports:

- `diagnostic`: a problem that has a code, such as a syntax error
- `error`: any other error that stopped a script, such as a runtime error
- `limit`: a limit that stopped a script
- `test`: how a test of `lunite test` ended (M15.8)

The names and meanings of the fields are stable, so a program can rely on them. A later version may
add a field, so a program ignores each one it doesn't know.

| Field | In | Holds |
| :- | :- | :- |
| `type` | All | `"diagnostic"`, `"error"`, `"limit"`, or `"test"` |
| `message` | `diagnostic`, `error`, `limit` | The message. A diagnostic's is the one after its code in the text format, and any other's is the one after `lunite:` |
| `file`, `line`, `column` | `diagnostic`, `error` | Where the span starts: the file as the command names it, then the line and the column, both counted from 1, with columns in bytes. All three are `null` for an error that points at no place in the script |
| `code`, `severity` | `diagnostic` | Two strings, such as `"P0013"` and `"error"` |
| `notes` | `diagnostic` | A list of strings, which the text format shows after `= hint:` |
| `fixes` | `diagnostic` | A list of fixes, each with a `message` and its `edits`. Each edit has `start` and `end`, offsets in bytes from the start of the file, and the `text` to write in place of the bytes from `start` up to `end` |
| `hint` | `error` | The hint, a string, or `null` |
| `traceback` | `error` | A list of frames, the innermost first, each with its `chunk`, `line`, and `function`. The `line` of a native function is `null`, and its `chunk` is `"[C]"` |
| `seed` | `error`, `limit` | The state's seed, a string of decimal digits |
| `file` | `test` | The test's file, as the text format names it |
| `passed` | `test` | `true` or `false` |
| `error` | `test` that failed | The object of the error that ended the test: a `diagnostic`, an `error`, or a `limit` |
| `output` | `test` that failed | What the test wrote, a string, cut as [`cli.md`](cli.md#lunite-test-adr-0085) says. Bytes that aren't UTF-8 become U+FFFD |

For example, `print(t.x)` on line 3 of `main.lit`, where `t` is `nil`, gives this object, shown here
on several lines:

```json
{
  "type": "error",
  "message": "main.lit:3: attempt to index a nil value (local 't')",
  "file": "main.lit",
  "line": 3,
  "column": 7,
  "hint": null,
  "traceback": [{ "chunk": "main.lit", "line": 3, "function": "main chunk" }],
  "seed": "11400714819323198485"
}
```

A file that holds `if x:`, `  print(2)`, and `end`, each on a line of its own, gives this one:

```json
{
  "type": "diagnostic",
  "message": "'then' expected near 'end'",
  "file": "main.lit",
  "line": 3,
  "column": 1,
  "code": "P0013",
  "severity": "error",
  "notes": ["write `then` in place of the `:` at the end of line 1"],
  "fixes": [
    {
      "message": "replace ':' with 'then'",
      "edits": [{ "start": 4, "end": 5, "text": " then" }]
    }
  ]
}
```

A test that fails gives an object such as this one, where `…` stands for the rest of the error's
object:

```text
{"type":"test","file":"tests/score.lit","passed":false,"error":{"type":"error",…},"output":"score: 30\n"}
```

- `parse` writes an object for each error of a file. `run` stops at the first, and writes the object
  that `parse` writes first.
- An `error` has a place only when an expression of the script itself failed, such as an index of
  `nil`, as in the text format. An error in a module, in a chunk that `load` made, or in the code of
  `-e`, `-l`, or `LUNITE_INIT` has `null` for its place, and so has one in a precompiled script. So
  has one that `error`, `assert`, or a library function raised. The first frame of its traceback
  that has a line, if one does, says where it was raised.
- A `diagnostic` always has a place. In the code of `-e` or `LUNITE_INIT`, its `file` is
  `(command line)` or `LUNITE_INIT`, the name that the text format shows.
- An error that keeps a chunk from running but has no code is an `error` too, with no place, no
  hint, and no frames: one of the compiler's own, such as a `goto` with no label, or that of a
  damaged precompiled chunk.
- The seed is a string because `lunite-json` holds each number as an `f64`, as many JSON readers do,
  which is exact only up to 2^53, and a seed has 64 bits.
- JSON text is UTF-8, so each sequence of bytes that isn't valid UTF-8 in a message or a name
  becomes U+FFFD, as in the text format. A fix whose text isn't valid UTF-8 is left out, because
  writing U+FFFD in its place would damage the file.
- Each control character is escaped, such as a line feed as `\n`, and so are U+2028 and U+2029, the
  line and paragraph separators, at which some programs also end a line. So an object never takes a
  second line, whatever a script puts in its message.

## Suppression comments

```lua
local unused = 1  --lunite:allow L0001

--lunite:allow L0002, S0004
risky_call()
```

- `--lunite:allow <codes>` at the end of a line suppresses those codes on that line, and on a
  line of its own suppresses them on the next line.
- `--lunite:allow-file <codes>` before the first statement suppresses them in the whole file.
- A suppression names its codes; there is no "allow everything". A suppression that suppresses
  nothing is itself reported by the linter.
- `P` and `C` codes can't be suppressed, because the file doesn't compile.

## Configuration: `[lints]` and `[tools]` in `Lunite.toml`

The tools read their settings from `Lunite.toml`, in the directory they run in or the nearest parent
that has one. `[lints]` sets each diagnostic code's severity, as Cargo's `[lints]` table does, and
`[tools]` holds every other setting. The file is TOML, which holds only data, so reading it runs no
code (ADR-0038). It holds no other table, and names no package: a script crate's manifest is its
`Cargo.toml` ([`package.md`](package.md#the-manifest-cargotoml)), and `Lunite.toml` sits beside it
as `clippy.toml` does (ADR-0082). One file at the root of a Cargo workspace covers every
member that has none of its own, and loose scripts need no `Cargo.toml`.

```toml
# Each code's severity: "off", "note", "warning", or "error".
[lints]
L0001 = "off"
S0002 = "error"

[tools]
# Files for the tools to check; by default, a script crate's src/, tests/, and examples/.
include = ["src/**/*.lit", "scripts/*.lit"]
exclude = ["src/vendor/**"]

# Where loose scripts find modules; a script crate's modules follow its module graph instead.
package-path = "./?.lit;./?/init.lit"

# Names the host defines, which the tools can't read from its globals: they run no state (ADR-0088).
globals = ["game", "log"]
declarations = ["types/game.d.lit"]

[tools.format]
indent-width = 2
line-width = 100
quote-style = "double"

[tools.sast]
sources = ["game.read_chat", "http.request_body"]
sinks = ["game.run_command"]
```

- `P`, `C`, and `M` codes are always errors, so a `[lints]` entry for one is itself an error.
- `lunite-analysis` reads the file with `lunite-toml` in M6.3, and each tool's spec lists the
  settings it adds. Command-line flags override the file.

## Invariants

1. Every code a tool emits is in the registry, and no two rows share a code. Each row has
   a page that `lunite explain` prints, and each page a row (M15.6).
2. Every diagnostic's span lies inside its file.
3. JSON Lines output parses with `lunite-json`, one object per line, and SARIF output is a valid
   SARIF 2.1.0 log.
4. A suppression comment removes exactly the codes it names, on exactly the lines it covers.
5. A `Lunite.toml` with a key or a value the format doesn't define, or a `[lints]` entry for a `P`,
   `C`, or `M` code, is rejected with an `M` diagnostic at its span.

## Tests

- Invariant 1: a test in `lunite-cli` collects every code each tool can emit and compares the
  list with the registry table in this file. For the `P` codes, a unit test in
  `crates/syntax/src/source_error.rs` already compares the code of each kind of lexical and syntax
  error with the `P` rows of the registry, in order. One in `crates/package/src/metadata/error.rs`
  does the same for the `M` codes of script crates. In `crates/cli/tests/explain.rs`, a test
  compares the names of the pages with the registry, and others check that the code on each page
  gives the page's code (M15.6).
- Invariant 2: a property test runs every tool on generated programs, valid and broken, and checks
  each span.
- Invariant 3: tests parse the JSON Lines output with `lunite-json`, and check SARIF logs for the
  fields that SARIF 2.1.0 requires. Since M15.5, unit tests in `crates/cli/src/json.rs` check every
  field of each type of object, and that 256 generated messages, made of control characters, line
  separators, and bytes that aren't UTF-8, each give one line that reads back as the same text.
- Invariant 4: tests cover each comment form, a suppression of an absent code, and a suppression
  of a `P` code.
- Invariant 5: hostile-input tests in `lunite-analysis` give files with unknown keys, values of the
  wrong type, a `[package]` table, and `[lints]` entries for `P`, `C`, and `M` codes, and expect
  each exact diagnostic (M6.3).
