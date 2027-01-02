# Subsystem: `lunite-vm`

`lunite-vm` runs bytecode. It owns the heap of reference-counted values and the deterministic
loop collector ([`memory.md`](memory.md)), the tables, the interpreter loop, metamethods, error
handling, coroutines, the limits of [`sandbox.md`](sandbox.md), and the hooks the debugger uses.
Where the language keeps Lua 5.5's behavior, it matches PUC-Rio Lua 5.5.1's results and error
messages, and it contains no `unsafe` code (ADR-0011: the heap is safe Rust with generational
handles). It doesn't depend on the JIT: it defines a trait that a compiled tier implements, and the
`lunite` crate plugs the JIT in. It lands in M2.2–M2.4 and M2.9–M2.16.

## Why an interpreter in safe Rust

The interpreter is the reference for every JIT tier, and the tier that runs everything the JIT
doesn't compile. Writing it in safe Rust means a bug in it can produce a wrong result or an
internal error, but can't corrupt memory. The cost is bounds and generation checks that a C
interpreter wouldn't make. [The quick loop](#the-quick-loop) keeps them cheap: it finds a function's
code and the registers of its frame once, when the frame starts, and then compares each index with
one length.

## Strings

Strings are immutable byte strings. Strings of 40 bytes or fewer are interned: the state keeps one
copy of each, in a table keyed by content, so comparing two short strings compares their handles.
Longer strings are compared by content, and their hash is computed on first use. The hash is
seeded per state: from the standard library's `RandomState` by default, so a script can't choose
keys that collide, or from `Options::hash_seed` when a host needs runs to repeat exactly
([`lunite.md`](lunite.md)). On `wasm32-unknown-unknown`, where the standard library has no
source of randomness, the default is the fixed seed 0, which `Heap::new` takes there since M3.15
(ADR-0028: the services a browser lacks come from the host; ADR-0067).

