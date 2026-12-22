# Subsystem: `lunite-lint`

`lunite-lint` is Lunite's linter: rules that find likely bugs, slow code, and code that keeps
memory alive by accident, in Lunite code. Each rule has an `L` code, a default
severity, and a test, and reads the shared model of [`analysis.md`](analysis.md) and the types of
[`types.md`](types.md). Users turn rules off or change their severity in the `[lints]` table of
`Lunite.toml`, or suppress one line with a comment
([`diagnostics.md`](diagnostics.md)). It lands in M7.1–M7.3 and M7.8.

## Why a linter separate from the type checker

A type error means a program is wrong for every input. A lint finding means it is probably wrong,
or slower than it needs to be, and a project may reasonably disagree. Keeping lints separate lets
each project choose its rules without weakening the type checker, and lets rules use the types
when they exist and still work when they don't.

## Rules

Each rule's code is assigned when its task adds it to the registry in
[`diagnostics.md`](diagnostics.md#registry). The first set:

| Group | Rules |
| :- | :- |
| Correctness | Unused local, parameter, or loop variable; assignment that is never read; shadowing a local in the same function; unreachable code; read of an undeclared global in non-strict code; duplicate key in a table constructor; wrong argument count at a call to a known local function; comparison of a value with itself; an unused suppression comment |
| Porting | Habits from Lua that Lunite's operators and indexes turn into bugs (ADR-0023: Python's operators and 0-based indexes): `^` with a literal `2` or `3` on its right, which Lua code meant as a power and Lunite computes as XOR; a numeric `for` that starts at 1 and indexes a table with its control variable, which skips the element at 0; `#t + 1` used as a position to append at, one past the end; an assignment in a nested function to a name an enclosing function owns, which makes a new local where Lua code meant the outer one, with `nonlocal` as the fix; and `v or default` where the types say `v` is a number or a string, which Lua code meant as a `nil` test and which now also replaces 0 and `""` (ADR-0025: locals by default and Python's truth) |
| Memory | `Class.__index = Class` and other tables stored in themselves; parent and child tables that refer to each other; a coroutine stored where its own function can reach it; local functions that call each other, which form a loop. Only the loop collector frees these, later than counting would (ADR-0018) |
| Performance | String concatenation in a loop, where `table.concat` is linear; `table.insert(t, #t, v)`, where `t[#t] = v` is faster; a closure created in a hot loop that captures nothing that changes; a global read in a loop that could be a local |
| Style | Mixed LuaCATS and inline annotations for one name; an annotation that repeats the inferred type |

The memory rules find only the patterns they can see in one project. A loop built at run time from
data stays invisible to them; the loop collector frees those too
([`memory.md`](memory.md#the-loop-collector)).

### Library positions

M7.8 will add these rules to the porting group. Each finds a call or an index that is right in Lua
and runs without an error in Lunite, but means something else, because positions count from 0 and
ranges stop before their end (ADR-0023). Each row is a rule with a code of its own, which M7.8
assigns, and is a warning that `[lints]` can turn off. The last row is a habit from Python, whose
names read as `nil` without an error too.

| What the code assumes | What the rule finds | What Lunite does |
| :- | :- | :- |
| The first position is 1 | `s:sub(1, j)`, `s:byte(1)`, `s:find(p, 1)`, `table.remove(t, 1)`, `table.concat(t, sep, 1)`, `table.unpack(t, 1)`, and `select(1, ...)` | Skips the byte, element, or argument at 0 |
| The first position is 1 | `table.insert(t, 1, v)` | Puts `v` second, not first |
| A range holds its end | `s:sub(i, i)` | Gives the empty string |
| A range holds its end | `math.random(1, n)` | Never gives `n` |
| `#t` is the last position | A read of `t[#t]`, and `table.remove(t, #t)` | Reads `nil`, and removes nothing |
| `#t` is the last position | `for i = #t, 1, -1 do` | Starts one past the end, and stops before 1 |
| A position is always true | `if s:find(p) then` | Takes a match at 0 as false, because 0 is false (ADR-0025) |
| Python's names exist | A read of an undeclared `True`, `False`, or `None` | Reads `nil` |

- **No fix is offered.** `s:sub(1, 3)` may mean bytes 1 and 2, so the edit could break correct code.
  Each finding has a note that shows the Lunite spelling, such as `s:sub(0, 3)`, `t[#t - 1]`, or
  `s:find(p) is not nil`.
- **The calls are recognized by name**: a function of the standard library read through its global,
  such as `table.insert`, or a method call such as `s:sub(1, 3)`. A method call on a value that the
  types say isn't a string isn't reported, and one on a value of unknown type is.
- **An assignment to `t[#t]` isn't reported**, because it appends.
- **Python's names** get the hint the VM gives (M15.2), so the linter, strict mode, and a runtime
  error say the same thing (ADR-0083: Python's names get a hint of their own).

## Configuration

```lua
return {
  rules = {
    L0001 = "off",      -- or "warning", or "error"
  },
}
```

## Invariants

1. Every rule has a test that triggers it and a near miss that doesn't.
2. A fix a rule offers, applied, removes that finding and changes no other behavior: the fixed file
   compiles to the same bytecode, apart from the fixed construct.
3. The linter never panics, on any file.

## Tests

- Invariant 1: one test file per rule in `crates/lint/tests/`.
- Invariant 2: a property test applies every offered fix to generated programs and compares the
  bytecode before and after.
- Invariant 3: the `lint` fuzz target.
