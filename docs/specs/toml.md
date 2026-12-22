# Subsystem: `lunite-toml`

`lunite-toml` reads, edits, and writes TOML, as [TOML v1.0.0](https://toml.io/en/v1.0.0)
defines it. TOML (Tom's Obvious, Minimal Language) is the format Cargo uses for `Cargo.toml`.
Lunite uses it for the tools' settings, in `Lunite.toml`
([`diagnostics.md`](diagnostics.md#configuration-lints-and-tools-in-lunitetoml)), and to read and
edit the `Cargo.toml` of a script crate ([`package.md`](package.md#the-manifest-cargotoml)). It
exists because ADR-0002 (no third-party code) rules out TOML crates, and ADR-0038 (packages and
modules, as Cargo has) chose TOML. M14.9 built
it as this spec describes, and the crate's API reference gives each item's details.

## Why a TOML crate of Lunite's own

The tools need three things from TOML: values with the place each one came from, so a diagnostic can
point at the line a mistake is on; a parser that rejects bad input, since the files come from other
people; and a document that keeps comments and layout, so `lunite init` can add a table to a
`Cargo.toml` and change nothing else. TOML 1.0.0 has a
complete specification with examples for each rule, so the parser has a clear test. It is larger
than the JSON crate ([`json.md`](json.md)), because TOML has four kinds of string, dotted keys,
table headers, arrays of tables, and four kinds of date and time.

## Values

```rust
pub enum Toml {
    String(String),
    Integer(i64),
    Float(f64),
    Boolean(bool),
    Datetime(Datetime),   // an offset date-time, a local date-time, a local date, or a local time
    Array(Vec<Item>),
    Table(Table),
}

pub struct Item { pub value: Toml, pub span: Range<usize> }   // the bytes it came from
pub struct Table { /* keys in the order they appear, each with its item and the key's span */ }
```

Tables keep their keys in order, and every value keeps the byte range it was parsed from, so a
tool can report an `M` diagnostic at the value that is wrong
([`diagnostics.md`](diagnostics.md#codes)). M14.9 settled these details:

- A value written after `=` or in an array spans its text, quotes and brackets included. A table
  that a header defines spans the header, `[` to `]`, and each table of an array of tables its own
  `[[` to `]]`. A table that a dotted key or a header made for a table inside it spans the key
  that first named it, and a value a program made spans `0..0`.
- Two values are equal when they hold the same data: spans, the order of a table's keys, and the
  form a value was written in, such as `0x1F` for 31, don't count. Floats are equal when their bits
  are, or when both are NaN with the same sign, so every value equals itself, and `0.0` and `-0.0`
  differ, as their text does. This is the equality the writer's round trip needs, since the writer
  moves plain keys before tables.
- `Table` finds a key through an ordered index (a `BTreeMap` from each key to its place), in time
  proportional to the logarithm of the number of keys, so reading a table of n keys takes time
  proportional to n log n rather than n². `crates/toml/tests/hostile_toml.rs` reads one of
  100,000 keys.
- `Datetime` holds a `Date` (a year from 0 to 9999, with the Gregorian rule for leap days), a
  `Time` (seconds up to 60, for a leap second, and nanoseconds), and an `Offset` (`Z`, or minutes
  from −1,439 to 1,439). A fraction of a second keeps its first nine digits, and `-00:00` reads as
  the offset `+00:00`.

## The parser

```rust
pub fn parse(source: &[u8], limits: &Limits) -> Result<Table, Error>;

pub struct Limits { pub len: usize, pub depth: u32 }   // 1 MiB and MAX_DEPTH by default
pub const MAX_DEPTH: u32 = 128;
```

- It accepts exactly TOML 1.0.0: bare, quoted, and dotted keys; basic, literal, and multi-line
  strings with every escape; integers in decimal, hexadecimal, octal, and binary, with `_`
  between digits; floats, including `inf` and `nan`; booleans; the four kinds of date and time;
  arrays; inline tables; table headers; and arrays of tables. A multi-line string keeps the line
  endings it was written with, and a float too large for 64 bits reads as an infinity.
- It rejects what TOML 1.0.0 forbids, with the line, column, and byte offset of the problem: a key
  or a table defined twice, a key added to an inline table after it closes, an integer outside
  64 bits, a leading zero, a control character in a string, and text that isn't UTF-8. Lines and
  columns count from 1, and a column counts bytes, as the rest of Lunite's tools count them.
  `ErrorKind` names each problem, and each error that names a key gives its whole path, such as
  `dependencies."my lib"`.
- It follows the spec's rules on defining tables by recording how each table was written: by a
  header, by dotted keys, as an inline table, or as one that only the headers of tables inside it
  made. A header may define a table that only headers inside it made, and may add tables inside
  one that dotted keys made, but never defines that table itself; dotted keys may add to a table
  that dotted keys made in the same section, or that only headers made, but never enter a table a
  header defined; and nothing adds to an inline table or an array once it is closed.
- A document longer than `Limits::len` is refused before it is read. Nesting deeper than
  `Limits::depth`, at most `MAX_DEPTH`, is an error at the key or bracket that opens the first
  level too deep. The root is level 0, and each table or array inside another value is one level
  deeper, whether an inline table, a header, or a dotted key made it; each table of an array of
  tables is one level below its array. The parser calls itself only for the arrays and inline
  tables it opens, so no input overflows the stack, and reading takes memory in proportion to the
  document's length.

## The document

```rust
impl Document {
    pub fn parse(source: &[u8], limits: &Limits) -> Result<Document, Error>;
    pub fn table(&self) -> &Table;
    pub fn as_str(&self) -> &str;
    pub fn set(&mut self, path: &[&str], value: impl Into<Toml>) -> Result<(), EditError>;
    pub fn remove(&mut self, path: &[&str]) -> Result<Option<Toml>, EditError>;
}
```

`Document` keeps the text of a file with its table: comments, blank lines, whitespace, the order
of keys, and the form each value was written in, such as `0x1F` or a literal string. A tool can
change one value, add a key, or remove one, and every other byte of the file stays as it was.
`lunite init` will edit a `Cargo.toml` through it, from M14.6.

Each edit works out the bytes to change from the spans and from how each table was written,
splices the text, and parses the result again under the document's limits, so the table always
matches the text. An edit that would make the document too long or too deep fails with
`EditError::Parse`, and a failed edit leaves the document as it was. M14.9 settled where each
edit goes:

- `set` on a key with a value replaces only the value's bytes, written as the writer writes
  values, on one line. A table that a header or dotted keys made, and an array of tables, have no
  value to replace, which is `EditError::NotAValue`. A path names keys only, so it can't go into
  an array: a key on the way whose value isn't a table, an array of tables included, is
  `EditError::NotATable`.
- A new key goes on a line of its own after the last key of its table, after the header of a
  table with no keys, or at the top for a root with none. In a table that dotted keys made, it is
  a dotted key from the table whose section holds them. In an inline table, it goes after the last
  entry, and an empty one becomes `{ key = value }`. A key whose tables the document doesn't have,
  or has only because headers name tables inside them, goes in a new section at the end.
- `remove` takes out the lines of a key's value, or of a table's header and keys, and those of the
  tables inside it, with the comment lines right above each. Blank lines stay, and so does a
  comment with a blank line after it. In an inline table, it takes out the entry and one comma.

## The writer

The writer turns a `Table` into a file in one fixed layout: plain keys before subtables, each
table under its header, arrays of tables as `[[name]]` sections, strings in double quotes with
the escapes TOML requires, and floats in the shortest form that reads back the same, so the same
value gives the same bytes on every platform. M14.9 built it for a lock file of Lunite's own, which
ADR-0081 (packages are Rust crates, managed by Cargo) dropped, and nothing planned uses it now.
M14.9 settled these details:

- A table gets a header only when it holds a plain value or nothing, so a table that holds only
  tables is left to the headers inside it, and a blank line comes before each header.
- A nonempty array whose items are all tables is an array of tables. Another nonempty array that
  is a section's key's value gets a line for each item, indented two spaces and followed by a
  comma, as the lock file's `dependencies` are; arrays and tables inside values are written inline.
- Keys are bare when they can be and basic strings otherwise. Integers are decimal. Floats are
  `inf`, `-inf`, `nan`, or `-nan` when they have no digits, use an exponent below 10⁻⁷ and from
  10²¹ up, and otherwise have a point, as `1.0` does.

## Invariants

1. Writing any `Table` and parsing the result gives an equal table, as long as the limits allow
   its length and depth.
2. The parser accepts every valid TOML 1.0.0 document and rejects every invalid one, with an error
   whose line and column match its offset, and never panics.
3. Printing a `Document` that wasn't edited gives back the source, byte for byte.
4. Setting a key's value changes only that value's bytes, and every edit keeps every value it
   doesn't touch. A removal always succeeds.
5. Nesting one level past the limit, or a document one byte past the caller's limit, is an error.

## Tests

- Invariant 1: `crates/toml/tests/generated.rs` writes and reads back 2,000 documents that
  `generate_toml` in `lunite-testkit` writes, with every escape, each integer base, `inf` and
  `nan`, each kind of date and time, and arrays of tables, and checks that the written form writes
  the same bytes again; `crates/toml/tests/writer.rs` checks the layout and a table a program
  built.
- Invariant 2: `crates/toml/tests/rules.rs` holds valid and invalid documents for each rule of
  TOML 1.0.0, many of them the spec's own examples, each invalid one with its error's kind, line,
  and column; `generated.rs` parses the generated documents; and the `toml` fuzz target reads
  mutated documents, as [`04-quality.md`](../04-quality.md#lunite-fuzz) describes.
- Invariants 3 and 4: `generated.rs` prints each generated document back, then, on 200 of them,
  sets each value, removes each key, and adds a key to each table, comparing the bytes and every
  other value; `crates/toml/tests/document.rs` checks where each edit goes and each error; the fuzz
  target edits each document it reads.
- Invariant 5: `crates/toml/tests/hostile_toml.rs` nests arrays, inline tables, dotted keys,
  headers, and arrays of tables to the limit and one past it, nests a million levels without
  overflowing the stack, and holds documents at the length limit and one past it, text that isn't
  UTF-8, every control character, numbers of 100,000 digits, every prefix of 50 generated
  documents, and edits past each limit.