The hash is SipHash-1-3, a keyed hash whose output no one can predict without its key, written in
`lunite-vm` (ADR-0043: strings hash with SipHash-1-3 of Lunite's own). A state's 64-bit seed
expands into SipHash's 128-bit key as the first two outputs of SplitMix64 started from the seed, so
the same seed gives the same hashes on every target and with every Rust release, and so the same
`pairs` order (ADR-0020: reference keys hashed by handle, and probe steps bounded). Since M3.10,
`Heap::pivot_bits` gives `table.sort` its random pivots, 32 bits at a time: the low 32 bits of the
outputs of the same SplitMix64 stream after the first three, which make the key and the bits that
`#` searches with, so a state with the same seed sorts the same way (ADR-0062: the table library's
pivots come from the state's seed). Since M3.12, `Heap::make_seed` gives `math.random` its seeds,
where PUC-Rio takes them from the time and an address: SipHash-1-3 of the number of seeds it gave
before, as eight little-endian bytes, under a second key that the heap makes as it makes the hash
key, but from the seed's bitwise complement. A state with the same seed gives the same seeds, and
since `math.randomseed()` returns its seed to the script, the seeds come from a key of their own,
which gives away neither the hash key nor the stream of pivot bits, as one whole output of
SplitMix64 would (ADR-0064: `math.random`'s seeds come from a keyed hash of the state's seed).

Built in M2.3 as `lunite_vm::Heap`, which holds a state's strings and its seed, and
`lunite_vm::Value`, which holds a number, a boolean, `nil`, or a string's handle until later
tasks add the other kinds of object:

- `Heap::create_string` returns the live short string with the same bytes, with one more
  reference, or makes a new string. `Heap::new` takes its seed from `RandomState`, and
  `Heap::with_seed` takes the caller's.
- The intern table is a hash set of the live short strings, with open addressing (each entry sits
  in the table's own array of buckets, not in a list per bucket): an entry goes in the first empty
  bucket at or after the one its hash's low bits pick, and the table doubles before an entry would
  fill more than 3/4 of its buckets. A removal moves back the entries after it that a lookup would
  otherwise miss, so it leaves no marker behind.
- A short string leaves the intern table when its last reference is dropped, before its arena frees
  it, so the table holds only live strings, and making a string with the same bytes then makes a
  new one.
- `Heap::strings_equal` compares two short strings by handle and two long ones by their bytes, and
  `Heap::string_hash` hashes a long string the first time it is asked, and keeps the hash.

Each bucket that a lookup, an insertion, or a removal in the intern table examines after its first
counts one work unit against the instruction limit, as a table's probe steps do (ADR-0020, ADR-0043:
the intern table's probes count as work units). Since M6.4, the first hash of a long string counts
one for each 64 bytes, and so does a comparison of two long strings, which happens only when their
lengths are the same (ADR-0107: one work unit for each 64 bytes in the VM). `Heap::work_units`
reports the count.

`s = s + t` and `s += t` on a local append to `s` in place when its count shows that nothing else
holds it and it is longer than 40 bytes, so it isn't interned (ADR-0032: strings and lists grow in
place when only one place holds them). The result is the value a copy would give, the append drops
the cached hash, and lists follow the same rule (M8.1).

## Tables

A table has an array part for keys 0 to n − 1 and a hash part for the rest (ADR-0023: a language
of its own, with Python's operators and 0-based indexes). The hash part keeps each entry in its own
array of nodes, laid out as PUC-Rio's is ("Keys and nodes" below). Float keys with integer values,
such as `2.0`, are stored as integers, and `nil` and NaN keys raise PUC-Rio's errors.

- A table, a function, a thread, or a userdata used as a key is hashed from its handle, its slot
  and generation, mixed with the seed, never from an address. Under a fixed seed, `next` then
  visits every kind of key in the same order in every run (ADR-0020).
- No set of keys makes one table operation run long, even under a seed a script knows (ADR-0020):
  each probe step past the first, in a lookup, an insertion, or `next`, counts as one work unit
  against the instruction limit of [`sandbox.md`](sandbox.md#limits). The owner chose counting
  over a cap on 2026-11-24. A cap would also bound a host that sets no limit, but it needs a
  fallback structure for keys that share a full hash, and more code in every table operation.

- `#t` returns a border: an n where `t[n - 1]` isn't `nil` and `t[n]` is, or 0 when `t[0]` is
  `nil`. When a table has several borders, Lunite returns the one PUC-Rio Lua 5.5.1's algorithm
  returns for the same table with every integer key one higher, so `#{1, nil, 3}` gives what
  PUC-Rio gives for its own `{1, nil, 3}`.
- `next` visits the array part in order, then the hash part, and continues correctly while the
  loop assigns `nil` to visited fields, as §6.1 of the manual allows.
- Each table keeps a count of its entries, so a truth test knows in one step whether a table is
  empty (ADR-0025: Python's truth).

Built in M2.4 as `Heap::create_table`, which a constructor's `NEWTABLE` calls with the room it
asks for, and `Heap::table_get`, `Heap::table_set`, `Heap::table_length`, `Heap::table_next`, and
`Heap::table_entries`, which work without metamethods, as `rawget`, `rawset`, `rawlen`, and `next`
do. `Value::Table` holds a table's handle.

### Why a table follows PUC-Rio's layout

When a table has holes, which border `#t` gives depends on how big its array part is and on where
`#` last stopped, and both change as the table grows. A table can give PUC-Rio's border only if it
has the twin's array part at every step, so it must rehash at the same insertions and choose the
same sizes. On 2026-11-30 the owner chose to port the layout of PUC-Rio Lua 5.5.1's `ltable.c`
rather than use linear probing, as the intern table does, with PUC-Rio's sizes. Linear probing
would match PUC-Rio's sizes only while no key is deleted, and its lookups slow down as the part
fills, which a table must do before it grows. The port costs more code, which tests check against
PUC-Rio's results.

The rules below work in *Lua indices*: an integer key plus one, the key the same entry has in the
twin's table. The array part holds the Lua indices 1 to its length.

### Keys and nodes

- The hash part is a power of two of nodes, or none. A key goes in its *main position*, the node
  its hash picks. Keys that share a main position form a chain through the nodes, linked by index,
  so each entry sits in the table's own array of nodes. A new key whose main position holds a key
  of another chain takes the node, and that key moves to a free node (Brent's variation). Free
  nodes are found by a search from the end down, which never goes back up until a rehash.
- An integer key's main position is PUC-Rio's for its Lua index: the index modulo the number of
  nodes minus one, made odd. A float's is PUC-Rio's `l_hashfloat` of it, and a boolean's is 0 or 1.
  A table of numbers and booleans therefore fills the same nodes as its twin's. A string's main
  position is the low bits of its hash, and a table's the low bits of SipHash-1-3, under the
  heap's key, of its handle: its slot's index and then its generation, each as four
  little-endian bytes.
- Keys compare as Lua's raw equality does: short strings and tables by handle, long strings by
  their bytes, numbers by value. A float with an integer value is stored as the integer, and so
  is read as the integer by `table_get`. `table_next` doesn't convert a float, so
  `next(t, 1.0)` raises `invalid key to 'next'`, as in PUC-Rio.
- Setting a `nil` or NaN key raises `table index is nil` or `table index is NaN`, whatever the
  value; reading one gives `nil`.
- A table holds a counted reference to each value, and to the key of each entry. Setting a value
  to `nil` deletes the entry and drops both references, but the node keeps the key's handle, so
  that `next` can go on from it. A deleted key then matches only the same value, as PUC-Rio's dead
  keys do; setting it again takes the node and its reference back. An insertion whose main
  position is a deleted entry's node takes the node over.

### Sizes

- `create_table(array, hash)` gives an array part of exactly `array` slots and a hash part of the
  power of two of nodes at or above `hash`, as `luaH_resize` does for a constructor. An array part
  of more than 2^31 slots, or a hash part of more than 2^30 nodes, raises `table overflow`. These
  are PUC-Rio's limits on a 64-bit target, and Lunite keeps them on every target, so that the
  same keys go to the array part everywhere.
- A new key that finds no free node rehashes the table, as `rehash` does. The array part becomes
  the largest power of two in which at least a third of the slots would hold a value, and the hash
  part holds every other key, with a quarter more room when it held a deleted entry. A table with
  no hash part counts as holding a deleted entry, as PUC-Rio's shared empty node does. The new
  parts take the entries of the old array part's slots past the new end first, then the old
  nodes' entries, node by node.
- After a resize, `#` starts from half the array part's length.

### Borders

`#t` follows `luaH_getn`. When the array part has slots, `#` looks first at the slot of its *hint*,
where it stopped last time, and at up to four slots on the side where the border must be, then
searches by halves. When the array part has no slots, or its last slot holds a value, and the hash
part has a value for the next Lua index, `#` searches the hash part. It jumps ahead by a random
amount from 1 to the array part's length rounded up to a power of two, then doubles, adding a
random bit each time, until it finds an index with no value, and searches by halves between the
two. PUC-Rio takes those random bits from its state's seed, so that a script can't fill just the
indices the search will probe. Lunite takes them from the third output of SplitMix64 started
from the heap's seed, after the two that make the key, so a script that learns them learns nothing
of the key. A table with several borders in its hash part can
therefore give different lengths under different seeds, as on PUC-Rio, and conformance scripts
avoid such tables.

### Work units

Each probe step past the first counts one work unit, which `Heap::work_units` reports:

- a lookup counts each link it follows along a chain;
- an insertion counts each node the search for a free node examines, and each link it follows to
  the node before a key it moves;
- a rehash counts its insertions, and one unit for each 64 bytes of the parts it replaces and of
  those it makes, at their charges;
- `next` counts the probe steps of finding its key, and each slot or node it examines past the
  first;
- `#` counts the probe steps of its lookups in the hash part;
- a long string or a tuple as a key counts what hashing it takes the first time, and what comparing
  it takes with a key of the same hash, which is nearly always an equal one.

Keys crafted to share a main position build a long chain, so a lookup counts one unit for each
key ahead of its own in the chain. Since M3.5 these units count against the instruction limit
([Limits](#limits)), so such keys are stopped like a loop.

A table operation adds to the count and never refuses, because the host runs the same operations
between its calls, when no budget is left to take from. So its work must grow only with the data
that exists. Two tuple keys that hold one part many times, such as a tuple of 60 levels that each
hold the level below twice, have far more pairs of values than memory. So a comparison of tuple keys
remembers which parts it took to be equal, once it has looked at 64 pairs, and compares each part
with one other at most. What it remembers takes at most about as much as the parts themselves, for
the moment that the comparison lasts, and comes on top of the memory limit
([`memory.md`](memory.md#what-the-memory-limit-counts)).

### Read-only tables

No script changes the standard library (ADR-0098: a read-only standard library).
[`stdlib.md`](stdlib.md#a-library-that-no-script-changes-adr-0098) gives the rule as a script meets
it. Built in M6.9, `crates/vm/src/read_only.rs` enforces it:

- **Two marks.** `Heap::make_read_only` marks a whole table, such as `string`, and takes the names
  of the fields that a script may set all the same, such as `path` in `package`.
  `Heap::make_entry_read_only` marks one entry whose key is a name, such as `print` in the table of
  globals. Both take the name that errors call the table.
- **Where the marks are.** A table says whether nothing in it is read-only, some of its entries are,
  or all of it is, and a node of the hash part says whether its entry is. Both fit in bytes that
  were padding, so no table grew, and its charge is the same. A mark moves with its entry when the
  entry moves to another node, and goes when the entry is deleted. The names are in a list of the
  heap's, which only a write to a marked table reads.
- **Whose writes are checked.** A script's stores go through `Heap::script_set`, and its
  `setmetatable` through `Heap::script_set_metatable`. They cover an assignment, a `SETLIST` of a
  precompiled chunk, which may name any table, and what a native function does for a script through
  `NativeCall::set_index`, `NativeCall::raw_set`, and `NativeCall::set_metatable`. The host and the
  libraries store with `Heap::table_set` and `Heap::set_metatable`, which check nothing.
- **Weak values.** A table with a read-only entry takes no metatable whose `__mode` makes its values
  weak. The table would then stop counting its reference to each value, and free those that nothing
  else holds.
- **What the check costs.** A store in a table without marks looks at one byte. The quick loop
  leaves each store in a table that is read-only as a whole, and each store over a read-only entry,
  to the general code. The check counts no work unit, because its work doesn't grow with a script's
  data.

## Lists, tuples, and sets

Lists, tuples, and sets are values of their own, with an arena each
([`memory.md`](memory.md#objects-and-arenas)), as
[`language.md`](language.md#lists-tuples-and-sets-adr-0025) defines them (ADR-0025: lists, tuples,
and sets beside tables).

- A list is a growable array of values, `nil` included, with its length; a tuple is a fixed array
  that never changes, with its hash computed on first use. Indexing either checks the index
  against the length, so it never reads past the end.
- A set is a hash set over the same seeded hash as tables, with reference values hashed by handle
  (ADR-0020) and tuples by value, and the same probe-step counting against the instruction limit.
- Each type has one metatable per state, which scripts can read with `getmetatable` but not
  replace.
- Joining, repeating, and comparing collections, and the set operators, count one work unit per
  element they visit or produce, as library calls count their work
  ([`sandbox.md`](sandbox.md#limits)).

Built in M2.13 as described here, in `crates/vm/src/collection.rs`, with the comparisons in
`crates/vm/src/vm/compare.rs` (ADR-0050: element metamethods, loops in the `TFOR` instructions,
tuples that hold `nil` as keys, and Python's messages). `Value::List`, `Value::Tuple`, and
`Value::Set` hold their handles; `Heap::create_list`, `Heap::list_append`, `Heap::create_tuple`,
and `Heap::elements` make and read lists and tuples, and `Heap::create_set`, `Heap::set_add`,
`Heap::set_contains`, `Heap::set_len`, and `Heap::set_next` make and read sets. M3.11 added what
the collection libraries need: `Heap::list_insert`, `Heap::list_pop`, `Heap::list_clear`, and
`Heap::list_reverse` change a list in place; `Heap::list_take` takes a list's values out, leaving
it empty, and `Heap::list_restore` puts them back and returns whatever was added meanwhile, so
that a sort can't see the values it moves; and `Heap::set_remove`, `Heap::set_clear`,
`Heap::set_is_subset`, and `Heap::set_operation`, which gives the `SetOp` of two sets as a new
set, as the set operators do, change and compare sets. The code settled what the design left
open:

- **One arena for lists and tuples.** A list and a tuple are the same kind of object, a sequence,
  in one arena, as the memory spec's table of arenas has it. A list's buffer grows by the memory
  spec's rule, and a tuple's holds exactly its values. A list or a tuple holds at most 2^31 values,
  as a table's array part does, and one that would hold more raises `not enough memory`.
- **A set is a table's keys.** A set keeps its members as the keys of a table, each with the value
  `true`, so a member is found, compared, and counted as a key is, and the members follow the
  table's layout: a set visits them in the order `next` visits a table's keys. Its members can't
  be `nil` or NaN, which raise `table index is nil` and `table index is NaN`, as a key does.
- **Indexes.** `GETTABLE`, `GETI`, and `GETFIELD` on a list or a tuple with a number read its
  element: an integer, or a float with an integer value, from `-#c` to `#c - 1`, a negative one
  counting from the end. Any other integer raises `list index out of range` or `tuple index out of
  range`, and any other float `number has no integer representation`. A key that isn't a number goes
  to the type's shared metatable's `__index`, as a string's does, which is how `xs:append(v)`
  reaches the list library, which M3.11 built. `SETTABLE`, `SETI`, and `SETFIELD` replace a list's
  element by the same rules; a tuple, a set, and a list given a key that isn't a number go to their
  type's `__newindex`, so without one they raise `attempt to index a tuple value`.
- **Tuples as keys.** A tuple used as a table key or a set member hashes by value: SipHash-1-3,
  under the heap's key, of a tag and a word for each element, a number with an integer value as
  that integer, so that `(1,)` and `(1.0,)` hash alike, a string as its hash, a tuple as its own,
  and any other object as its handle's. The tuple keeps its hash, and two tuples are the same key
  when their hashes match and each pair of elements is equal without metamethods, so a NaN element
  makes a tuple equal only to itself. A list or a set, alone or inside a tuple, raises
  `unhashable type: 'list'` or `unhashable type: 'set'`, in a lookup as in a store. A tuple with
  more than 200 levels of tuples raises `C stack overflow`, which bounds the comparison of two keys.
- **Comparisons.** `==`, `<`, `<=`, and `in` of two lists or two tuples compare their elements one
  pair at a time: `==` as the `EQ` instruction does, the same object equal at once, and the
  orderings as `LT` and `LE` do, at the first pair that isn't equal, or by length when one is a
  prefix of the other. A pair of tables calls `__eq`, `__lt`, or `__le`, a pair of collections is
  compared in turn, and a pair with no order raises the compare error, such as `attempt to compare
  number with string`. A comparison keeps its progress in the state's list of levels, one for each
  pair of collections being compared. While a metamethod that is a Lua function runs, the
  comparison waits in the state's list of waiting comparisons, and the instruction runs again when
  the metamethod returns, so a metamethod may compare collections in turn. Collections nested more
  than 200 deep in one comparison raise `C stack overflow`, which stops a comparison of two lists
  that each hold themselves. An error that leaves a frame drops its levels and its waiting
  comparison. Since M3.10, a native function compares through `NativeCall::less_than` and
  `NativeCall::equal`, which keep their levels in the same list but call each metamethod by a plain
  call, so they never wait, and an error drops the levels they added (ADR-0062). Two sets compare
  by their members, without metamethods: `==` by having the same ones, `<=` as a subset, and `<`
  as a proper one.
- **Operators.** `+` joins two lists or two tuples; `*` repeats a list or a tuple a number of times
  with an integer value, in either order, giving an empty one for 0 or less; `-` gives two sets'
  difference; and `|`, `&`, and `^` their union, intersection, and symmetric difference. These take
  no metamethod, and any other pair of values with a collection among them follows the rules of
  [Operators](#operators), so `[1] + (1,)` raises `attempt to perform arithmetic on a list value`.
  A set operator adds the members it keeps from the first set to a new set in the order the first
  set visits them, then those from the second, so the same sets under the same seed give a result
  whose members are visited in the same order.
- **`#` and truth.** `#` gives a collection's exact length and never calls `__len`, as a string's
  doesn't. An empty list, tuple, or set is false.
- **Work units.** `+` and `*` count one work unit for each value of the result, before they make it.
  A comparison counts one for each pair of elements it looks at, and a comparison of tuple keys one
  for each pair too. The set operators, `==` on sets, and the subset tests count one for each slot
  and node of the sets they go through, as `next` does, and what each lookup compares. Hashing a
  tuple counts one for each four values, and one for each tuple inside it.
- **Where the limit stops them.** Since M6.4, a comparison checks the instruction limit before each
  pair of elements, and a set operator after each lookup, because collections that share parts can
  hold far more pairs than memory (ADR-0107). In a task that may pause, an instruction's comparison
  waits between two pairs, as it waits for a metamethod, and goes on when the task's next resume
  runs the instruction again.
- **The generic `for`.** For a list or a tuple, `TFORPREP` puts the position 0 in the loop's state
  register, `TFORCALL` puts the element at the position in the first variable and `nil` in the
  others, and moves the position on, or puts `nil` in it past the last element, and `TFORLOOP`
  jumps back while the position isn't `nil`. Each pass reads the element as it is then, so a list
  that changes in the loop is visited as it is. For a set, `TFORCALL` steps from the first variable
  as `next` does, and `TFORLOOP`'s test of the first variable ends the loop, since a set holds no
  `nil`.
- **The list instructions.** `NEWLIST` makes a list with room for exactly its operand's values,
  `APPEND` adds values to it, and `TUPLE` makes a tuple of it, taking its buffer when nothing else
  holds the list, and copying it otherwise. `APPEND` and `TUPLE` of a value that isn't a list raise
  `Error::InvalidCode`.

## The interpreter

The interpreter is a loop that runs one instruction after another, with a `match` on the opcode.
A call pushes a frame with a base register and a return address; a tail call reuses the frame, so
proper tail calls use no stack. Native functions, the ones written in Rust, are called with a view
of their argument registers and return values the same way.

Built in M2.9 as `lunite_vm::Vm`, a state that holds a heap, the register stack, the frames of
the running Lua functions, and the table of globals. `Vm::load` puts a chunk's main prototype, and
each prototype nested in it, in the heap's prototypes arena, and returns a Lua function of it whose
first upvalue is the table of globals, its `_ENV`, and whose other upvalues are `nil`, as PUC-Rio's
`lua_load` sets them. `Vm::call` calls a function with arguments and returns its results. M2.9
built the loop with every instruction but the operators (ADR-0046: every instruction but the
operators in M2.9, with native functions that can't call back), and M2.10 added the operators, the
tests, and `JOIN` and `REPR`, and M2.11 the metamethods. The loop now runs every instruction of
[`bytecode.md`](bytecode.md): M3.8 added `FORMAT`, an f-string field with a format spec. M2.17
built the text of tables and functions (ADR-0054), and M3.11 the text of lists, tuples, and sets
(ADR-0063); M2.10 had left both to them (ADR-0047:
what M2.10 left to later tasks, `**` without
errors, and the operators' messages). M2.13 added the instructions of lists and tuples. The code
settled what the design left open:

- **One stack, and no recursion in Rust.** Every frame's registers live in one register stack,
  each slot of which holds a counted reference. A call keeps the function in a slot and its
  arguments after it, and a Lua function's registers start after the function, so the arguments
  are its first registers. A call of a Lua function suspends the caller's frame in a list and
  makes the callee's the running one, and a return makes the caller's the running one again, so
  nesting depth costs no Rust stack. A call that would need more than 1,000,000 slots, PUC-Rio Lua 5.5.1's
  `LUAI_MAXSTACK`, raises `stack overflow`, as PUC-Rio's does.
- **No large frame waits while a native function runs.** A native function may run a loop of the
  interpreter inside it, up to 200 deep ([Coroutines](#coroutines)), so whatever waits on the
  thread's stack below it is there up to 200 times (ADR-0110: 200 nested calls in 1 MB of stack).
  Three functions wait there, each with a small frame:
  - `Vm::run_loop` is the loop. It does what comes between two instructions, such as a loop
    collection or a finalizer.
  - `Vm::execute` goes from one instruction to the next. When the script needs something else, it
    returns a `Flow` that says what: an f-string's field to write, a task to pause, or the end of a
    call.
  - `Vm::call_native` calls the native function, since M6.7 from `execute` (ADR-0111: a quick loop
    beside the general code). `Vm::run_native` does it for a call that needs more, such as one
    with a hook on.

  The functions with the largest frames run the instructions: `Vm::run_quickly` and `Vm::step`
  ([The quick loop](#the-quick-loop)). They have returned before a native function runs, and so has
  what comes before the call. The compiler would otherwise copy such a function into the one that
  calls it, whose frame would then have room for the variables of both, so each has the attribute
  `#[inline(never)]`.
- **Results go to the function's slot.** A return moves its results down to the slot of the
  function it returns from, keeps as many as the caller asked for, with `nil` for each one missing,
  and releases every value above them. A call that keeps every result sets the top after the last.
- **A tail call reuses the frame.** `TAILCALL` closes the frame's cells, moves the function and its
  arguments down to the frame's function slot, and sets up the callee's frame there, so a loop of
  tail calls of any length runs in the stack of one call.
- **A vararg function's frame starts after all its arguments.** Its fixed parameters move up to its
  first registers, and its extra arguments stay below them, where `VARARG` copies them from, as
  PUC-Rio Lua 5.4's `luaT_adjustvarargs` lays them out. `VARARGPACK` makes a named vararg table
  with an array part of exactly the extra arguments and one node, and stores `n` before the values,
  as PUC-Rio Lua 5.5.1's `createvarargtab` does, so `#` gives PUC-Rio's border for a table with
  holes. `VARARGTAB` reads `n`
  from the table, and raises `vararg table has no proper 'n'` unless it is an integer from 0 to
  1,073,741,823, as PUC-Rio Lua 5.5.1's `getnumargs` does.
- **Captured locals live in cells.** A closure's upvalue is a cell, which is open while the local's
  frame runs and names its stack slot, and closed once a return, a `CLOSE`, or an error leaves the
  local's scope, when it takes the slot's value. Closures made in one frame that capture the same
  local share its cell. The list of open cells, sorted by slot, names its cells without counting
  them, so a cell that every closure let go of is freed while its frame runs, and a later closure
  gets a new one.
- **A native function runs to its end.** A `NativeFunction` is a Rust `fn` that gets a
  `NativeCall`: its arguments, borrowed from the stack, and the heap. It pushes its results with
  `NativeCall::push`, and an error it returns is raised where it was called. Since M2.14 it can end
  its call with a protected call, as [Errors](#errors) describes, and `NativeCall::position` gives
  the chunk and line of the functions that called it. Since M2.16 it can call a function and go on
  with its results, in a plain call, and end its call with a coroutine's resume, yield, or close, as
  [Coroutines](#coroutines) describes (ADR-0053). Since M2.17 it gets what the standard library
  needs (ADR-0054): `NativeCall::tostring` gives a value's text, as
  [f-string instructions](#f-string-instructions) describes; `NativeCall::index` reads a field
  through `__index`, and `NativeCall::truth` tests truth through `__bool`, each calling a Lua
  metamethod by a plain call; `NativeCall::called_as` names the native function as the instruction
  that called it does, as PUC-Rio's `funcnamefromcode` does, for argument errors, and
  `NativeCall::callee` gives the native function itself; `NativeCall::error_value` gives an error's
  Lua value, as a protected call catches it, and returns an internal error instead;
  `NativeCall::load_text` loads source text; `NativeCall::registry` gives the state's registry; and
  `NativeCall::write_output` and `NativeCall::warn` write to the host's sinks, and since M3.26,
  `write_output` returns `Error::Stopped` when the output sink stops the script. Since M3.1,
  `Heap::create_native_closure` makes a native function of a Rust closure, which the native
  function holds through an `Rc` and drops when it is freed, so the embedding API's Rust functions
  are native functions too ([`lunite.md`](lunite.md#rust-functions)). Since M3.7,
  `Heap::create_native_with_upvalues` makes a native function that holds Lua values, a number
  fixed when it is made, as PUC-Rio's C closures hold upvalues (ADR-0060: native functions hold
  values): the heap holds a counted reference to each, releases them when it frees the function,
  and the loop collector follows them. The function reads and sets them with `NativeCall::upvalue`
  and `NativeCall::set_upvalue`, and the host with `Heap::native_upvalue` and
  `Heap::set_native_upvalue`; `string.gmatch`'s iteration function keeps its state there. Since
  M3.10 it gets what the table library needs (ADR-0062): `NativeCall::set_index` stores through
  `__newindex`, as PUC-Rio's `lua_settable` does; `NativeCall::length` takes a length through
  `__len`, as `lua_len` does; `NativeCall::less_than` and `NativeCall::equal` compare as `<` and
  `==` do, as `lua_compare` does; each calls a Lua metamethod by a plain call; and
  `NativeCall::can_push` tells whether the stack has room for a number of results, as
  `lua_checkstack` does.
- **Loading text.** `Vm::load_text` reads a chunk of source text with `lunite-syntax`, compiles
  it with `lunite-compiler`, names its chunk in each prototype's debug information, and loads it
  as `Vm::load` does, with a chosen `_ENV`, or returns `Error::Syntax` with PUC-Rio Lua 5.5.1's
  message for its first error: `input:1: unexpected symbol near '='`, the chunk named as
  `luaO_chunkid` writes it, or `C stack overflow` alone for nesting too deep. The VM depends on the
  two crates for this; base `load` and the embedding API's `Lua::load` use it (ADR-0054). Since
  M3.5 it reads a source under the state's limits: no longer than the source length, whose refusal
  is `Error::Syntax` with the syntax crate's message and, since M3.22, the setting that raises it,
  such as `source of 17 bytes is longer than the limit of 16 bytes (Limits::source_len)`, and with
  the bytes the memory limit leaves as the budget for the memory of reading it
  ([`syntax.md`](syntax.md#the-budget-for-the-memory-of-reading-a-source)). A refusal of that
  budget runs a loop collection, and reads the source once more under the bytes then left; a
  second refusal is `Error::MemoryLimit`. Since M6.5, compiling the source takes its memory from
  the same budget ([`compiler.md`](compiler.md#the-memory-of-compiling)), the message of the
  source's error needs room for the text that it quotes, and a load that a limit or the system stops
  leaves none of the chunk's functions and constants in the heap. Since M3.24, `Vm::load_text_with`
  loads text as
  `load_text` does, and compiles it with `lunite-compiler`'s `compile_with` and a `TopLevel`,
  so that with `TopLevel::Globals` the names the chunk's main function assigns are globals, as the
  interactive prompt compiles each chunk ([`cli.md`](cli.md#the-interactive-prompt-adr-0033));
  `load_text` passes `TopLevel::Locals`. The VM re-exports `TopLevel`.
- **Loading and dumping chunks.** Since M3.20, `Vm::load_binary` reads a precompiled chunk with
  `lunite-bytecode`'s `read_chunk`, which runs the verifier
  ([`bytecode.md`](bytecode.md#chunk-format)), and loads it as `Vm::load_text` loads a source,
  with the first upvalue set to `_ENV`, whatever its name, and the others `nil`. It refuses a chunk
  longer than the source length, as `load_text` does, and reads it with the bytes the memory limit
  leaves as the reader's budget, running a loop collection and reading it once more after a
  refusal, as `load_text` does; a second refusal is `Error::MemoryLimit`. Any other refusal is
  `Error::Syntax` with PUC-Rio's `name: bad binary format (why)`, the name without its first `@`
  or `=`, or `binary string` for a name that starts with the byte 27. `Vm::dump` writes a Lua
  function's prototypes as a chunk, with all their debug information or stripped, after making
  room under the memory limit for three times the bytes they take, and gives `None` for any other
  value. The host calls both, and `Vm::set_binary_chunks` decides whether the standard library may:
  `NativeCall::binary_chunks` reads the switch, and `NativeCall::load_binary` and `NativeCall::dump`
  call the two (ADR-0073). A chunk keeps no type hints, which a state doesn't keep either.
- **The name of a chunk.** The prototypes of a chunk share one copy of its name, and its bytes count
  once for all of them (ADR-0112: a chunk's name counts once). `ChunkName` holds the name and the
  number of prototypes in the heap that have it. `Heap::load` gives a prototype the `ChunkName` of
  the one it is nested in when the two hold the same copy. Otherwise, the prototype gets one of its
  own, which a host or a precompiled chunk can ask for. The first prototype with the name that joins
  the heap adds the name's bytes to the count, and the last one that is freed takes them off.
- **The owner of a function.** Since M4.4, `Heap::set_owner` gives a chunk's functions, nested ones
  included, an `Owner`, a number whose meaning is the host's, and `NativeCall::caller_owner` gives a
  native function the owner of the closest Lua function that called it. Native functions between the
  two are skipped, and a coroutine that holds no Lua function gives the owner of the code that
  resumed it. A chunk that `NativeCall::load_text` or `load_binary` loads gets the owner of the code
  that asked for it, and one that the host loads has none until the host sets it. `Vm::dump` writes
  no owner, and `load_binary` reads none, so a precompiled chunk can't claim one. The standard
  library's `require` tells script crates apart by it
  ([`package.md`](package.md#how-a-state-uses-the-graph)); the VM gives it no meaning of its own.
- **The registry and the sinks.** `Vm::registry` makes a table the first time it is asked for and
  holds it until the state is dropped, as PUC-Rio's registry holds the standard library's own
  values. `Vm::set_output_sink` sets where `print` writes, in the pieces it writes, and a state
  without one drops its output, as the sandbox spec's default does. Since M3.26, the sink returns
  `()` or a `ControlFlow<()>`, both of the trait `SinkFlow`, and `ControlFlow::Break` stops the
  script with `Error::Stopped` (ADR-0079: an output sink may stop the script). Since M3.16,
  `Vm::set_error_sink` sets where `io.stderr` writes, and `Vm::set_input_source` gives `io.stdin`
  a `Read` to read; a native function reaches them with `NativeCall::write_error` and
  `NativeCall::read_input`, and a state without a source reads the end of the file at once
  (ADR-0068: the standard streams through the host).
- **The loops.** `FORPREP` and `FORLOOP` keep PUC-Rio Lua 5.5.1's state in the loop's registers,
  as [`bytecode.md`](bytecode.md#loops) lays it out, with Lunite's half-open range: an integer
  loop counts its passes before the first from the last integer before the stop, so a stop of
  `i64::MIN` with a positive step, or a NaN, makes no pass, and a float stop above every integer
  lets the loop run to `i64::MAX`. A float loop runs while its variable is below the stop for a
  positive step and above it otherwise, so a NaN ends it. A start, stop, or step that isn't a number
  raises PUC-Rio's `bad 'for' initial value (number expected, got string)`, naming the limit or the
  step in PUC-Rio's order, and a step of 0 raises `'for' step is zero`. `TFORCALL` calls the
  iterator as `CALL` calls a function, so a Lua iterator runs in the same loop too.
- **`<close>` variables.** `TBC` and `TFORPREP` skip `nil` and `false`, and raise
  `variable 'x' got a non-closable value` for a value with no `__close` metamethod, naming the local
  that holds the register at that instruction in the debug information, or `?` when none does, as
  PUC-Rio's `luaG_findlocal` does. They keep the slot of each other value in a list, which
  [Metamethods](#metamethods) closes. `SETLIST` first grows the table's array part to hold every
  value it stores, as PUC-Rio's `luaH_resizearray` does.
- **Errors.** An error unwinds to the innermost protected call, or stops the host's call when none
  catches it, as [Errors](#errors) describes. Either way, the frames it leaves close the cells of
  the locals they captured, so closures made in them keep their values, and release every value
  they held.
- **Code that breaks the bytecode's rules.** A word that decodes to no instruction, a jump outside
  the code, a missing `EXTRA` word, or an index past a prototype's children raises
  `Error::InvalidCode`, an internal error, and a register, constant, or upvalue past the last reads
  `nil`. No prototype panics the interpreter.

M17.3 will have the interpreter rewrite an instruction that keeps seeing the same kinds of operands
into a form for them, such as an integer add, and rewrite it back when they change (ADR-0031:
instructions specialized in place). It comes only if the owner accepts the JIT, which would read
those forms as its record of types (ADR-0114). Both forms will give the same results and count the
same work units, so limits will stop a script at the same point. Specialized opcodes will never
leave the state: `string.dump` will write the generic ones.

### The quick loop

Most instructions of a script take a few steps: they add two integers, or read a table's field.
Around each, though, the interpreter has to look whether the instruction limit is reached, a hook is
on, or a loop collection is due. In the profile of M6.7, that and fetching the instruction took up
to two thirds of a program's time. So the VM has two ways to run an instruction (ADR-0111: a quick
loop beside the general code):

- **The general code** runs any instruction, with every check around it. It is `Vm::step`, in
  `crates/vm/src/vm/interpreter.rs`.
- **The quick loop** runs the usual instructions, one after another, and looks at what the checks
  are about only where it can have changed. It is `Vm::run_quickly`, in `crates/vm/src/vm/quick.rs`.

`Vm::execute` starts the quick loop, and runs the instruction at which it stops with the general
code. Then it starts the quick loop again. Built in M6.7, with these rules:

- **Both ways give the same.** A script gets the same results, errors, and loop collections, and
  takes the same instructions, work units, and bytes, whichever way runs it. So a fault in the quick
  loop shows as a difference, which the tests look for (invariant 24).
- **All of an instruction, or none of it.** When the quick loop can't finish an instruction, it has
  changed nothing, and the general code runs the instruction from its start. That is where each
  metamethod is called and each error is raised.
- **What it runs.** It copies values between registers, constants, and upvalues. It adds, subtracts,
  multiplies, and compares two integers or two floats, divides two floats, and takes the remainder
  of two integers. It tests and jumps. It reads and writes the fields and elements of tables and
  lists, and finds a field or a method through up to 16 `__index` tables. It makes tables, runs
  `for` loops over integers, lists, and tuples, and calls and returns from Lua functions. It leaves
  each of these to the general code when the values ask for more, such as an integer with a float, a
  weak table, a table that has to grow, or a store in the standard library. The code says exactly
  when: the operations on the heap are in `crates/vm/src/quick_paths.rs`.
- **The instruction limit.** The quick loop doesn't count each instruction. It knows how much of the
  limit is left, and checks at each call, return, and backward jump that every instruction up to the
  end of the function's code fits in that. It then works out how many ran from the place where it
  stops. When they don't fit, the general code runs them one at a time. So a limit stops a script,
  and a task pauses, at the same instruction either way.
- **When it doesn't run.** The general code runs every instruction while the thread has a hook, and
  the next one after a metamethod that a comparison of collections waited for. It also runs all of a
  function whose code holds a word that is no instruction, which only a host's own bytecode can.
- **Dropping a reference.** Most references that an instruction drops aren't an object's last, and
  the quick loop takes one from the count. When more is left to do, such as freeing the object, the
  heap does it, and the quick loop stops if a finalizer then waits.

The quick loop reads the code through an `Rc` that it shares with the prototype, whose words and
constants are in one allocation apart from the rest, `Body`. So it finds the prototype in its arena
once for each call, not for each instruction. Loading a prototype also checks, once, whether each of
its words is an instruction. The register stack keeps `nil` in every slot past its end, so a call
gets empty registers without writing them.

### Operators

Built in M2.10 as described here: `crates/vm/src/number.rs` holds the rules on numbers, and
`crates/vm/src/vm/operators.rs` and `crates/vm/src/vm/text.rs` run the instructions. Operators
follow [`language.md`](language.md#meanings) (ADR-0023: Python's operators and results on
numbers). Each operator works on the values below without a metamethod. For any other operands it
calls a metamethod, as [Metamethods](#metamethods) describes, and raises its error when neither
operand has one.

- **Integers** wrap around on overflow with `+`, `-`, `*`, unary `-`, and `**`, so
  `9223372036854775807 + 1` is `-9223372036854775808` and `2 ** 64` is 0. `//` and `%` round
  toward minus infinity, as PUC-Rio's `luaV_idiv` and `luaV_mod` do: `-7 // 2` is -4 and `-7 % 3`
  is 2. The smallest integer divided by -1 with `//` wraps around to itself, and `%` by -1 gives 0.
- **An integer and a float** give a float, the integer converted to the nearest float, so
  `9007199254740993 + 0.0` is `9007199254740992.0`. `/` always gives a float.
- **Floats** keep the results of IEEE 754, the floating-point standard. `//` is the floor of `/`,
  and `%` is C's `fmod` moved to the side of zero that its right operand is on, as PUC-Rio's
  `luai_nummod` computes it, so `5.5 % -2` is -0.5 and `-6.0 % 3` is `-0.0`.
- **`**`** of two integers, with an exponent that isn't negative, multiplies by repeated squaring
  and wraps around as `*` does. Any other pair gives `lunite_math::pow` of two floats, which is
  `x * x` for an exponent of 2, as PUC-Rio's `luai_numpow` is. No pair of numbers raises an error:
  `0 ** -1` is `inf`, `(-0.0) ** -1` is `-inf`, and `10.0 ** 400` is `inf` (ADR-0047).
- **Division by zero** raises an error with `/`, `//`, and `%`, whether the zero is `0`, `0.0`, or
  `-0.0`.
- **`+` on two strings** makes a new string of the bytes of both. Appending in place, which
  ADR-0032 decided, comes in M8.1.
- **Bitwise operators** take two integers. `<<` by 64 or more gives 0, and `>>` keeps the sign:
  `-8 >> 1` is -4, and `>>` by 64 or more gives 0, or -1 for a negative number. A negative count
  raises an error.
- **`==` and `is`** compare as `rawequal` does: numbers by value, so `1` equals `1.0`, strings by
  their bytes, booleans and `nil` by value, and tables, collections, and functions by identity.
  `Heap::raw_equal` gives the result. `==` of two different tables calls `__eq`, and `==` of two
  lists, tuples, or sets compares their values, as [Lists, tuples, and
  sets](#lists-tuples-and-sets) describes; `is` never does either.
- **`<` and `<=`** compare two numbers exactly, even an integer with a float when no float holds the
  integer, as PUC-Rio's `LTintfloat` does, so `9007199254740993 > 9007199254740992.0` is true. They
  compare two strings byte by byte, as C's `strcmp` orders them in the C locale, a shorter string
  before a longer one that starts with it. A NaN compares false with every value. Two lists, two
  tuples, or two sets compare as [Lists, tuples, and sets](#lists-tuples-and-sets) describes.
  `a > b` and `a >= b` run as `b < a` and `b <= a`.
- **`in`** looks up a key in a table without `__index`, so `nil in t` is false, and a float key
  with an integer value finds the integer's entry, unless the container has `__contains`. For two
  strings it searches the text with the Knuth–Morris–Pratt algorithm, which takes time linear in
  the two lengths, so no pair of strings makes one `in` run long. In a list or a tuple it looks for
  an element `==` the key, and in a set for a member equal to it as a key.
- **`#`** gives a string's length in bytes, a collection's length, and a table's border, as
  [Borders](#borders) describes.
- **Truth:** `Heap::truth` follows Python's rule (ADR-0025): `nil`, `false`, `0`, `0.0`, `-0.0`,
  `""`, an empty list, tuple, or set, and a table with no entries and no metatable are false, and
  every other value is true, a
  NaN and an empty table with a metatable included, unless a table's `__bool` decides
  (ADR-0026: the details of truth). `Heap::truth` returns `None` for such a table, whose `__bool`
  only the interpreter calls.

Each error has PUC-Rio Lua 5.5.1's message where Lua 5.5 raises the same error, and a message in
its style where only Lunite raises one (ADR-0047). The table gives each `Error` variant, an
expression that raises it, and its message. An instruction that raises one adds `chunk:line:` before
the message and, for some, the variable's name after it, such as `(local 'x')`, as
[Errors](#errors) describes.

| Expression | `Error` | Message |
| :- | :- | :- |
| `nil + 1`, `-{}`, `+"a"` | `Arithmetic` | `attempt to perform arithmetic on a nil value`, naming the type of the first operand that isn't a number |
| `"10" + 1`, `1 - "a"`, `-"a"` | `StringArithmetic` | `attempt to add a 'string' with a 'number'`: the event, the name of the metamethod without `__`, then the types of both operands, as PUC-Rio's string library words it; `-"a"` names `unm` and the string twice |
| `{} \| 1`, `"a" \| 1` | `Bitwise` | `attempt to perform bitwise operation on a table value`, naming the type of the first operand that isn't a number |
| `3.5 \| 1`, `~1e309` | `NoIntegerRepresentation` | `number has no integer representation`, when either float has no integer equal to it |
| `3.0 \| 1`, `~2.0` | `BitwiseOnFloat` | `attempt to perform bitwise operation on a float value` |
| `1 / 0`, `1 // 0`, `1.0 // -0.0` | `DivideByZero` | `attempt to divide by zero` |
| `1 % 0`, `1.0 % 0.0` | `ModuloByZero` | `attempt to perform 'n%0'` |
| `1 << -1`, `1 >> -1` | `NegativeShift` | `attempt to shift by a negative count` |
| `1 < "x"`, `{} <= {}` | `Compare` | `attempt to compare number with string`, or `attempt to compare two table values` for two of one type. `x > 1` for a `nil` `x` gives `attempt to compare number with nil`, because it runs as `1 < x` |
| `#nil` | `Length` | `attempt to get length of a nil value` |
| `1 in 2` | `Membership` | `attempt to test membership in a number value` |
| `xs[3]` for a list of 3 values | `IndexOutOfRange` | `list index out of range`, or `tuple index out of range` (ADR-0050) |
| `t[[1]]`, `t[([1],)]` | `Unhashable` | `unhashable type: 'list'`, naming the list or the set found (ADR-0050) |
| `1 in "abc"` | `MembershipInString` | `attempt to test membership of a number value in a string` |
| `t.x`, for a `t` whose `__index` is `t` | `IndexChain` | `'__index' chain too long; possible loop` |
| `t.x = 1`, for a `t` whose `__newindex` is `t` | `NewIndexChain` | `'__newindex' chain too long; possible loop` |
| A call through 16 `__call` objects | `CallChain` | `'__call' chain too long` |
| An `__index` function that indexes its table again | `CStackOverflow` | `C stack overflow` |
| `not t`, for a `t` whose `__bool` returns `1` | `BoolNotBoolean` | `'__bool' must return a boolean, not a number value` |

### Number to string

`Value::to_number_text` gives the text that `tostring` gives for a number, by the rules of PUC-Rio
Lua 5.5.1's `tostringbuffFloat`:

- An integer is written in decimal.
- A float is written with C's `%.15g` or, when that text doesn't read back as the same float, with
  `%.17g`, so every float reads back as itself. When the text then holds only digits and a `-`,
  `.0` follows it: `100.0`, `-0.0`, and `9007199254740992.0`, while `1e+15` and `0.1` stay as
  they are.
- `%g` rounds the float to that many significant digits, ties to even. It writes the result in
  fixed notation when its decimal exponent is from -4 to one less than the number of digits, and
  in scientific notation otherwise, with at least two digits in the exponent, and leaves out the
  zeros at the end of the fraction. So `1 / 3` is `0.33333333333333331`, `1e-5` is `1e-05`, and
  2^63 is `9.2233720368547758e+18`.
- The infinities are `inf` and `-inf`, and every NaN is `nan`, whatever its sign (ADR-0028).
  PUC-Rio prints `-nan` for a NaN whose sign bit is set, so conformance scripts print no NaN.

Rust's `{:e}` formatting writes the exact digits, rounded ties to even as glibc's `printf` rounds
them, so the code builds `%g` from it, and reads the text back with `str::parse`, which rounds as
`strtod` does.

Built in M3.8, `lunite_vm::format_float` writes a float's magnitude as C's `%e`, `%f`, or `%g`
writes it, chosen by a `Notation`, with any precision and with or without the alternate form `#`,
for `string.format` and the format specification mini-language alike. Every digit is exact, by
the same rounding: a finite float's exact value has at most 767 significant digits and 1,074
digits after the point, so every digit past those is 0. Inside the VM the text keeps such a run of
zeros as a count, so the mini-language counts a precision of a billion digits as work units, and
makes room for them, before it writes one. The caller writes the sign, and every NaN is `nan`.

### f-string instructions

`JOIN` joins the text that `tostring` gives for each part. `REPR` writes a string in double quotes,
as `string.format("%q")` does: with a backslash before `"`, `\`, and a line feed, which stays in
the text, and each other control byte, 0 to 31 and 127, as `\` and its value in decimal, with
three digits when a digit follows it. For any other value, `REPR` writes its `tostring` text.
`FORMAT` writes a field with a spec, as the base function `format` does
([`stdlib.md`](stdlib.md#formatted-strings)).

Built in M2.17 in `crates/vm/src/vm/text.rs`, as PUC-Rio Lua 5.5.1's `luaL_tolstring` writes a
value's text (ADR-0054): a value's `__tostring`, called by a plain call, gives it, and must return a
string or a number, or the call raises `'__tostring' must return a string`; otherwise `nil`, a
boolean, a number, and a string have their own, and a table, a function, or a thread is named by its
metatable's `__name` when that is a string, or by its type, then `: #` and its object ID, as in
`table: #1` ([`memory.md`](memory.md#object-ids)). Since M3.11 a list, a tuple, or a set writes its
elements, each as `REPR` writes it, a string in double quotes, with `", "` between them, as `[1,
"a"]`, `(1,)`, `set([1, 2])`, and `set()` for an empty set; and where a collection holds itself, as
an element or deeper, it writes `[...]`, `(...)`, or `set(...)` and stops, so a list that holds
itself writes `[[...]]` (ADR-0063: the text of a collection). Each level of collections counts as a
nested call, so more than 200 at once raise `C stack overflow`, and each byte of the text counts a
work unit, with room made for it under the memory limit first. `JOIN` writes a string's own bytes
without asking its metatable, since the text between an f-string's fields is a string too. `REPR`
writes a `!r` field when the field is evaluated, and `JOIN` writes the other fields when it joins
them. Since M6.4, each string that they copy counts a work unit for each 64 bytes (ADR-0107). Since
M6.5, they write into one buffer, which grows only as far as the memory limit leaves room and then
becomes the string.

Built in M3.8 (ADR-0061: format widths count UTF-8 characters, spec errors use Python's words, and
each f-string field is written when it is evaluated):

- `FORMAT dst value spec` reads a string from the register `spec`; any other value there is
  `Error::InvalidCode`, which no compiled chunk holds. A value whose metatable has `__format` gets
  its first result, called by a plain call with the value and the spec, which must be a string, or
  the call raises `'__format' must return a string`. A number or a string is written by the
  mini-language of `crates/vm/src/format.rs`, which follows CPython 3.12's `formatter_unicode.c`
  rule by rule; an empty spec on any other value gives its `tostring` text, and any other spec
  raises `attempt to format a table value`, named for the value's type, with the variable that held
  it, as in `(local 't')`. A spec the mini-language refuses raises CPython's message, lowercased.
- The mini-language knows the length of its text before writing it, so `FORMAT` counts a work unit
  for each byte and makes room for the text under the memory limit first, as
  [`sandbox.md`](sandbox.md#limits) asks. Since M6.4, each byte of the spec counts one too.
- The compiler adds a `JOIN` of one register after each plain field that another field follows,
  so each field becomes text when it is evaluated, left to right, as in Python. A `JOIN` of one
  string leaves it in place. So in `f"{t} {g!r}"`, the table `t` gets its ID, and its `__tostring`
  runs, before the function `g`.
- `NativeCall::format` gives a native function what `format(value, spec)` gives: with no spec, the
  `tostring` text that a field with no spec writes, and with a spec, even an empty one, what
  `FORMAT` writes, with the position of the Lua function that called it in its errors.

### Limits

The interpreter enforces the memory and instruction limits of
[`sandbox.md`](sandbox.md#limits), which `lunite_vm::Limits` holds with the source length, and
`Heap::set_limits` sets. Built in M3.5 (ADR-0014: the VM is the sandbox; ADR-0021: instructions
are limited per call; ADR-0059: no Lua code runs after a limit stops a call), with finite defaults
since M3.22 (ADR-0030: finite limits by default; ADR-0075: every heap starts at them):

- **The defaults.** A new heap starts with `Limits::default()`: 268,435,456 bytes of memory,
  1,000,000,000 instructions and work units for each call, and sources of 16,777,216 bytes.
  `Limits::none()` holds no memory or instruction limit, and sources of up to 4,294,967,294 bytes,
  `lunite_syntax::MAX_SOURCE_LEN`.

- **The instruction budget.** The heap counts every instruction the interpreter runs and every work
  unit. `Vm::call`, `Vm::collect`, `Vm::resume_coroutine`, `Vm::close_coroutine`, and dropping the
  state each start a budget at what the heap has counted, and the interpreter refuses an instruction
  with `Error::InstructionLimit` once the instructions and units since the start reach the limit, so
  a script that needs `n` runs under a limit of `n` and stops under `n - 1`. Since M6.7, most
  instructions aren't counted one by one, and [The quick loop](#the-quick-loop) says how the limit
  stays exact. Since M3.14, a coroutine that the host resumed with `OnLimit::Pause` pauses before
  that instruction instead, where [Coroutines](#coroutines) says a pause can fall. A native function
  calls Lua through `NativeCall::call` or a protected call, never through `Vm::call`, so the budget
  restarts only when the host calls.
- **The work units.** [`sandbox.md`](sandbox.md#work-units) lists what each operation counts, and
  `crates/vm/src/work.rs` holds the rates: 64 bytes, four values, or 16 instructions of a function's
  code are one unit (ADR-0107). An operation counts in one of three ways:
  - One that knows its work first, such as joining two strings or repeating a list, takes all its
    units at once, and stops before it allocates when they would pass the limit.
  - One that finds its work as it goes, such as a comparison of lists or an operator on sets, checks
    the limit at each step.
  - One that can't stop partway only adds to the count, so the instruction after it stops the
    script: a table operation, the values that a call moves, a rebuild, a collection, and the code
    that is read to name an error's variable.
- **Calls without an instruction.** An instruction that makes a call counts one. The VM also makes
  calls that no instruction asks for one by one: those of a native function, of a message handler,
  which an error in it calls again, and of a hook. Each counts a unit. Otherwise, one instruction
  could make up to 200 calls for the price of one, as a `__tostring` that is `tostring` does until
  the calls nest too deep.
- **A native function's work.** Since M3.7, a native function counts its own work with
  `Heap::spend`, which takes the units before the work and refuses them all when they would pass the
  limit, and reads the units left with `Heap::work_left`, so work it measures as it goes, such as
  the pattern matcher's steps, stops before it passes the limit (ADR-0060). Since M6.4,
  `NativeCall::spend` does the same, but lets a task that may pause go on, as the next point says,
  and `NativeCall::raw_equal` compares two values as `is` does and counts it. Both `spend` functions
  take a `usize`, which has only 32 bits on the web. A script can choose a larger number, as in
  `('x'):rep(1 << 40)`, so `Heap::spend_units` and `NativeCall::spend_units` take such a number as a
  `u64`, and it counts alike on every target.
- **Work inside an instruction of a task that may pause.** A pause falls between instructions, so a
  budget that runs out inside one would end the task. `crates/vm/src/vm/budget.rs` holds what
  happens instead, wherever the task could pause at that point (ADR-0107):
  - `Vm::spend`, which `NativeCall::spend` calls, counts the units and lets the work go on as long
    as the call has taken no more than twice its limit. `Vm::spend_units` does so for
    `NativeCall::spend_units`. Both are for work that grows only as fast as its data, such as
    copying a string, or that the memory limit bounds, such as a list of a table's elements.
  - `Vm::within_budget` runs an operation that was refused again, with one whole budget of its own.
    It is for work that can make far more than it is given, such as repeating a list.
- **The memory limit.** Every allocation admits its charge before it allocates
  ([`memory.md`](memory.md#charges-and-growth)). One that can be tried again whole runs inside
  `Heap::with_room`, which runs one loop collection when the allocation fails for want of memory,
  and tries it once more. One that hands over counted references, such as a closure taking its
  cells, makes room for its bytes first, with `Heap::make_room`, so that it can't fail after it
  takes them. A second refusal is `Error::MemoryLimit`. Since M3.7, `Heap::make_room` is public,
  so a native function that builds a result in a buffer of its own, as the string library does,
  makes room for the buffer first. Since M6.5,
  [`memory.md`](memory.md#what-the-memory-limit-counts) has one rule for every such buffer, and a
  native function follows it with these:
  - `Heap::reserve` and `Heap::reserve_exact` check a buffer against the limit and grow it. They
    take a `usize`, so a function checks a number that a script chose and that 32 bits don't hold
    with `Heap::make_room` first, and the script gets the limit's error on every target.
  - `NativeCall::holding` sets a buffer aside while the function calls back into the VM.
  - `Heap::create_string_from` makes a string of a buffer without a second copy, and
    `NativeCall::write_output_string` writes a string to the output without one.
  - `Heap::make_room_in_parts` makes room for memory that the function takes in several parts, which
    can't report a refusal.
- **When the system refuses memory.** Since M6.5, every allocation whose size a script decides
  gives `Error::OutOfMemory`, after one loop collection and a second try, and the meter asks the
  system for the memory of small blocks ahead. A collection that the schedule starts and the
  finalizers that wait are put off instead, since no script asked for their memory
  ([`memory.md`](memory.md#when-the-system-refuses-memory)).
- **A limit's error.** `Error::MemoryLimit` and `Error::InstructionLimit` pass every protected call,
  `resume`, and finalizer to the host, as `StaleHandle` does; `Error::is_limit` names them, and
  `NativeCall::error_value` returns them as errors instead of values. They get no position and no
  hint. On their way out, no message handler and no `__close` runs. The frames they leave are
  unwound and release what they held, and a coroutine they leave is dead. Since M3.22, each
  message names the method of `Limits` that raises its limit, as
  `memory limit of 4096 bytes reached (Limits::memory)` and
  `instruction limit of 1000 reached in one call (Limits::instructions)`, and a source past the
  source length gives the lexer's message and `(Limits::source_len)`. Since M3.16,
  `Error::Exit`, which `os.exit` raises with its status and whether to close the state, does the
  same, and `Error::is_stop` names it and the limits' errors (ADR-0068). Since M3.26,
  `Error::Stopped`, which the host's output sink raises, does the same too, and `Error::is_stop`
  names it (ADR-0079).
- **Finalizers after a limit.** `Vm::call` holds every finalizer still waiting for the next
  collection ([`memory.md`](memory.md#finalizers)), and so does a host's resume that pauses. A
  finalizer that a limit stops after the call's work ended stops the call too: its results, or its
  error's value, are released, and the limit's error is returned. Since M6.4, a finalizer counts a
  work unit before it runs, and a task that may pause pauses with those that its budget has no unit
  for still waiting. Dropping the state runs the finalizers that remain under its limits, and writes
  a limit's error as the warning `error in __gc (` and its message and `)`.

### The host's clock

A state reads the time only through the clock it holds, so that a host can replay a recorded run
with the times it recorded, and a web host, whose standard library has no clock, can give the
browser's (ADR-0028). Built in M3.15, as ADR-0067 decided (the host's clock as a `Clock` trait,
whose standard processor clock counts from the state's start):

- **The trait.** `Clock`, with `time(&self) -> i64`, the wall clock's whole seconds since the Unix
  epoch, rounded down, as C's `time` gives them, and `processor_time(&self) -> Duration`, of which
  only the difference between two readings has a meaning, as with C's `clock`. `Debug` is its
  supertrait, so the VM keeps a derived `Debug`.
- **The state's clock.** `Vm::set_clock` gives a state an `Rc<dyn Clock>`, or takes its clock away
  with `None`, and `Vm::clock` returns it. A VM that `Vm::new` or `Vm::with_seed` makes has none;
  the `lunite` crate gives each state its host's clock, or else the standard one where the
  standard library has a clock ([`lunite.md`](lunite.md#the-api)). A native
  function reads it with `NativeCall::clock`, which `os.time`, `os.clock`, and `os.date` call, and
  which returns `None` when the state has no clock.
- **The local time zone.** Since M3.16, `Clock::zone(time)` gives a `Zone`: the seconds local time
  is ahead of UTC, whether daylight saving time is on, and the name `%Z` writes, as C's
  `localtime` finds them at `time`. Its default body gives `Zone::UTC`, because Rust's standard
  library has no time zones, so local time is UTC unless the host's clock gives another zone
  (ADR-0068: local time from the clock).
- **The standard clock.** `SystemClock` reads `SystemTime` for its wall clock, and counts the time
  since it was made, from `Instant`, as its processor clock, because the standard library has no
  clock of the processor time a program uses. It counts wall time, so it runs on while a script
  waits or other threads run, where PUC-Rio Lua 5.5.1's `os.clock` counts only the processor time
  its process uses. It doesn't exist on `wasm32-unknown-unknown`, whose standard library has no
  clock.

## Metamethods

Every event in §2.4 of the manual is supported: arithmetic, bitwise, `__len`, `__eq`, `__lt`,
`__le`, `__index`, `__newindex`, `__call`, `__close`, `__gc`, `__mode`, `__name`, `__tostring`,
`__metatable`, and `__pairs`, apart from `__concat`, which went with `..`. Three are new:
`__contains`, for `in` (ADR-0024: the details Python's operators and 0-based indexes leave open),
and `__bool`, for truth, and `__format`, for an f-string field with a spec (ADR-0026:
the details of f-strings, locals, collections, and truth).

Built in M2.11 for the events the VM reads (ADR-0048: the metamethods the VM reads, `__mode` read at
`setmetatable`, and warnings to a host sink): the arithmetic and bitwise events, `__unm`, `__bnot`,
`__len`, `__eq`, `__lt`, `__le`, `__index`, `__newindex`, `__call`, `__close` when a block, a loop,
or a return closes a variable, `__contains`, `__bool`, `__gc`, and `__mode`, as
`crates/vm/src/meta.rs`, `crates/vm/src/vm/metamethods.rs`, and `crates/vm/src/vm/finalizers.rs`
hold them. M2.17 built `__tostring`, `__name`, `__metatable`, and `__pairs` with the functions that
read them: `tostring`, `print`, and f-strings read `__tostring` and `__name`; `getmetatable` and
`setmetatable` read `__metatable`; and `pairs` reads `__pairs`, which it calls by a plain call
(ADR-0054). `lunite_vm::Event` names every event, and `Heap::metamethod` reads a value's
metamethod for one, as PUC-Rio's `luaL_getmetafield` reads it. M3.8 built `__format`, which
`FORMAT` and the base function `format` read, as [f-string instructions](#f-string-instructions)
describes. M2.14 added `__close` when an error closes a variable, as [Errors](#errors) describes.
[`memory.md`](memory.md) describes `__gc` and `__mode`, and the loop collector, which M2.12 built in
`crates/vm/src/collector.rs` and which runs at the same safe points as finalizers, after the
instruction whose allocations call for it. The code settled what the design left open:

- **Which metatable.** A table has its own, and so does a userdata, since M3.2. Every other value
  shares its type's: one each for `nil`, booleans, numbers, strings, and functions, as PUC-Rio's
  `G(L)->mt` keeps them, which the string library and `debug.setmetatable` will set.
  `Heap::set_metatable` sets either, and `Heap::metatable` reads it. A metamethod is a metatable's
  field, read without metamethods, and `nil` means none.
- **Calls without native recursion.** A metamethod that is a Lua function runs in a frame of its
  own, as any call does, and the frame records how its result finishes the instruction that called
  it: stored in a register, tested for truth, or dropped, as PUC-Rio's `luaV_finishOp` finishes an
  instruction after a metamethod yields. A native metamethod runs at once. More than 200 metamethods
  and finalizers waiting for their calls to return at once raise `C stack overflow`, PUC-Rio
  Lua 5.5.1's message at its `LUAI_MAXCCALLS` of 200 nested C calls. A metamethod that calls itself
  without end stops with that message at a depth of 200 here, and at 196 in `lua`, whose own C calls
  count toward the limit too.
- **Operators.** An operator whose operands it doesn't take calls the metamethod of the first
  operand that has one, then the second's, with both operands, as PUC-Rio's `luaT_trybinTM` does,
  and its first result is the value. `+` of two strings joins them without a metamethod, so
  `"x" + t` calls `t`'s `__add`. A bitwise operator calls a metamethod for any operand that isn't an
  integer, a float included, and raises the error of the table above when neither has one. Unary
  `-`, `~`, and `#` pass their operand twice. `#` of a string never calls `__len`, and `#` of a table
  without `__len` gives its border. Unary `+` has no metamethod (ADR-0024).
- **Comparisons.** `==` calls `__eq` only for two tables that aren't the same table, or, since
  M3.2, two userdata that aren't the same userdata; a table and a userdata are never equal. `<` and
  `<=` call `__lt` and `__le` for any pair that isn't two numbers or two strings, with `>` and `>=`
  and the immediate forms passing the operands in the order of the comparison they run as, as
  PUC-Rio's do; there is no `__le` from `__lt`. `k in v` calls `v`'s `__contains` with `v` and then
  `k`, as Python's `v.__contains__(k)` takes them. The truth of the first result, by Python's rule,
  `__bool` included, decides each of them (ADR-0026).
- **`__bool`.** A truth test of a table or a userdata whose metatable has `__bool` calls it with
  the object, and it must return a boolean, or the test raises `'__bool' must return a boolean, not
  a number value`, naming the type it returned. Userdata joined in M3.2; no other type's truth
  reads `__bool`.
- **`__index` and `__newindex`.** An index of a table that has a value for the key gives it;
  otherwise the table's `__index`, or for any other value its type's, is called with the object and
  the key when it is a function, and indexed in turn when it is any other value. An assignment
  stores into a table that has the key, or has no `__newindex`, and otherwise follows `__newindex`
  the same way, with the value as a third argument. The table it ends at may be read-only for
  scripts ([Read-only tables](#read-only-tables)). After 2,000 metamethods that aren't functions,
  PUC-Rio's `MAXTAGLOOP`, an index raises `'__index' chain too long; possible loop` and an
  assignment `'__newindex' chain too long; possible loop`. A value with no metamethod along the way
  raises `attempt to index a boolean value`, with its type.
- **`__call`.** A call of a value that isn't a function calls its `__call` with the value as the
  first argument, as PUC-Rio's `tryfuncTM` does, through as many as 15 objects; a sixteenth raises
  `'__call' chain too long`. This holds for `CALL`, `TAILCALL`, `TFORCALL`, `Vm::call`, a
  metamethod's own call, and a finalizer. A value with no `__call` raises
  `attempt to call a table value`.
- **`__close`.** A block's `CLOSE`, a loop's end or `break`, and each return close the open
  `<close>` variables of their scope, the last opened first, by calling each one's `__close` with
  its value alone, as PUC-Rio Lua 5.5.1 does when no error closes it. `__close` is read when the
  variable closes, so a metatable that lost it raises `attempt to call a nil value`. The instruction
  runs again after each call, as PUC-Rio's `luaV_finishOp` repeats it, and a return's values stay
  below the call. A `TAILCALL` while a `<close>` variable of the frame is open, which the compiler
  never emits, raises `Error::InvalidCode`.

## Errors

A Lua error is a value carried in `Err` back through each frame, never a panic. Each frame on the
way closes its `<close>` variables. `pcall` and `xpcall` catch errors, except the limit errors of
[`sandbox.md`](sandbox.md). Runtime messages for the errors Lunite shares with Lua 5.5 match
PUC-Rio Lua 5.5.1's, including the variable description the bytecode allows, as in
`attempt to index a nil value (global 'config')` and `attempt to call a nil value (method 'draw')`.
An error with a `nil` value becomes a string, as Lua 5.5 does.

Beside each message, which stays as it is, an error carries the span of the failing expression
from the debug information and, once it reaches the host, a hint such as "did you mean `print`?"
(ADR-0029: runtime errors with their source line, a caret, and a hint). The VM works out no hint
while the script runs, so `pcall` and its cost don't change.

Built in M2.15, as ADR-0056 decided (an error points at the value at fault, and its hint is
gathered when it leaves the script). `crates/vm/src/vm/names.rs` finds the span with the variable,
and `crates/vm/src/vm/hints.rs` holds the hints:

- **The span.** `Position::span` is the span of the instruction that set the register holding the
  value the message names, when one did: `pirnt` in `pirnt("hi")`, `t.x` in `t.x.y = 1`, `b` in
  `a + b`, and a local's name where a `MOVE` copied it to call it. Otherwise it is the span of the
  instruction that raised the error, the whole failing expression: `t.x` when `t` is a local or an
  upvalue the instruction reads in place, `1 < {}`, or a loop's header. The spans are those of
  [`compiler.md`](compiler.md#spans).
- **When a hint is gathered.** `describe` asks for a hint only when the error leaves the script: no
  protected call is in progress, the running coroutine, if any, is one the host resumed, whose
  error the host gets (M3.14), and no finalizer runs. It reads the failing frame, which still holds
  every value, before any frame is left, and changes nothing in the state but the count of work
  units, which the code it reads adds to since M6.4. An error that `pcall`, a coroutine's `resume`,
  or a finalizer's warning catches costs only that test.
- **The hints**, as `Hint`'s `Display` writes them:
  - `DidYouMean`, "did you mean `print`?", for a message that names a global, a field, or a
    method whose value is `nil`. The candidates are the string keys of the table the name was read
    from, found from the instruction that read it, and of the tables that its metatable's
    `__index` fields lead to, at most 100 tables, each once; and for a global, the locals active
    at the instruction and the function's upvalues but `_ENV`. The table is known when it is an
    upvalue's, a register's that no instruction may have set since the read, or the object a
    method call passes; `get().x` reads its table from the register the field goes to, so it gets
    none. A candidate is a name a script can write, of at most 64 bytes, one or two edits away by
    the optimal string alignment distance (an insertion, a deletion, a change, or a swap of two
    neighboring bytes is one edit), and fewer edits away than the name has bytes. The fewest edits
    win, then the lowest name in byte order. A name longer than 64 bytes, or more than 1,000
    candidates, gives none.
  - `Nonlocal`, "add `nonlocal count`", for `local 'count' read before assignment`, when an
    enclosing function has a local `count` active at the `CLOSURE` that makes the failing
    function's closure, the nearest first. A prototype doesn't know its parent, so the VM finds it
    among the live prototypes, up to 256 levels out.
  - `Tostring`, "convert with `tostring(n)`, or use an f-string", for `+` between a string and a
    number, in either order.
  - `CallWithColon`, "call it with `:`", for `attempt to index a nil value (local 'self')`, when
    `self` is register 0 of a function with a parameter, as a function defined with `:` has.
  - `Length`, "the list has 3 elements, at indexes -3 to 2" or "the list is empty", for a list or a
    tuple indexed out of range when the failing instruction's operand is one, not a table whose
    `__index` led to it.

Built in M3.18, as ADR-0071 decided (the host's modules' cache, and `module 'x' not found` as an
error kind that carries its hint): a native function can raise an error with a hint of its own.
`NativeCall::error_leaves_script` tells whether an error it raised now would leave the script, by
the test `describe` makes, and `NativeCall::did_you_mean(name, tables)` gives `DidYouMean` for the
string key of `tables` closest to `name`, by the rule above but without the condition that a
candidate be a name a script can write, since a module's name may hold dots. Like `describe`, it
changes nothing in the state. `require` uses both: when `module 'x' not found` leaves the script, it
raises `Error::ModuleNotFound { name, tried }` inside `Error::Runtime`, with its caller's position
and the hint over the names of the host's modules. Its `Display` is `module 'x' not found`, then a
colon and `tried`, the messages of `package`'s searchers, in a state with `package`. Otherwise
`require` raises the message's string, as PUC-Rio's `luaL_error` does, so a script that catches the
error sees the same message ([`stdlib.md`](stdlib.md#libraries)). Since M4.4, `Hint::Text` holds a
hint that a native function words itself, such as the one that names the `Cargo.toml` to change for
a script crate that isn't listed.

Built in M5.2, as ADR-0083 decided (Python's names get a hint of their own, before the closest
name): `Hint::Python` holds what Lunite has in place of a name that a Python programmer expects.
When a message names a global from this table whose value is `nil`, its hint comes from the table,
and the VM doesn't look for the closest name, which misleads: `len` is two edits from `set`.

| Name | Hint |
| :- | :- |
| `True`, `False`, `None` | did you mean `true`, `false`, or `nil`? with the one that matches |
| `len` | use `#x` for the length of `x` |
| `str` | did you mean `tostring`? |
| `range` | use `for i = 0, n do` |

They are ordinary names, so a script that defines its own `len` calls it and gets no hint, and a
field or a method named `len` gets the closest key of its table. The table is
[`PythonName`](syntax.md#pythons-names-adr-0083) in `lunite-syntax`, because the compiler's
undeclared-variable errors (M8.3) will read it too, and `lunite-compiler` doesn't depend on
`lunite-vm`. A read of `True` that raises no error, such as `while True do`, gets no hint until M8.3
makes it a compile error in every chunk (ADR-0086: Lunite is strict only), because the VM gathers a
hint only for an error.

Built in M5.4, as ADR-0084 decided (`RuntimeError` holds the frames an error left): the VM gathers
a traceback of each error that reaches the host as a runtime error, in
`crates/vm/src/vm/traceback.rs`, and `Vm::take_traceback` gives it to the host.

- A `TraceFrame` gives its chunk's name, its line, and its function's name, as `debug.traceback`
  finds them, and its `Display` is that function's line, such as `main.lit:2: in local 'check'`. A
  native function's frame has the chunk `[C]` and no line. The host's level, which
  `debug.traceback` shows last as `[C]: in ?`, is no frame that the error left, so the list leaves
  it out, and a function that made a tail call has no frame.
- The VM gathers the frames where it gathers a hint: when the error is raised, before any frame is
  left, and only for an error that leaves the script. So an error that `pcall` catches costs only a
  few tests, and gathers none.
- It covers one from `error`, a library function, or a host's native function too, which has no
  location. A limit's error, `os.exit`'s, the host's stop, an internal error, and a refused
  allocation aren't runtime errors, so they have none.
- Of more than 22 levels, the host's included, it keeps the first 10 and the last 11, as
  `debug.traceback` does. It reads only the two ends of the stack, so an error from a stack overflow
  costs no more than another.
- A native function that returns the error of a call it made, as `table.sort` does with its
  comparator's, passes on the frames gathered inside that call. Any other error it returns gets the
  frames of its own call, and an error it drops takes its frames with it. A native function that
  makes the error anew, as the embedding API does from a Rust value, takes the frames with
  `NativeCall::take_traceback` and gives them back with `NativeCall::set_traceback`. The VM tells
  the first case by comparing the two errors, and NaN isn't equal to itself, so an error whose value
  is NaN gets the frames of the native function's own call.
- As `describe` does, it changes nothing in the state but the count of work units, which naming each
  level adds to. No limit stops it, because the script has already ended. So it bounds what it
  takes: at most 21 frames, each with at most 200 bytes of a name, which a script may make as long
  as its source, and one walk of the loaded modules for the names of the functions that no Lua
  function called by a name.

Built in M2.14, as ADR-0051 decided (the script checked in the VM's tests, protected calls as
frames of the one loop, runtime errors kept typed, and `pcall` catching all but internal errors).
`crates/vm/src/vm/protect.rs` holds protected calls and unwinding, and
`crates/vm/src/vm/names.rs` the positions and names of errors. The code settled what the design
left open:

- **Errors stay typed.** An error that an instruction of a Lua function raises is
  `Error::Runtime`: its kind, such as `Error::NotIndexable`, with a `Position`, the chunk's name
  and the instruction's line, and the `Variable` its message names, if any, whose `Display` is
  PUC-Rio's message, such as `main.lit:3: attempt to index a nil value (global 'config')`.
  `Error::kind` gives the kind of either form. `error(v)` raises `Error::Value`, which holds `v`, a
  counted reference that whoever gets the error owns. The VM makes a message string only when a
  script needs the error as a value: as `pcall`'s result, a handler's argument, or `__close`'s
  second argument. `Heap::error_text` gives the text of any error, an error value's included.
- **Positions.** A position shows the chunk's name as PUC-Rio's `luaO_chunkid` does: a name that
  starts with `=` or `@` without that character, cut to fit 60 bytes, a longer `@` name keeping its
  end after `...`, and any other name as `[string "..."]` with its first line, cut to 45 bytes. A
  line the debug information doesn't give, as in a function from a stripped chunk, shows as `-1`,
  as PUC-Rio's `luaG_addinfo` writes it (ADR-0073), and `NativeCall::position` gives no position
  for it, as `luaL_where` gives none. An error a native function returns gets
  no position, as an error a C function raises gets none in PUC-Rio, such as
  `invalid key to 'next'`; a native function that wants one, as `error` and the library's argument
  errors do, writes it from `NativeCall::position(level)`, which walks the levels as PUC-Rio's
  `luaL_where` does, `pcall` below the function it called counting as a level with no position.
  `OutOfMemory` gets none either, as PUC-Rio's memory error has none.
- **Variable names.** The names come from a symbolic execution of the bytecode, a port of PUC-Rio
  Lua 5.5.1's `getobjname`: the last instruction before the running one that set the register, not
  inside a jump, names it as a local, an upvalue, a string constant, a global or a field read with
  a constant key (`integer index` for a constant integer key and `?` for a key that isn't a string
  constant), or a method. A call names the register of the function it calls, a generic `for` its
  iterator, `(for iterator 'for iterator')`, and a metamethod that can't be called is named by the
  event of the instruction that called it, `(metamethod 'add')`, `contains` for `in`, and `bool` for
  a test of truth; a finalizer's is `(metamethod '__gc')`. An index or an assignment names its
  operand only when the operand itself is at fault, not a value an `__index` or `__newindex` led
  to. An operator names the first operand at fault, PUC-Rio's choice, when a register holds it; a
  constant or an immediate operand isn't named. Lunite's own errors whose messages end with an
  operand's type name it too: `attempt to test membership in a number value (local 'c')` and
  `attempt to perform bitwise operation on a float value (local 'f')`. Since M6.4, this search
  counts a work unit for each 16 instructions or locals it reads, and an error one for each 64 bytes
  of the names and the message it copies, since a script can catch errors in a loop (ADR-0107).
- **Protected calls.** A native function ends its call with a protected call through
  `NativeCall::protected_call`: the VM calls the first value it pushed with the others, as a frame
  of its one loop, and the native's results become `true` and the callee's results, or `false` and
  the error's value. The callee and its arguments stay where the native pushed them, and the
  native's own slot holds the handler, since nothing reads the native any more. Through
  `NativeCall::protected_call_of_arguments`, the VM calls the native's own arguments instead, where
  they lie, the first with the others and then the values it pushed, so a protected call takes as
  many arguments as the stack has room for, as PUC-Rio's `lua_pcallk` does; the argument at the
  index it gives, if any, is the message handler, taken out of the arguments as `xpcall` takes its
  handler out (ADR-0069). `pcall` and `xpcall` make this call. Each protected call counts as a
  nested call, as a C call does, and the 201st nested at once ends with `false` and
  `C stack overflow`, raised inside it. A protected call in a tail call keeps its caller's frame,
  whose `RETURN` after the `TAILCALL` returns its outcome.
- **What a protected call catches.** Every runtime error, every error value, and `OutOfMemory`,
  whose value is `not enough memory`. `StaleHandle` and `InvalidCode` pass through every protected
  call to the host, and so do the limit errors ([Limits](#limits)). An error whose message has no
  room becomes the error of that refusal: the limit's, or `not enough memory` in place of any other
  message. That string always has a slot and a place in the intern table, and only its 17 bytes come
  from the system (M6.5), so the value is `nil` only when the system refuses even those. PUC-Rio
  keeps the string made in advance, which would add its bytes to every state.
- **Message handlers.** `xpcall`'s handler runs as a frame above the frames the error stopped,
  before any of them is left, as PUC-Rio's `luaG_errormsg` calls it, and its first result is the
  error's new value. An error in the handler calls it again with that error's value, and once 220
  calls are nested, PUC-Rio Lua 5.5.1's `LUAI_MAXCCALLS / 10 * 11`, the value becomes
  `error in error handling` without another call. A `nil` value becomes `<no error object>` after
  the handler, or at once without one.
- **Closing on an error.** After the handler, the frames above the protected call are left, the
  cells of their locals close, and the comparisons of collections they ran are dropped. Their open
  `<close>` variables then close one at a time, the last opened first, each `__close` called as a
  frame of the loop with the variable's value and the error's value, as PUC-Rio's
  `luaD_closeprotected` calls them. An error in a `__close` goes to the same protected call, through
  its handler, and replaces the error's value for the variables left. The error's value waits in the
  callee's slot meanwhile, so closing a variable or ending the protected call needs no room on a
  full stack. A `__close` that would be the 201st nested call isn't called, and the protected call
  ends with `C stack overflow`.
- **A full stack.** A call that overflows the stack's 1,000,000 slots raises `stack overflow`, and
  the stack may then hold 200 slots more, PUC-Rio's `ERRORSTACKSIZE`, for the handler and the
  `__close` calls; past those, an overflow raises `error in error handling`. The room goes once a
  protected call ends, or the host's call returns, with the stack back within its limit.

## Coroutines

Each coroutine has its own register stack and frame list in the threads arena. `resume` switches
the interpreter to the coroutine's frames, and `yield` switches back, so a yield needs no native
stack of its own. A native function that calls back into Lua, such as `pcall`, `table.sort`'s
comparator, or a `string.gsub` callback, may let the callback yield only where PUC-Rio allows it.
`pcall` and `xpcall` allow it; the others raise `attempt to yield across a C-call boundary`.

A Rust function can suspend the coroutine that called it, as `coroutine.yield` does, and a
coroutine that the host started with `pause_on_limit` pauses between two instructions when a
call's instruction budget runs out, to go on in the next call (ADR-0037: scripts that wait on the
host). A library call that runs out partway still stops with the limit error, and so does the
memory limit. M3.14 built both, as the last bullets below describe.

Built in M2.16, as ADR-0053 decided (coroutines as states the one loop switches between, and plain
calls from native functions). `crates/vm/src/vm/thread.rs` holds threads, `resume`, `yield`, and
`close`, and `crates/vm/src/vm/native.rs` holds `NativeCall`, its requests, and plain calls. M3.13
built the `coroutine` library on them, in `lunite-stdlib`, and added the main thread's object,
the resumes of `coroutine.wrap`'s functions, and `is_yieldable`, as ADR-0065 decided (the main
thread's object, and `wrap`'s resumes). The code settled what the design left open:

- **Threads.** `Heap::create_thread` makes a coroutine of a function, a `Value::Thread` of type
  `thread`, whose stack holds the function. The state holds the running thread's stack, frames,
  open cells, `<close>` variables, protected calls, comparisons of collections, and counts in its
  own fields, so the interpreter runs a coroutine as it runs the main thread. A coroutine's parts
  wait in its object while it is suspended, dead, or resuming another, and the main thread's wait
  in the state while a coroutine runs. `Vm::thread_status` and `NativeCall::thread_status` give
  `suspended`, `running`, `normal`, or `dead`, as `coroutine.status` names them.
- **The main thread's object.** `Vm::main_thread` and `NativeCall::main_thread` return a thread
  value for the main thread, which the state makes the first time one is asked for, under the
  memory limit, with the charge of any thread's object, and holds until it is dropped. Its status
  is `running` while no coroutine runs and `normal` while one does; a resume refuses it as it
  refuses a running or normal coroutine, and closing it raises `cannot close main thread`,
  `Error::CloseMain`, on the main thread, and `cannot close a normal coroutine` inside a coroutine.
  `NativeCall::running_coroutine` gives the running coroutine, or `None` on the main thread.
- **Yieldable threads.** `Vm::is_yieldable` and `NativeCall::is_yieldable` give `false` for the
  main thread; for the running coroutine, whether it counts no calls that can't yield; for a
  normal one, whether it counted none when it resumed another; and `true` for a new, suspended, or
  dead coroutine, as PUC-Rio's `lua_isyieldable` does.
- **Requests.** As a native function ends its call with a protected call (ADR-0051), it ends it
  with `NativeCall::resume`, `NativeCall::yield_values`, or `NativeCall::close_thread`. A resume
  moves the values the native pushed to the coroutine's stack, lets the resumer's frame wait, and
  calls the coroutine's function, or returns them from the yield it waits in, which goes on as the
  yielding native's call would have: a Lua caller's register, a protected call, a metamethod's
  instruction, or the coroutine's end. A yield, a return, or an error that ends the coroutine moves
  the values back, after `true` or `false`, as the resumer's native function's results.
- **Room for a switch.** Since M6.5, a resume, a yield, and the end of a coroutine make all the
  room that they need on the other thread's stack before they change anything. A refusal is then an
  ordinary error of the thread that asked for the switch, and no coroutine is left half switched. A
  coroutine that an error ends always ends, so that its error is handled once. When memory has run
  out, it goes without the frame that the error stopped, which only `debug` would show, and its
  resumer's call raises the refusal.
- **What a resume refuses.** A running or a normal coroutine gives `false` and
  `cannot resume non-suspended coroutine`, a dead one `cannot resume dead coroutine`, a resumer
  with 200 calls nested `C stack overflow`, and values the coroutine's stack or the resumer's can't
  hold `too many arguments to resume` or `too many results to resume`, in PUC-Rio Lua 5.5.1's
  order. A coroutine's count of nested calls starts from its resumer's plus one at each resume, as
  `lua_resume` counts it, and a protected call keeps its count from that start, so a coroutine
  resumed from a different depth goes on counting from the new one.
- **The yield rule.** Each thread counts the calls running in it that can't yield, as PUC-Rio's
  `nny` does: a host's call, a finalizer, a plain call, a message handler, and the `__close` calls
  of an error or a `close`. A yield raises `attempt to yield from outside a coroutine` on the main
  thread, and `attempt to yield across a C-call boundary` while the count is above 0, without a
  position, as an error a C function raises gets none. A metamethod, a tail call, and a `__close`
  on a normal exit yield, and the instruction that called them finishes on the next resume.
- **Upvalues.** An open cell names its thread with the slot, so a closure reads and writes a
  suspended coroutine's locals, and the main thread's while a coroutine runs. A cell open on a
  coroutine holds a counted reference to it ([`memory.md`](memory.md#counting)).
- **Errors.** An error that no protected call in a coroutine catches ends the coroutine, unless a
  loop of the interpreter that a host's call, a finalizer, or a plain call started runs in it, which
  the error leaves first. The coroutine keeps its frames, its open cells, its pending `<close>`
  variables, and a copy of the error's value, with `nil` replaced by `<no error object>`, and its
  resumer gets `false` and the value. An internal error passes through every resume to the host,
  and leaves each coroutine it stopped dead.
- **`close`.** Closing a suspended or dead coroutine switches to it, leaves its frames and
  protected calls, closes the cells of its locals, drops its comparisons, and closes its pending
  `<close>` variables inside a protected call of its own, which can't yield: each `__close` gets
  the error that ended the coroutine, or `nil`, and an error in one replaces the error for the
  rest, as PUC-Rio's `luaD_closeprotected` does. The results are `true`, or `false` and the error,
  and the coroutine is dead with no error kept. Closing the running coroutine closes it the same
  way and ends it, as PUC-Rio Lua 5.5.1's `coroutine.close` does: its resumer gets `true`, or
  `false` and the error, which the coroutine then keeps for a later `close`. Closing a normal
  coroutine raises `cannot close a normal coroutine`. Closing the running coroutine while a loop
  that a host's call, a finalizer, or a plain call started runs in it raises
  `attempt to yield across a C-call boundary`, where PUC-Rio's `longjmp`, C's jump out of nested
  calls, leaves those C frames; a close can't leave Rust frames (ADR-0053).
- **Wrapped resumes.** `NativeCall::resume_wrapped` resumes a coroutine as the function that
  `coroutine.wrap` makes does, PUC-Rio's `auxwrap`: the native function's results are the values
  the coroutine yields or returns, without `true`. A refused resume raises its message. A
  coroutine that an error ended is closed first, as a close of a dead coroutine closes it, and then
  the error, or the last error of its `__close` calls, is raised. A string gets the position of the
  Lua function that called the native function before it, none when the host or another native
  function called it, and none when the error is a memory error, `Error::OutOfMemory`, which the
  coroutine and its close remember, as PUC-Rio raises `LUA_ERRMEM` without one.
- **Plain calls.** `NativeCall::call` runs a function in a loop of the interpreter of its own,
  inside the native's call, with the Lua function that called the native waiting below it, so
  positions inside reach it. It counts as a nested call, and the 201st raises `C stack overflow`.
  Each level takes a part of the thread's stack, so the thread needs 1 MB in a release build and
  4 MB in a debug build (ADR-0110). On x86-64 Linux, 200 levels through any function of the library
  take at most 772 KB and 2,708 KB of it since M6.7. An error that no protected call inside it
  catches leaves its frames on the register stack for the protected call that catches the error once
  the native returns it, which closes their `<close>` variables with the error; a native function
  that drops the error has those frames left without their `__close` calls before it pushes, calls,
  or asks again, or when it returns. A message handler that runs then doesn't see the Lua function
  in which the error was raised among its levels, though it sees those that called it. PUC-Rio Lua
  5.5.1 shows both.
- **The host's resumes.** Built in M3.14, with the choices of ADR-0066 (tasks run only from the
  host, and a pause holds a task's whole chain of coroutines), in `crates/vm/src/vm/task.rs`.
  `Vm::resume_coroutine(thread, arguments, on_limit)` resumes a coroutine as a call from the host,
  with an instruction budget of its own, as `Vm::call` runs a function, and ends with
  `Resumed::Yielded`, `Returned`, or `Failed` and the error that ended the coroutine, or `Paused`.
  It refuses the main thread's object, a running or normal coroutine, a dead one, and arguments the
  coroutine's stack can't take, as `coroutine.resume` does, with the error as `Err`.
  `Vm::close_coroutine` closes one as `coroutine.close` does, and returns the error of the close as
  `Error::Value`, which the caller owns. A native function that yields after a host's resume
  suspends the coroutine as one that yields after `coroutine.resume` does, and the host gets its
  values. An error that ends a coroutine the host resumed gets its hint, as one that ends the host's
  call does, since the host gets it.
- **Pauses.** With `OnLimit::Pause`, the interpreter checks the budget before each instruction, and
  when it is spent, walks from the running coroutine up through the coroutines that resumed it.
  If no call that can't yield runs in any of them until the walk reaches the coroutine the host
  resumed, that coroutine pauses: the running one keeps its frames, the state switches back to the
  main thread, and the host's call returns `Resumed::Paused`. Otherwise, as with `OnLimit::Stop`,
  the limit's error stops the call. A paused coroutine and those it resumed show as `normal`, and
  a script's resume or close of one refuses it. The host's next resume switches straight back to
  the coroutine that ran, drops the values it passes, and goes on from the instruction that
  stopped, under that call's budget. Closing a paused coroutine closes it as a suspended one, and
  leaves each coroutine it resumed that hadn't yielded back dead, without its `__close` calls.
  [Limits](#limits) says what happens when the budget runs out inside an instruction.

## Debug hooks

The VM can call a hook on each new line, each call, each return, and every n instructions, as
`debug.sethook` describes. The debugger ([`dap.md`](dap.md)) uses the same hooks, plus line
breakpoints, which the interpreter checks only in functions that have one. A function with a
breakpoint always runs interpreted.

Built in M3.19 for the `debug` library, with the levels of a stack that `debug.getinfo`,
`debug.getlocal`, `debug.setlocal`, and `debug.traceback` read (ADR-0072: `debug` built on a list of
native calls in progress, hooks run as plain calls, and the host shown as the main thread's last
level). M16.1 builds the breakpoints. The code settled what the design left open:

- Each thread keeps a list of the native functions whose calls are in progress: each one's stack
  slot, its function, what its return does, and the `__call` metamethods its call went through.
  An entry goes in when the call starts and comes out when the call's results are placed. So it
  stays while a protected call, a resume, a yield, or a close that the function asked for runs,
  and, after the function returns an error, until a protected call handles the error or the error
  leaves the loop. A message handler's traceback thus shows `[C]: in global 'error'` above the
  function that called `error`. Each entry takes the charge of
  [`memory.md`](memory.md#charges-and-growth).
- `NativeCall::stack_levels` reads a thread's levels, numbered as PUC-Rio Lua 5.5.1's
  `lua_getstack` numbers them: the frames of its Lua functions and the entries of its native
  functions, in the order of their stack slots from the top down, and at the bottom of the main
  thread a level for the host, a native one with no function. A coroutine has no host's level: a
  suspended one starts with `coroutine.yield`, and one that an error ended keeps the levels it had
  when the error left it. A frame that a finalizer or a hook interrupts waits in the list of
  suspended frames meanwhile, so it is a level below them. Reading the levels counts a work unit
  for each frame and entry it looks at, and makes room for 96 bytes a level first.
- `NativeCall::level_info` gives a level's `Info`, the fields of `debug.getinfo`'s table, and
  `NativeCall::local` and `NativeCall::set_local` its locals. `NativeCall::function_upvalue` and
  `NativeCall::set_function_upvalue` read and change a function's upvalues, and
  `Heap::function_info`, `Heap::function_source`, `Heap::active_lines`, `Heap::parameter_name`,
  `Heap::upvalue_id`, and `Heap::join_upvalues` work on a function apart from any level.
- A level's locals count from 0 (ADR-0024: what Python's operators and 0-based indexes leave
  open): the locals active where it runs, in the order of the debug information, each in its own
  register, then `(temporary)` for each register above the last that holds one, and `(vararg)` for
  extra argument −n. A native function's locals are its arguments and the values it pushed, as
  `(C temporary)`. A level's temporaries end where the level above starts: at that level's
  function, or, for a Lua function that takes extra arguments, at its register 0, past the
  arguments, as PUC-Rio's `luaT_adjustvarargs` moves the function there.
- A level's name is the one an error message would give the function its caller called
  ([Errors](#errors)), worked out from the caller's code in the same way: none for a level a tail
  call made, `metamethod '__gc'` for a finalizer, `hook '?'` for a hook's function, and the event
  for a metamethod, `__contains` and `__bool` among them. A local function that calls itself loads
  its running closure with `LOADSELF`, which names it `upvalue`, from the name the compiler records
  in `DebugInfo::running_name`, as PUC-Rio names the upvalue it reads.
- A hook belongs to a thread, and its function stays in the thread, not in the registry.
  `NativeCall::set_hook` sets the events and the count of the running thread, which a coroutine it
  makes afterward gets without the function, as PUC-Rio's `lua_newthread` copies them, or of
  another thread. A hook runs as a plain call of its function with the event's name, `call`,
  `tail call`, `return`, `line`, or `count`, and the new line for `line`, as PUC-Rio's `hookf`
  calls it. It can't yield, no hook runs while a hook or a finalizer of its thread runs, and the
  201st nested call raises `C stack overflow`. The frame that runs waits in the list of suspended
  frames while the hook runs, so the hook's level 2 is the function the event is for. Since M6.4,
  each call of a hook counts a work unit.
- The call hook runs when a Lua function's frame starts and before a native function runs, the
  return hook before a function's results are placed, and the line and count hooks before each
  instruction, as PUC-Rio's `luaD_hookcall`, `rethook`, and `luaG_traceexec` run them. The line hook
  runs at an instruction on another line than the last one it looked at, or at or before that one,
  as after a jump back, and the instruction after a call counts as on the call's line. The count
  hook counts Lunite's instructions, so a count can differ from PUC-Rio's where Lunite adds
  an instruction, such as `UNASSIGN` for a function-wide local. A call or return hook's level gives
  the values the event passes as `ftransfer`, the number of the first local, from 0, and
  `ntransfer`.
- `Heap::upvalue_id` gives a Lua function's upvalue the object ID of the cell that holds it, and a
  native function's an ID of its own from the same counter, never reused, which the heap keeps
  while the native function lives (ADR-0019: object IDs, never memory addresses).

## The compiled tier

```rust
pub trait Tier {
    fn on_hot(&mut self, vm: &mut Vm, proto: ProtoHandle);
    fn run(&mut self, vm: &mut Vm, frame: FrameId) -> Result<Exit, LuaError>;
}
```

The interpreter calls `on_hot` when a function's call or loop counter passes its threshold, and
calls `run` when a function has compiled code. `Exit` says where the interpreter continues.
[`jit.md`](jit.md) implements it.

## Invariants

1. Every conformance script prints its recorded output.
2. No input, script, or bytecode panics the VM.
3. A proper tail call in a loop runs in constant stack: 10,000,000 tail calls use the stack of one.
4. Every runtime error message that Lua 5.5 shares matches what PUC-Rio Lua 5.5.1 gives for the
   conformance script's reference twin.
5. `#t` returns the border PUC-Rio Lua 5.5.1 returns for the table the reference twin builds, whose
   integer keys are each one higher.
6. A script gives the same output, errors, work units, and collection log with specialization on
   and off.
7. An append in place gives the value a copy would, and only when nothing else holds the value.
8. Working out a hint never changes an error's message or what the script sees.
9. Two live short strings with the same bytes are one object, and the intern table holds exactly
   the live short strings.
10. A seed gives the same string hashes on every target, in every run, and with every Rust release.
11. Two heaps with the same seed that make the same objects and the same tables visit each table's
    keys in the same order.
12. Each probe step past the first, in a table's hash part or in the intern table, counts exactly
    one work unit, for keys crafted to collide as for any others.
13. The text `tostring` gives for every float reads back as the same float, and is the text
    PUC-Rio Lua 5.5.1 gives, apart from a NaN's sign.
14. A list or a tuple indexed outside `-#c` to `#c - 1`, in a read or a store, raises the index
    error, and no index reads or writes past its end.
15. A comparison of collections that an error stops, in a metamethod of its elements or of its own,
    leaves no level, no waiting comparison, and no counted reference behind.
16. A protected call catches every error raised inside it but an internal one, and leaves no frame,
    no protected call, and no counted reference behind, whether it returns or catches an error.
17. Every message in `tests/conformance/errors.lit` matches PUC-Rio Lua 5.5.1's, with its position
    and variable, but for the file's extension (ADR-0092).
18. A coroutine yields across `pcall`, `xpcall`, metamethods, tail calls, and a `__close` on a normal
    exit, and a yield where a call that can't yield runs, or from the main thread, raises PUC-Rio
    Lua 5.5.1's error and suspends no Rust frame.
19. Coroutines that yield, return, fail, and close, and plain calls that fail, leave no counted
    reference behind: the same script run twice ends with the same bytes after a collection.
20. A script that needs `n` instructions and work units runs under an instruction limit of `n` in
    each call from the host, and stops under `n - 1`; a script whose peak is `m` counted bytes runs
    under a memory limit of `m` and stops under `m - 1`.
21. A limit's error passes every protected call, `resume`, and finalizer to the host, and no Lua
    code runs on its way.
22. A load, a resume, or a yield that the memory limit stops leaves the state as it was: no function
    of the chunk stays, and each coroutine is as it was before, or dead.
23. On a thread with a stack of 1 MB in a release build, or 4 MB in a debug build, 200 nested calls
    succeed through each native function of the library, whatever it calls, and one more raises
    `C stack overflow`, which `pcall` catches.
24. A script gives the same output, errors, and loop collections, and takes the same instructions,
    work units, and bytes, whether the quick loop runs its instructions or the general code does.
25. No store or `setmetatable` of a script changes what is marked read-only, whichever way runs it,
    and each of the host's does.

## Tests

- Invariants 1, 4, and 5: the conformance scripts, which print error messages caught with `pcall`
  and lengths of tables with holes. The conformance runner, `crates/lunite/tests/conformance.rs`,
  runs `tests/conformance/length.lit`, `tests/conformance/arithmetic.lit`,
  `tests/conformance/tostring.lit`, and `tests/conformance/errors.lit` with the base library and
  compares what each prints with its twin's recorded output (ADR-0055: every script runs through
  the embedding API). `crates/vm/tests/tables.rs` also builds the tables of `length.lit` through
  the heap's API and compares each `#` with the twin's recorded output, under four seeds. Unit
  tests in
  `crates/vm/src/table.rs` check node layouts, sizes after a rehash, each path of `#`, and the
  float hash against the values PUC-Rio Lua 5.5.1's code gives.
- Invariant 2: the `interpreter` fuzz target, in `fuzz/src/interpreter.rs`, runs generated,
  edited, and mutated programs with the base library under an instruction limit and a memory
  limit, twice in each state, and fails on a panic, a crash, a hang, or an internal error (M3.6).
  Since M3.7 it opens the string library too (ADR-0060), since M3.10 the table library
  (ADR-0062), and since M3.19 the `debug` library, so its programs can set hooks, which the loop
  runs within the call's limits (ADR-0072). Since M3.20 the `chunk` fuzz target, in
  `fuzz/src/chunk.rs`, runs every chunk the reader and the verifier accept in the same state, and
  fails on a panic, a crash, a hang, or a stale handle; the VM refuses a verified chunk that breaks
  a rule about what a register holds with `Error::InvalidCode` (ADR-0073).
  `crates/vm/tests/hostile_code.rs` runs
  prototypes built by hand that break each rule of the verifier that the interpreter meets, and
  checks that each raises `Error::InvalidCode` or reads `nil`.
- Invariant 3: `tests/conformance/tail_calls.lit`, once a task writes it for the conformance
  runner, and a unit test that measures the frame count. Built in M2.9:
  `a_chain_of_tail_calls_suspends_no_frame` in `crates/vm/src/vm.rs` runs a chain of 150 tail
  calls and checks that no frame waits, and
  `ten_million_tail_calls_in_a_loop_use_the_stack_of_one` in `crates/vm/tests/interpreter.rs`
  checks that a loop of 10,000,000 tail calls ends with the bytes of a loop of one.
- Invariant 6: from M17.3 on, the conformance runner will run every script with specialization on
  and off, and compare both outputs and logs.
- Invariant 7: a property test builds strings and lists by `+` with and without other holders and
  compares each result with a copy (M8.1).
- Invariant 8: `tests/conformance/errors.lit` prints each caught message, which stays its recorded
  output, and `crates/lunite/tests/hints.rs` checks that a script that catches an error sees its
  message alone. The same file checks the span of each kind of value at fault and of an error that
  names none, and gives each hint scripts that get it and near misses that get none, with the
  limits of 64 bytes, 1,000 candidates, and 100 tables at and one past each. It checks that each of
  Python's names gets its own hint, before a closer name, and that a script that defines them runs
  them. `edits` and `is_name` have unit tests in `crates/vm/src/vm/hints.rs`, and `Code::kept` in
  `crates/vm/src/vm/names.rs`.
- Invariant 9: `crates/vm/tests/strings.rs` runs generated sequences of creating, copying, and
  releasing strings against a model, and checks that held short strings with the same bytes share
  one handle; unit tests in `crates/vm/src/string.rs` check the intern table's buckets after each
  insertion, removal, and growth, and that a string leaves the table with its last reference.
- Invariant 10: `crates/vm/tests/strings.rs` pins the hashes of five strings under three fixed
  seeds, and checks that two states with the same seed hash generated strings alike; unit tests in
  `crates/vm/src/hash.rs` check the same code run as SipHash-2-4 against the standard library's
  `SipHasher` and the SipHash paper's test vector, and SipHash-1-3 against CPython 3.12's hashes.
- Invariant 11: `crates/vm/tests/tables.rs` builds a table with strings, tables, integers, floats,
  booleans, and, since M2.9, Lua and native functions as keys in two states with one seed, and
  compares the orders `next` gives; another seed gives another order.
- Invariant 13: `every_float_reads_back_from_its_text` in `crates/vm/src/number.rs` reads back the
  text of 20,000 floats spread over every exponent, and `floats_print_as_puc_rio_prints_them`
  compares 26 texts with those PUC-Rio Lua 5.5.1 printed; `tests/conformance/tostring.lit` prints
  277 lines of numbers, compared with its twin's recorded output.
- Metamethods: `tests/conformance/metamethods.lit` prints what each event shared with Lua 5.5
  gives, `__gc` and `__mode` after `collectgarbage()` included, compared with its twin's recorded
  output, and `tests/extensions/metamethods.lit`, `tests/extensions/truth.lit`, and the scripts in
  `tests/extensions/gc/` print their written output for `__contains`, `__bool`, finalizers, and weak
  tables, all run by the conformance runner (ADR-0048). `crates/vm/tests/metamethods.rs`
  checks native metamethods, each error and limit above, `__close` on every exit, and finalizers'
  errors and order, and `crates/vm/tests/metatables.rs` checks the heap's metatables of each type
  and its weak tables.
- The operators: unit tests in `crates/vm/src/number.rs` check each edge case of the operators on
  numbers above, `crates/vm/tests/operators.rs` runs each operator in the interpreter and checks
  each error of the table above, and `tests/extensions/operators.lit` and
  `tests/extensions/truth.lit`, which the conformance runner runs, print their written
  output. `crates/vm/tests/folding.rs` runs 5,000 generated constant expressions twice, folded by
  the compiler and with every operation run by the VM, and compares the values or errors
  (ADR-0045).
- Invariants 14 and 15, and the rest of [Lists, tuples, and sets](#lists-tuples-and-sets):
  `crates/vm/tests/collections.rs` runs scripts that build, index, compare, join, repeat, and loop
  over each kind of collection, with each error of the index, the hash, and the orderings, element
  metamethods that are Lua and native functions, ones that compare collections in turn, and one that
  raises an error, after which two more rounds end with the same bytes. It checks the charges, the
  collection log's names, the weak tables, and the limits of 2^31 values and 200 levels, and runs
  the property test of [`language.md`](language.md#tests)'s invariant 10. Since M3.11 it also checks
  `Heap::list_insert`, `list_pop`, `list_clear`, `list_reverse`, `list_take` with `list_restore`,
  `set_remove`, `set_clear`, `set_is_subset`, and `set_operation`: their results, their errors on a
  stale handle or a member that can't be one, and the bytes the heap counts after each.
  `tests/extensions/collections.lit`, which the conformance runner runs with the `list`, `tuple`,
  and `set` libraries, prints its written output, and `crates/vm/tests/hostile_code.rs` runs
  `APPEND` and `TUPLE` of values that aren't lists, and `TUPLE` of a list another register holds.
- Invariants 16 and 17, and the rest of [Errors](#errors): `tests/conformance/errors.lit` prints
  each message `pcall` and `xpcall` catch, `error`'s values and levels, handlers, `__close` on an
  error, and protected calls of 900,000 arguments, which the conformance runner compares with its
  twin's recorded output (ADR-0051, ADR-0069). `crates/vm/tests/errors.rs` checks each error's
  kind, position, and variable, the names of Lunite's own errors and of each metamethod, errors
  from native functions, `position` at each kind of frame, protected calls the host makes, internal
  errors passing through, the limits of 200 nested protected calls and 220 for handlers, the 200
  slots of a full stack, 20,001 `__close` calls on a 256 KiB stack, two rounds of protected calls
  ending with the same bytes, and protected calls of a native's own arguments: each place the
  handler may be, values pushed after the arguments, a handler released when the request is
  replaced or cancelled, and as many arguments as fill the stack, with an overflow inside the call
  caught by it. Unit tests in
  `crates/vm/src/error.rs` check chunk names and each message's form.
- Tracebacks, since M5.4: `crates/vm/tests/tracebacks.rs` checks which errors have frames and which
  have none, what native functions that pass on, replace, or drop an error leave of them, the frames
  of a coroutine the host resumes and of a function without debug information, and a name cut at 200
  bytes. `crates/lunite/tests/tracebacks.rs` compares the frames with what `debug.traceback` gives
  at the same point, for 19 scripts and at 22 levels and past them, as
  [`lunite.md`](lunite.md#tests) lists.
- Invariants 18 and 19, and the rest of [Coroutines](#coroutines): `crates/vm/tests/coroutines.rs`
  runs scripts with test-written `create`, `resume`, `yield`, `status`, `close`, and a `sort` whose
  comparator runs in plain calls (ADR-0053). They check the values passed both ways, each status,
  yields across `pcall`, `xpcall`, metamethods, tail calls, and a normal `__close`, PUC-Rio's error
  for a yield inside `sort`, a finalizer, a message handler, or the `__close` of an error, and from
  the main thread, a coroutine an error ends and its `close`, closing a suspended, a fresh, a dead,
  and a running coroutine, each refusal of a resume, 200 nested resumes, upvalues read and written
  across threads, a coroutine a collection frees, weak tables of threads, an internal error passing
  through to the host, plain calls nested 200 deep, positions inside a plain call, and the
  `<close>` variables of a failed plain call, with two rounds of each kind ending with the same
  bytes. Since M3.13 they check the main thread's object, its status, its charge, and its memory
  limit, the refusals of a resume and a close of it, `is_yieldable` for each kind of thread, and
  wrapped resumes, with their values, the close of a coroutine an error ended, and the positions
  they add or don't (ADR-0065). Since M3.14 they check the host's resumes and closes: each end of
  a resume, each refusal, an internal error, a pause and the statuses scripts see while a
  coroutine waits in one, the close of a paused coroutine and of the coroutines it resumed, and a
  coroutine the host resumed that closes itself. `crates/lunite/tests/tasks.rs` checks them
  through tasks. `crates/stdlib/tests/coroutine.rs` checks the memory errors of wrapped resumes,
  and `tests/conformance/coroutine.lit` the library against PUC-Rio's output.
- What the standard library gets (ADR-0054): `crates/vm/tests/library.rs` runs sources through
  `Vm::load_text` with test-written native functions. It checks object IDs, their order and their 32
  bytes, freed with their objects whether the last reference goes or the loop collector frees them;
  the text of each kind of value, `__name`, and `__tostring` that returns a string, a number, or
  another value, in `JOIN`, `REPR`, and `NativeCall::tostring`; since M3.11 the text of collections,
  nested, holding themselves, holding values whose `__tostring` changes them, and nested past 200
  levels, with the work units and the room it takes; `load_text`'s chunk names, `_ENV`, and each
  kind of error; the registry; the sinks; the names `NativeCall::called_as` gives for a call, a tail
  call, a method, a field, a generic `for`'s iterator, and a metamethod; `NativeCall::index` through
  `__index` tables and functions, with its errors; `NativeCall::truth` with `__bool`; and
  `NativeCall::error_value`. Since M3.10 it also checks `NativeCall::set_index` through `__newindex`
  tables, functions, and lists, with its errors; `NativeCall::length` of each type, through `__len`,
  and the room the name `__len` takes the first time; `NativeCall::less_than` and
  `NativeCall::equal` on numbers, strings, collections, and tables with metamethods, inside
  comparisons of lists too, and a comparison that an error stops, which leaves no level behind; and
  `NativeCall::can_push`. A unit test in `crates/vm/src/hash.rs` checks that the pivot bits are
  SplitMix64's outputs after the third. Since M3.12, unit tests in `crates/vm/src/hash.rs` and
  `crates/vm/src/heap.rs` check that `Heap::make_seed`'s key is the one SplitMix64 makes from the
  seed's complement, not the hash key, and that each seed is SipHash-1-3 of the count before it. Unit tests in `crates/vm/src/arena.rs` check the flag of an
  object ID beside the collector's field, and those in `crates/vm/src/number.rs` check
  `Value::from_number_text` on each form of numeral. Since M3.7, `crates/vm/tests/natives.rs` checks
  a native function's values: kept between calls, counted at 16 bytes each, released when the
  function is freed or a value is set again, followed by the loop collector, refused when stale, and
  stopped at the memory limit; and `Heap::spend`, `Heap::spend_units`, `Heap::work_left`, and
  `Heap::make_room` at their limits (ADR-0060). Since M3.15, `crates/vm/tests/clock.rs` checks that
  a state starts with no clock, that a native function reads the clock `Vm::set_clock` gave each
  time it asks, and that `Vm::set_clock` replaces the clock or takes it away; and unit tests in
  `crates/vm/src/clock.rs` check `SystemClock`'s whole seconds on both sides of the epoch, its time
  against the system's, and its processor time against the time since it was made.
- `Vm::load_text_with`, since M3.24: the example in its docs checks that a name a chunk compiled
  with `TopLevel::Globals` assigns is a global the next chunk reads, and
  `crates/lunite/tests/api.rs` checks it through `Chunk::top_level`.
- Formatting, since M3.8: `crates/vm/tests/library.rs` also checks `FORMAT` and
  `NativeCall::format`: `__format` with its spec, empty for `{t:}`, and `tostring`'s text for a
  field and a `format` with no spec; each error with its position and variable; the order in
  which an f-string writes its fields, their side effects, and their IDs; the IDs of strings,
  lists, tuples, and sets, freed on both paths; and the work units and the memory a field counts
  before it writes, so that even a text longer than any memory stops at a limit (M6.5).
  `crates/vm/tests/hostile_code.rs` checks that a `FORMAT` whose spec register holds no string is
  invalid code. Unit tests in `crates/vm/src/format.rs` check each rule of the mini-language and
  each of its errors with the results CPython 3.12 gives, and those in `crates/vm/src/float.rs`
  check each notation of `format_float`, the choice between fixed and scientific notation, every
  digit of the subnormal numbers, and precisions past the exact digits.
- Precompiled chunks, since M3.20: `crates/vm/tests/chunks.rs` dumps functions and loads them
  back with `Vm::load_binary`, and checks that they run as before, with fresh upvalues and the
  `_ENV` given; that a full chunk keeps the chunk's name and lines in errors, and a stripped one
  gives `?:-1:`; that every kind of constant survives and type hints don't; each refusal's message
  for each form of name; a verifier refusal; the source length; the memory limit for loading and
  for dumping; the switch; that a chunk's prototypes share one name; and that the name's bytes count
  once, for loading and for dumping, until the last function that has the name is freed.
- The owner of a function, since M4.4: `crates/vm/tests/owners.rs` checks that every function in a
  chunk has the chunk's owner, wherever it is called from; that only a live Lua function takes one;
  whose owner a native function sees through other native functions, after a call that failed, and
  in a coroutine that holds no Lua function; and that a chunk of source text and a precompiled one
  get the owner of the code that loads them, whatever owner the function dumped had.
- Invariant 12: `crates/vm/tests/tables.rs` and `crates/vm/tests/strings.rs` craft strings whose
  hashes collide under a known seed and check the exact units each store, lookup, and interning
  counts, and those of keys that don't collide; unit tests in `crates/vm/src/table.rs` and
  `crates/vm/src/string.rs` check the units of each kind of probe.
- [The work units](#limits) of every other operation, since M6.4:
  `crates/lunite/tests/work_units.rs` runs each on large data under a small limit, as
  [`sandbox.md`](sandbox.md#tests) describes for its invariant 11. Unit tests check the rates, in
  `crates/vm/src/work.rs`, and the units of each search through a function's code and locals, in
  `crates/vm/src/vm/names.rs`. `crates/vm/tests/collections.rs` checks that a comparison stops at
  the limit between two elements, and a set operation between two lookups, that a tuple as a key
  costs no more than its parts however often it holds them, and the unit of each tuple inside a key.
  `crates/lunite/tests/tasks.rs` checks a comparison that pauses, the operations that get one whole
  budget, and how far a slice can pass its budget.
- Invariants 20 and 21: `crates/lunite/tests/hostile_sandbox.rs` finds the least limit of each
  kind that a script runs within, by bisection, in a plain call and inside `pcall`, `xpcall`, and a
  metamethod that the host calls, so the only Lua code is the script's, and checks the error one
  unit below it. It also stops endless loops, recursion, and growth in each of them, with `print`
  as a message handler and a `__close` that would show they ran, and keys crafted to collide.
  `crates/vm/tests/coroutines.rs` does the same inside a coroutine that the host resumes, and
  checks that a coroutine a limit stops is dead. Unit tests in `crates/vm/src/table.rs` check that
  a resize past the memory limit leaves the table as it was.
- Invariant 22, since M6.5: `crates/vm/tests/chunks.rs` loads a chunk of five functions with a long
  constant each under every memory limit in steps of 8 bytes, and compares the bytes of the heap
  before and after each load that fails. `crates/vm/tests/coroutines.rs` runs resumes, yields,
  returns, errors, and closes under every such limit, checks the status of each coroutine
  afterward, and resumes one again whose first resume the limit stopped. It also checks that a
  coroutine whose error finds no room on the resumer's stack is dead.
  `crates/lunite/tests/memory_limits.rs` checks the bytes of the state after every operator and
  library function under many limits ([`sandbox.md`](sandbox.md#tests)).
- Invariant 23, since M6.6: `crates/lunite/tests/nested_calls.rs` runs the test kit's 66 scripts,
  one for each function that calls a script and each thing that it may call, each on a thread of its
  own with exactly that stack ([`../04-quality.md`](../04-quality.md#lunite-testkit)). The web
  harness runs them in a browser. The older tests of plain calls nested to the limit run on the same
  stack: a test-written native function's in `crates/vm/tests/coroutines.rs`, a hook's in
  `crates/stdlib/tests/debug.rs`, and those of modules that require each other, in
  `crates/stdlib/tests/package.rs`, `crates/lunite/tests/modules.rs`, and
  `crates/lunite/tests/packages.rs`.
- Invariant 24, and the rest of [The quick loop](#the-quick-loop), since M6.7. These tests run each
  program twice: in the quick loop, and with a hook that never gets its turn, so that the general
  code runs every instruction. The two runs must end alike, and with the same instructions, work
  units, bytes, and loop collections:
  - `crates/stdlib/tests/quick_loop.rs` runs 36 scripts, every conformance and extension script but
    the two that set hooks themselves.
  - A property test in `crates/vm/src/vm/quick.rs` runs 600 generated programs of bytecode, some of
    which break the compiler's rules. Each runs under a memory limit and an instruction limit, and
    some as a task that pauses. The test compares the whole state at each pause and at the end: each
    object, each count, and the list of candidates for the loop collector.
  - Two tests beside it run scripts written for what a generated program seldom does, such as
    dropping the last reference to an object with a finalizer. One of them runs each script under
    every instruction limit up to the one that it needs, as a call and as a task, and under memory
    limits 16 bytes apart.

  Each step that the quick loop takes on the heap has a property test of its own, which compares it
  with what the general code does: in `crates/vm/src/quick_paths.rs`, `table.rs`, `stack.rs`,
  `arena.rs`, and `string.rs`. `crates/vm/tests/hostile_code.rs` runs each prototype that breaks a
  rule twice, and `crates/vm/tests/stale_values.rs` checks each instruction that copies or drops a
  value whose object is gone, which only a bug of the host leaves behind.
- Invariant 25, and the rest of [Read-only tables](#read-only-tables), since M6.9: unit tests in
  `crates/vm/src/read_only.rs`. A property test there makes random stores in one table, as a script
  and as the host, while the host marks entries and then the whole table, and compares each result
  and the table with a model. A script's stores try the quick loop's way first. The other tests
  check the names in the errors, the metatables that a script may set, a table that is marked again,
  one that is freed, and an entry that a collection deletes from a table with weak values.
  `crates/vm/src/quick_paths.rs` checks each quick store on both kinds of read-only table, the
  generated programs of invariant 24 write to one of each, and `crates/vm/tests/hostile_code.rs`
  aims a `SETLIST` at one. The tests of the library and of the sandbox run scripts
  ([`stdlib.md`](stdlib.md#tests), invariant 10; [`sandbox.md`](sandbox.md#tests), invariant 15).
- [Debug hooks](#debug-hooks), since M3.19: `tests/conformance/debug.lit` prints the levels,
  names, locals, upvalues, and hook events of the running thread and of coroutines against
  PUC-Rio's output, and `tests/extensions/debug.lit` where they differ on purpose, as
  [`stdlib.md`](stdlib.md#tests) lists. `crates/vm/tests/debug.rs` checks what no script reaches:
  the host's level below a native function the host calls, a freed thread's levels and hook, a
  freed value set as a hook or a local, a native function's arguments as its locals, an upvalue
  with no name in the debug information, the largest level that a `usize` can name, and the heap's
  functions given values that aren't live functions. `crates/stdlib/tests/debug.rs` checks a hook
  201 plain calls deep, errors in count and line hooks, that reading levels and running hooks stop
  at every limit below the ones they need, and the levels that a message handler sees when plain
  calls nest.
