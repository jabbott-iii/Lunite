# Subsystem: `lunite-json`

`lunite-json` reads and writes JSON, as RFC 8259 defines it. It will also frame the messages of the
Language Server Protocol and the Debug Adapter Protocol. It exists because ADR-0002 rules out JSON
crates, and ADR-0015 (proposed: editor support through servers of Lunite's own) needs JSON. M6.9
built the values, the parser, and the writer as this spec describes, and the crate's API reference
gives each item's details. Messages of one line each land in M17.13, and those with a header in
M9.1.

`lunite-package` reads the JSON of `cargo metadata` with it
([`package.md`](package.md#how-lunite-finds-the-crates)). Since M15.5, the command line writes the
errors of `run` and `parse` with it, with `--format json`
([`diagnostics.md`](diagnostics.md#the-json-format)). It will also write the diagnostics of the
other tools as JSON and SARIF, and the language and debug servers will use it for every message they
send and receive.

## Why a small JSON crate of Lunite's own

The tools need a JSON value type, a parser that rejects bad input with a clear position, and a
writer that escapes correctly. That is a few hundred lines, with a well-defined specification and a
clear test, so it is a good candidate to write rather than adopt. Messages from an editor are
outside input, so the parser has the same limits as any other.

## Values

```rust
pub enum Json {
    Null,
    Bool(bool),
    Number(f64),         // integers up to 2^53 are exact
    String(String),
    Array(Vec<Json>),
    Object(Vec<(String, Json)>),   // keeps the order keys arrived in
}

impl Json {   // M14.10
    pub fn get(&self, key: &str) -> Option<&Json>;   // an object's value of a key
    pub fn as_str(&self) -> Option<&str>;            // a string's text
    pub fn as_array(&self) -> Option<&[Json]>;       // an array's items
}
```

Objects keep their keys in order, so output is stable. A duplicate key is an error. Two values are
equal when they hold the same data, with each object's keys in the same order. Numbers compare as
`f64` does, so `0.0` equals `-0.0`.

Each method gives nothing for a value of another kind, so a reader that expects a shape asks for it
step by step and finds the one place where the document differs. `get` looks through the object's
keys in order, which takes time in proportion to their number. That suits a reader that asks an
object for a few keys, and one that needs most of a large object's keys goes through the list once
instead.

## Parser and writer

```rust
pub fn parse(source: &[u8], limits: &Limits) -> Result<Json, Error>;
pub fn write(value: &Json) -> String;

pub struct Limits { pub len: usize, pub depth: u32 }   // 64 MB and MAX_DEPTH by default
pub const MAX_DEPTH: u32 = 128;
```

- The parser accepts exactly RFC 8259: no comments, no trailing commas, no leading zeros, no `NaN`.
  It checks that strings are valid UTF-8 and that `\u` escapes pair surrogates correctly.
- Nesting stops at 128 levels and a message at 64 MB by default, with an error that gives the byte
  offset.
- The writer escapes control characters, `"`, and `\`, and writes numbers in the shortest form that
  reads back the same.

M6.9 settled these details:

- `Error` gives an `ErrorKind` and the byte offset, counted from 0. It gives no line, because most
  JSON that programs send each other is on one line.
- The parser refuses three things that RFC 8259's grammar allows, because the RFC leaves their
  meaning open: an object with the same key twice, a `\u` escape for half of a surrogate pair, and a
  number too large for an `f64`, such as `1e999`. It also refuses a byte order mark, which the RFC
  lets a parser do.
- An object's keys are compared once it closes, through a set of them, so an object of n keys takes
  time proportional to n rather than n², and any other mistake inside the object is reported first.
  The error is at the second of the two keys.
- A number is the nearest `f64` to its text, however many digits it has. Rust's own `parse` misreads
  an exponent of 655,360 or more, which matters only when as many digits cancel it, so the parser
  rewrites a number of 10,000 bytes or more before it hands it over.
- A document longer than `Limits::len` is refused before it is read. Each array and each object is
  one level, and `Limits::depth` can lower the limit but not raise it past `MAX_DEPTH`. The parser
  and the writer call themselves only for arrays and objects, so no document overflows the stack:
  a thread with a stack of 512 KB reads, writes, and drops one of 128 levels.
- Reading takes memory in proportion to the document's length. A `Json` is 32 bytes on a 64-bit
  target, and an array or an object makes room for one item first and then doubles it. `Vec` makes
  room for four first, which took 71 bytes for each byte of a document of arrays that each hold one
  item, nested to the limit. On x86-64 Linux, the most that any shape tried takes is 28 bytes for
  each byte, which is about 1.8 GB for a document at the default length limit. A caller that can't
  afford that sets a lower one.
- The writer puts a document on one line, with no spaces, so a program can write one document per
  line. It escapes `"`, `\`, and the characters below U+0020, and writes every other character as
  itself.
- A number has an exponent below 10⁻⁷ and from 10²¹ up, and otherwise only digits, as `1000` and
  `0.5` do. JSON has no infinity or NaN, so the writer gives `null` for one, as JavaScript's
  `JSON.stringify` does. The parser never gives such a number.

## Message framing

M17.13 builds the first part of this section, for the Model Context Protocol (ADR-0104: three tools
for AI applications). There each message is one line of JSON, with no line break inside it, so the
reader takes a line and refuses one that passes the message limit, before it holds more than that.
A JSON-RPC 2.0 layer on top turns messages into requests, responses, and notifications, matched by
`id`.

M9.1 adds the framing of the Language Server Protocol and the Debug Adapter Protocol. Both send each
message as a header, `Content-Length: <bytes>\r\n\r\n`, followed by the JSON body. The framing
module reads a header, checks the length against the message limit, and reads exactly that many
bytes.

## Invariants

1. Writing any `Json` and parsing the result gives the same value, as long as its numbers are
   finite, no object has the same key twice, and the limits allow its length and depth. Every value
   that the parser gives is such a value.
2. The parser accepts every valid document and rejects every invalid one, with an error and never a
   panic. The only valid documents it rejects are those past a limit and the three kinds above.
3. No message larger than the limit is read into memory.

## Tests

- Invariant 1: `crates/json/tests/generated.rs` writes and reads back 20,000 generated values,
  5,000 documents that `generate_json` in `lunite-testkit` writes, and a string of every character;
  `crates/json/tests/writer.rs` checks the text of each escape and each form of number.
- Invariant 2: `crates/json/tests/rules.rs` holds valid and invalid documents for each rule of
  RFC 8259, each invalid one with its error's kind and offset, every character as a `\u` escape, and
  every half of a surrogate pair. `crates/json/tests/grammar.rs` compares the parser with a second
  reading of the RFC's grammar, written rule by rule and sharing no code with the parser, on every
  document of up to five pieces from each of four sets, 355,082 in all. The `json` fuzz target
  reads mutated documents, as [`04-quality.md`](../04-quality.md#lunite-fuzz) describes.
- The methods of `Json`: `crates/json/tests/value.rs` calls each on every kind of value (M14.10).
- The limits: `crates/json/tests/hostile_json.rs` holds documents at the depth and length limits and
  one past each, ten million open brackets, an object of 200,000 keys, numbers of a million
  digits, and every prefix of 50 generated documents.
- Invariant 3, in M9.1: hostile-input tests with lengths of 0, the limit, one past it, and a header
  that lies about its length. In M17.13: a line at the limit, one past it, and one that never ends.
