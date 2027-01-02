# Subsystem: `language`

Lunite's language derives from Lua 5.5. It keeps Lua's statements, values, tables, metatables,
closures, coroutines, and standard library, and takes these from Python instead: its operators, its
indexes that start at 0, and its ranges that stop before their end (ADR-0023: a language of its
own, with Python's operators and 0-based indexes); and f-strings, locals by default, lists, tuples,
and sets, and Python's rule for which values are false (ADR-0025: four more of Python's features).
It also adds compound assignment, optional type annotations, and classes, and it is strict only:
every chunk gets arity enforcement and undeclared-variable errors (ADR-0086). This spec defines what
differs from Lua 5.5; the [Lua 5.5 Reference Manual](https://www.lua.org/manual/5.5/) defines
everything else. The parser landed in M1. Compound assignment and classes land in M7, and types and
the strict checks in M8. ADR-0006 (types), ADR-0007 (classes, replaced in part by ADR-0094),
ADR-0024 (the details Python's operators and 0-based indexes leave open), ADR-0026 (the details of
ADR-0025's features), and ADR-0086 (strict only) shaped it.

ADR-0094 replaces the syntax that this spec describes with a denser one, and [`dense.md`](dense.md)
holds its grammar. ADR-0106 keeps that choice after a test in which every model cost less in Python.
M7.1 to M7.4 build the new syntax, and M7.5 moves it into this spec. Until then, this spec
describes what Lunite runs.

[One page](../../crates/cli/pages/primer.md), which `lunite primer` prints, shows the differences
that a reader who knows Lua or Python meets first, with the exact output or error of each example.

## Why a language of its own

The owner chose Python's operators and indexes that start at 0, for simplicity. No superset of
Lua 5.5 can have them: Lua already gives `^`, `..`, `~=`, and `~` meanings of their own, and a Lua
script that reads `t[1]` expects a list's first element. A mode that each chunk turns on would keep
old scripts running, but every table passed between the two modes would need its integer keys
shifted. So Lunite gives up running Lua 5.5 scripts unchanged.

It keeps everything else from Lua 5.5, so porting a script changes its expressions and its index
arithmetic, not its structure. That also keeps PUC-Rio Lua 5.5.1 as the reference for the shared
part: each conformance script has a Lua 5.5 twin that PUC-Rio runs to record the expected output
([`04-quality.md`](../04-quality.md#conformance-scripts)). The cost is that existing Lua code and
Lua tools, such as lua-language-server and StyLua, don't work on Lunite files without changes.

## Files (ADR-0092)

A file of Lunite source, whether a script or a module, has a name that ends in `.lit`. A `.lua` file
holds Lua, another language, so Lunite looks for none by itself (ADR-0092: Lunite's files end in
`.lit`).

The extension matters only where Lunite finds a file without being given its name:

- `require` finds loose modules through `package.path`, which is `./?.lit;./?/init.lit` by default
  ([`stdlib.md`](stdlib.md#libraries)). A script or a host may set any path, `./?.lua` included.
- A script crate's modules are the `.lit` files under its `src/`
  ([`package.md`](package.md#script-crates-and-modules)).
- `lunite test` runs the `.lit` files directly in `tests/` when the command line names none, and the
  commands that check code (M12 to M14) will look for `.lit` files the same way.

A file that a command line or a script names is read whatever its extension, as `lunite run old.lua`
and `dofile("rules.txt")` do, and its content decides what it means.

The name of a file that holds a precompiled chunk, such as one that a script writes with
`string.dump`, ends in `.litc`. That is a convention for people: a chunk's first byte tells it from
source text, whatever its file is called.

## The Lua 5.5 baseline

Lunite implements all of Lua 5.5 that this spec doesn't change, including what is new since 5.4:

- `global` declarations, in every form: `global x`, `global x <const> = 1`, `global function f`,
  `global *`, and `global <const> *`, with the scoping rules that [Scoping](#scoping-adr-0025)
  gives in place of §2.2 and §3.3.7 of the manual;
- read-only control variables in numeric and generic `for` loops;
- named varargs, such as `function f(...args)`, where `args` is a read-only local holding the
  vararg table;
- a limit of 15 objects in a chain of `__call` metamethods;
- an error object of `nil` replaced by a string message;
- floats printed with enough digits to read back the same value;
- `table.create`, the `lax` argument to `utf8.codes`, `utf8.codepoint`, and `utf8.len`, and the end
  position that `utf8.offset` also returns.

Unlike a Lua 5.5 script, no Lunite script changes the standard library (ADR-0098: a read-only
standard library). A write such as `string.upper = f`, `getmetatable("").__index = {}`, or
`_G.print = nil` raises an error, so a library function does the same in every part of a program. A
script can still give a local the name of a library function.
[`stdlib.md`](stdlib.md#a-library-that-no-script-changes-adr-0098) says what is read-only.

## Tokens and keywords

| Token | Meaning |
| :- | :- |
| `**` | Power |
| `!=` | Not equal |
| `^` | Bitwise XOR, which is power in Lua |
| `+=` `-=` `*=` `/=` `//=` `%=` `**=` `&=` `\|=` `^=` `<<=` `>>=` | Compound assignment |
| `f"..."` `f'...'` `f[[...]]` | Formatted string literal (f-string) |
| `[` ... `]` | List literal, where an expression starts |
| `?` | Optional parameter or type |
| `->` | Return type in a function type |

- Lua's `..`, `~=`, and binary `~` aren't operators. After an operand, the parser reports each
  with a message that names its replacement, `+`, `!=`, or `^`, as
  [Operators](#operators-adr-0023) records. `...` stays the vararg token, and unary `~` stays
  bitwise NOT.
- The reserved words are Lua 5.5's 23 and `is` (ADR-0024). `in`, `not`, `if`, and `else`
  are already reserved in Lua.
- `global` is reserved, as §3.1 of the manual lists it. PUC-Rio Lua 5.5.1's default build sets
  `LUA_COMPAT_GLOBAL` to 1 in `luaconf.h`, which keeps `global` a name except at the start of a
  declaration, so `local global = 1` runs there but is a syntax error in Lunite. Conformance
  scripts and their twins don't use `global` as a name.
- A comment wins over every new token: `--` always starts a comment, so `x -=- 1` is `x` followed
  by `-=`, then `-` and `1`, while `x--=1` is `x` followed by a comment.
- The lexer takes the longest token it can: `**=` before `**`, and `**` before `*`.
- `nonlocal` stays an ordinary name too, a keyword only at the start of a statement and followed
  by a name (ADR-0026).
- `class`, `extends`, `type`, and `super` stay ordinary names. `class` is a keyword only at the
  start of a statement, or right after `local` or `global`, and followed by a name; `type` only at
  the start of a statement and followed by a name; and `extends` only after the name in a class
  declaration. `local class Point` declares a class, while `local class = 1` still declares a local
  named `class`. `super` is a keyword only inside a class method, followed by `.` or `:`. A function
  named `class` or `type` keeps working: `class "Point"` is still a call, and so is `type(x)`.

## Operators (ADR-0023)

| Operation | Lua 5.5 | Lunite |
| :- | :- | :- |
| Power | `a ^ b` | `a ** b` |
| Not equal | `a ~= b` | `a != b` |
| Bitwise XOR | `a ~ b` | `a ^ b` |
| Join two strings | `a .. b` | `a + b` |
| Membership | none | `k in t`, `k not in t` |
| Identity | `rawequal(a, b)` | `a is b`, `a is not b` |
| Conditional | `c and x or y`, which gives `y` when `x` is `false` or `nil` | `x if c else y` |
| Unary plus | none | `+a` |

`-`, `*`, `/`, `//`, `%`, `&`, `|`, `<<`, `>>`, unary `-`, `~`, and `#`, `==`, `<`, `<=`, `>`, `>=`,
`and`, `or`, and `not` keep their spellings. Their meanings follow Python where the two languages
differ, as the list below says.

After an operand, each of Lua's operators that Lunite replaced stops the parse with a message
that names the operator to write instead. The message names its token, so it has no `near`:

| Lua's operator | Message |
| :- | :- |
| `..` | `'..' is not an operator: use '+' to join strings` |
| `~=` | `'~=' is not an operator: use '!=' to test inequality` |
| `~` after an operand | `'~' is not a binary operator: use '^' for bitwise XOR` |

So `x = a .. b` gives `input:1: '..' is not an operator: use '+' to join strings`, on the line
where the `..` ends. Where no operand comes before it, each is an unexpected symbol, as in Lua:
`x = .. b` gives `unexpected symbol near '..'`. A statement that starts with an expression must
be a call or an assignment, as in Lua, so the statement `a .. b` gives PUC-Rio's
`syntax error near '..'`, as `a + b` does.

### Precedence

From the loosest binding to the tightest, as in Python:

| Level | Operators | Grouping |
| :- | :- | :- |
| 1 | `x if c else y` | Right to left |
| 2 | `or` | Left to right |
| 3 | `and` | Left to right |
| 4 | unary `not` | |
| 5 | `in`, `not in`, `is`, `is not`, `<`, `<=`, `>`, `>=`, `!=`, `==` | Chained |
| 6 | `\|` | Left to right |
| 7 | `^` | Left to right |
| 8 | `&` | Left to right |
| 9 | `<<`, `>>` | Left to right |
| 10 | `+`, `-` | Left to right |
| 11 | `*`, `/`, `//`, `%` | Left to right |
| 12 | unary `-`, `+`, `~`, `#` | |
| 13 | `**` | Right to left |

- `**` binds more tightly than a unary operator on its left, and less tightly than one on its
  right: `-x ** 2` is `-(x ** 2)`, and `2 ** -1` is 0.5. Lua's `^` groups the same way.
- `not` binds more loosely than a comparison: `not a == b` is `not (a == b)`, where Lua reads
  `(not a) == b`.
- Joining strings has the precedence of `+`, where Lua's `..` bound more loosely than `+`. Lua's
  `"total: " .. a + b` adds first; Lunite writes `"total: " + tostring(a + b)`.
- `not` may start only an operand of `and`, `or`, or another `not`, as `notexp` below says, so
  `a == not b`, `a + not b`, and `-not a` give `unexpected symbol near 'not'`, as they would in
  Python, where Lua reads them. Write `a == (not b)`.
- Only a prefix expression, a name or a parenthesized expression, takes a field, an index, or a
  call, as in Lua, where `"abc":upper()` must be written `("abc"):upper()`. A list or a tuple
  literal isn't one, so `x = (1, 2)[0]` assigns the tuple and gives
  `unexpected symbol near '['`. Write `((1, 2))[0]`.

```text
exp        ::= orexp ['if' orexp 'else' exp]
orexp      ::= andexp {'or' andexp}
andexp     ::= notexp {'and' notexp}
notexp     ::= 'not' notexp | comparison
comparison ::= bitor {compop bitor}
compop     ::= '<' | '<=' | '>' | '>=' | '==' | '!=' | 'in' | 'not' 'in' | 'is' | 'is' 'not'
bitor      ::= bitxor {'|' bitxor}
bitxor     ::= bitand {'^' bitand}
bitand     ::= shift {'&' shift}
shift      ::= sum {('<<' | '>>') sum}
sum        ::= term {('+' | '-') term}
term       ::= unary {('*' | '/' | '//' | '%') unary}
unary      ::= ('-' | '+' | '~' | '#') unary | power
power      ::= simpleexp ['**' unary]
simpleexp  ::= 'nil' | 'false' | 'true' | Numeral | LiteralString | FString | '...' | functiondef
             | prefixexp | tableconstructor | listcons | tuplecons
listcons   ::= '[' [exp {',' exp} [',']] ']'
tuplecons  ::= '(' ')' | '(' exp ',' [exp {',' exp} [',']] ')'
```

These rules replace the `exp` rule of §9 of the manual. `prefixexp`, `functiondef`, and
`tableconstructor` keep their Lua 5.5 definitions, so `(x)` stays a parenthesized expression, and
only a comma makes a tuple. [Formatted string literals](#formatted-string-literals-adr-0025)
defines `FString`.

### Meanings

- **`+`** adds two numbers and joins two strings into a new string. For any other pair it calls
  `__add` from the first operand that has one, so `"x" + t` works when `t` has `__add`. A string
  and a number raise an error: nothing converts between them, so `"10" + 1` is an error, and code
  writes `tonumber("10") + 1` or `"n = " + tostring(n)`.
- **`-`, `*`, `/`, `//`, and `%`** take numbers, or call their metamethods. A string operand raises
  an error. `/` always gives a float; `//` and `%` round toward minus infinity, as in Lua and
  Python.
- **`**`** gives an integer when both operands are integers and the exponent is not negative,
  wrapping around on overflow as `*` does: `2 ** 10` is 1024. Any other pair gives a float, so
  `2 ** -1` is 0.5 and `2.0 ** 2` is 4.0. No pair of numbers raises an error: a float `**` keeps
  the result of IEEE 754, so `0 ** -1` and `10.0 ** 400` are both `inf`, as in Lua 5.5 (ADR-0047:
  `**` keeps the results of IEEE 754). Its metamethod is `__pow`.
- **Division by zero** raises an error, with `/`, `//`, or `%`, for integers and floats alike:
  `1 / 0` and `1.0 % 0.0` both do. Other float operations keep the results of IEEE 754, the
  floating-point standard, so `math.huge - math.huge` is `nan`.
- **`&`, `|`, `^`, `~`, `<<`, and `>>`** take integers, or call `__band`, `__bor`, `__bxor`,
  `__bnot`, `__shl`, and `__shr`. A float raises an error, even one with an integer value such as
  `3.0` (ADR-0024). `>>` keeps the sign, so `-8 >> 1` is -4. A shift count of 64 or more
  gives 0, or -1 for `>>` of a negative number, and a negative count raises an error.
- **`==`, `<`, `<=`, `>`, and `>=`** work as in Lua 5.5, with `__eq`, `__lt`, and `__le`, and
  always give a boolean. `a != b` is `not (a == b)`. Comparing a number with a string raises an
  error with `<`, `<=`, `>`, and `>=`, and gives `false` with `==`, as in both Lua and Python.
- **Chained comparisons:** `a op1 b op2 c` means `a op1 b and b op2 c`, except that `b` is
  evaluated once. Any number of comparisons chain the same way, and the chain stops at the first
  that is false.
- **`k in v`** calls `v`'s `__contains` metamethod with `v` and `k` when it has one (ADR-0024),
  and converts the result to a boolean. Otherwise, for a table `v`, it is true when `rawget(v, k)` isn't
  `nil`; for strings `k` and `v`, when `k` occurs in `v` as plain text, not as a pattern. Any other
  pair raises an error. On a table it tests keys, as Python's `in` does for a dictionary, so
  `3 in {1, 2, 3}` is false: that table's keys are 0, 1, and 2. On a list or a tuple it tests
  values, so `3 in [1, 2, 3]` is true, and on a set its members. `k not in v` is `not (k in v)`.
- **`a is b`** is `rawequal(a, b)`: true for the same table, function, thread, or userdata, and for
  equal strings, numbers, booleans, or `nil`, without calling `__eq`. `a is not b` is
  `not (a is b)`.
- **`x if c else y`** evaluates `c`, then exactly one of `x` and `y`: `x` when `c` is true, as
  [Truth](#truth-adr-0025) defines it, and `y` otherwise.
- **Unary `+`** returns a number unchanged and raises an error for any other value. It has no
  metamethod (ADR-0024).
- **`#`** gives a string's length in bytes or a collection's length, calls `__len`, or gives a
  table's border, as [Indexes and ranges](#indexes-and-ranges-adr-0023) defines it.
- **Lists, tuples, and sets** take `==`, the orderings, `+`, `*`, and the set operators, as
  [Lists, tuples, and sets](#lists-tuples-and-sets-adr-0025) says.
- **`__concat`** is no longer a metamethod, because `..` is gone. `__contains`, `__bool`, and
  `__format` are new.

[`vm.md`](vm.md#operators) records each operator's edge cases and error messages (ADR-0047).

### Conditional expressions

An `if` statement can follow a complete expression, because Lua needs no separator between
statements: `x = f if c then g() end` is an assignment, then an `if` statement. A conditional
expression puts its `if` in the same place. When `if` follows an expression that could end a
statement, the parser reads the condition as an `orexp` and then looks at the next token. `else`
makes a conditional expression. Any other token means the `if` starts an `if` statement, and the
parser goes on reading that statement's condition from what it has read. The condition is parsed
the same way on both paths, so the parser never reads a token twice.

```lua
local label = "even" if n % 2 == 0 else "odd"
local x = f if c then g() end     -- an assignment, then an if statement
```

A statement may end after the last value of an assignment or of a `local` or `global`
declaration, and after the condition of `until`, so only there can the `if` start an `if`
statement. That statement's errors are then PUC-Rio's: `x = f if c` gives
`'then' expected near <eof>`. Everywhere else, such as after `return`, in the condition of `if`,
`elseif`, or `while`, in a `for` loop's expressions, an argument, a table field, an index,
parentheses, a list, a tuple, or an f-string's field, the `if` starts a conditional expression,
and anything but `else` after its condition is an error: `return f if c then end` gives
`'else' expected near 'then'`, where PUC-Rio Lua 5.5.1, which has no conditional expressions,
gives `<eof> expected near 'if'`. An `if` statement's condition may itself be a conditional
expression, so `x = f if a if b else c then g() end` is an assignment, then an `if` statement
whose condition is `a if b else c`.

## Indexes and ranges (ADR-0023)

- A table constructor's positional fields take the keys 0, 1, 2, and so on: `{10, 20, 30}` puts 10
  at `t[0]` and 30 at `t[2]`.
- `#t` returns a border of the table: an n where `t[n - 1]` isn't `nil` and `t[n]` is, or 0 when
  `t[0]` is `nil`. For a sequence, a table whose non-negative integer keys are exactly 0 to n − 1,
  `#t` is n, so `t[#t] = v` appends `v`.
- `ipairs(t)` gives 0 and `t[0]`, then 1 and `t[1]`, and stops at the first `nil`.
- `select(i, ...)` returns the arguments from position i on, counting from 0, and `select(-1, ...)`
  the last. `select("#", ...)` still counts them. `table.pack(...)` and a named vararg table store
  the arguments at 0 to n − 1, with their count in the field `n`.
- A string position counts bytes from 0. A negative position counts back from the end, with -1 the
  last byte, as in Lua and Python.
- A range covers its start and stops before its end, which makes it a half-open range, as
  Python's `range` and slices are. The numeric `for` follows it: `for v = start, stop, step do`
  runs for `start`, `start + step`, and so on, while `v` is below `stop` for a positive step or
  above it for a negative one. The step defaults to 1, and a step of 0 raises an error. For
  integers, Lunite computes the number of iterations before the loop starts, as Lua 5.5 does, so
  the control variable never overflows.
- Library ranges stop before their end too. `string.sub(s, i, j)` returns the bytes at positions
  i to j − 1, as Python's `s[i:j]` does, and [`stdlib.md`](stdlib.md#positions-and-ranges) lists
  each function's positions and defaults.
- Some numbers aren't positions and still count from 1 (ADR-0024): line and column
  numbers, argument numbers in messages such as `bad argument #1`, stack levels, pattern capture
  numbers, and the fields of `os.date`. `arg[0]` is the script, and `arg[1]` its first argument.

```lua
local primes = [2, 3, 5, 7]
print(primes[0])               --> 2
print(#primes)                 --> 4
for i = 0, #primes do
  print(i, primes[i])          --> 0 2, then 1 3, 2 5, and 3 7
end
print(("Lunite"):sub(0, 5))    --> Lunit
print(("Lunite"):sub(-3))      --> ite
```

## Formatted string literals (ADR-0025)

An f-string is a string literal with an `f` touching its opening quote or long bracket: `f"..."`,
`f'...'`, or `f[[...]]`. Each field in braces holds an expression. Lunite evaluates the fields
from left to right, formats each one, and joins the parts into one string.

```text
FString ::= 'f' LiteralString     -- the f touches the quote or the long bracket
field   ::= '{' exp ['='] ['!' ('s' | 'r')] [':' spec] '}'
spec    ::= {a character other than '{' or '}' | field}
```

```lua
local name, n, price = "Ada", 3, 2.5
print(f"{name} has {n} items")      --> Ada has 3 items
print(f"total: {n * price:.2f}")   --> total: 7.50
print(f"[{n:>4}]")                  --> [   3]
print(f"{n=}, {name!r}")            --> n=3, "Ada"
print(f"{name:upper()}")            --> ADA, a method call, not a spec
print(f"{{n}} is {n}")              --> {n} is 3
```

- `{{` and `}}` stand for `{` and `}`. The text between fields keeps the escapes of its string
  form, so a long-bracket f-string has none.
- A field's expression is any expression, and may hold strings and braces of its own. At its top
  level, `!s` or `!r` before `:` or `}` is a conversion, and `:` starts the format spec unless a
  name and `(` follow it, which make a method call (ADR-0026).
- `=` after the expression writes the expression's text, then `=`, then the value.
- Without a spec, a field writes `tostring` of its value. `!r` writes a string quoted, as
  `string.format("%q")` writes it, and any other value as `tostring` does. `=` uses `!r` unless the
  field gives a conversion or a spec.
- After `:` comes Python's format specification mini-language,
  `[[fill]align][sign][z][#][0][width][grouping][.precision][type]`, for numbers and strings. A
  value whose metatable has `__format` is formatted by `__format(value, spec)` (ADR-0026). A spec
  may hold fields of its own, as in `{x:>{width}}`.
  [`stdlib.md`](stdlib.md#formatted-strings) gives the details, and the width, the precision, and
  the fill count UTF-8 characters, as Python counts its characters (ADR-0061).
- Each field is written when it is evaluated, left to right, as in Python, so in
  `f"{t} {change(t)}"` the text of `t` is written before `change` runs, and the fields' `__tostring`
  and `__format` calls run in the order a reader sees them (ADR-0061).
- Formatting a field is a conversion the code asks for, so f-strings keep ADR-0023's rule that
  nothing converts between strings and numbers on its own.
- `f"x"` is no longer a call of a function named `f`; that call is written `f("x")` or `f "x"`.

The lexer (M1.2) settles these details within ADR-0026's rules, and
[`syntax.md`](syntax.md#f-strings-as-tokens) gives the tokens it makes:

- A field holds ordinary code, so it may span lines and hold comments, even in a short f-string,
  as in Python 3.12. The text and the spec of a short f-string may not span lines, as a short
  string may not.
- The lexer counts `(`, `[`, and `{` against `)`, `]`, and `}` in a field to find its top level.
  There, `}` ends the field. `!s` or `!r` is a conversion only when `:` or `}` follows it
  directly; any other `!` starts `!=` or is a byte the parser reports. `:` is a method call only
  when a name that isn't a reserved word touches it and `(` touches the name, as in
  `{p:length()}`, so `{p: length()}` and `{p:length ()}` have specs. A `:` that starts a spec never
  joins the next `:` into `::`, so `{x::>8}` has the spec `:>8`, as in Python.
- In a spec, `{` always starts a field, `}` ends the spec's field, and nothing stands for a brace.
  A short f-string's spec keeps the escapes of its text.
- An escape never starts or ends a field: `f"\x7B"` is the text `{`.
- In text or in a spec, the closing quote or bracket ends the f-string, so `f"{x:>8"` ends at its
  second `"` and the parser reports the missing `}`. In a field's code, a quote starts a string of
  its own, as in `f"{t["key"]}"`.

An f-string with a mistake in its text gets one of these messages:

| Mistake | Message |
| :- | :- |
| A `}` in the text that isn't part of `}}` and ends no field | `single '}' in f-string near '<text>'` |
| A line break in a short f-string's text or spec | `unfinished string near '<text>'` |
| An escape that fails in a short f-string's text or spec | The message of a short string, such as `invalid escape sequence near '<text>'` |
| The end of the source inside a short f-string | `unfinished string near <eof>` |
| The end of the source inside a long f-string | `unfinished long string (starting at line N) near <eof>`, where line N holds its `f` |

The `<text>` is the source of the stretch of text that holds the mistake. It starts at the token
that began the stretch: the f-string's `f"`, the `}` that ended the field before it, or the `:`
that started the spec. It ends after the `}` or the byte of the escape that failed, or before the
line break. So `f"a}b"` gives `single '}' in f-string near 'f"a}'`, and `f"{x}}"` gives
`single '}' in f-string near '}}'`. The lexer reports the first mistake in each stretch.

The parser reads a field as `{`, an expression, `=` if wanted, a conversion, a spec, and `}`, so a
mistake in a field gets the message it would get in any expression:

| Mistake | Example | Message |
| :- | :- | :- |
| A field with no expression | `f"{}"` | `unexpected symbol near '}'` |
| A token after the expression that is no part of the field | `f"{a b}"` | `'}' expected near 'b'` |
| A spec that the closing quote ends | `f"{x:>8"` | `'}' expected near '"'` |
| A conditional expression without `else` | `f"{a if b}"` | `'else' expected near '}'` |

## Scoping (ADR-0025)

Every function, the main chunk included, owns the names its body assigns. A name resolves, from
the innermost scope out, to:

1. a parameter, a `for` loop's variable, or a `local` whose block is still open;
2. a local of the current function, which it has because the function assigns the name;
3. the same, in each enclosing function in turn, which a closure captures as an upvalue;
4. a global, read and written through `_ENV`, as §2.2 of the manual describes.

- An assignment, plain or compound, or a `function name` statement makes the name a local of the
  whole function it is in, unless something on the list above, or a `global` or `nonlocal`
  declaration, already names it. The local exists from the function's start, even when the
  assignment comes later or inside a block, so `if c then x = 1 else x = 2 end print(x)` prints
  the local.
- Reading such a local before the function assigns it raises an error,
  `local 'x' read before assignment` (ADR-0026). Assigning `nil` counts as assigning it.
- `global x` declares that `x` names a global, so assignments to it write the global. Lua 5.5's
  forms `global x <const> = 1`, `global function f`, `global *`, and `global <const> *` stay.
- `nonlocal x` declares that `x` names the variable `x` of the nearest enclosing function that has
  one, so assignments write that variable instead of making a local. One declaration may list
  several names, as `global` and Python's `nonlocal` may: `nonlocal a, b`. The owner chose the list
  form on 2026-11-25.
- A `global` or `nonlocal` declaration covers the whole function it is in and the functions nested
  in it, and comes before the function's first use of the name. `global *` makes every name that
  the function assigns, and nothing else declares, a global, which restores Lua's rule for code
  being ported (ADR-0026).
- ADR-0044 (the rules for declarations and self-recursion that name resolution settled) gives the
  details:
  - A use is any appearance of the name as a variable in the function's own body: a read, an
    assignment, a function statement's name, a `local`, a loop's variable, or a parameter. A
    declaration after one is the compile error `global 'x' declared after its use on line N`, or
    `nonlocal 'x' ...`. A use inside a nested function doesn't count, so two `global function`s
    can call each other whichever comes first.
  - A second declaration of a name in one function must agree with the first: `global` and
    `nonlocal`, or `global` with and without `<const>`, make the same error, and `global function`
    counts as `global` without `<const>`. A repeat that agrees is allowed, so `global x = 1` twice
    still raises `global 'x' already defined` when it runs, as in Lua 5.5.
  - `nonlocal` looks for its variable from the enclosing function out, and stops at a function that
    declares the name `global`. Finding none is the compile error
    `no enclosing variable for nonlocal 'x'`.
  - Under `global *`, an assignment to a name that nothing else declares follows Lua's rule: it
    assigns the variable in scope, in its own function or one around it, or else a global, which
    `global <const> *` makes read-only.
- `local` keeps Lua's meaning: a local that lasts to the end of its block, with `<const>` or
  `<close>` if wanted. Each pass of a loop gets a new `local`, while a function-wide local is one
  variable for the whole call, so closures made in a loop share it, as in Python.
- A name that no scope declares is a global. Reading one that the state doesn't define either is an
  [undeclared-variable error](#undeclared-variable-errors) from M8.3 on (ADR-0086: Lunite is strict
  only); until then, it reads the global, as in Lua and Python. Lua 5.5's implicit `global *` at the
  start of every chunk is gone (ADR-0026).
- At the interactive prompt of [`cli.md`](cli.md#the-interactive-prompt-adr-0033), each chunk's
  main function makes the names it assigns, and nothing declares, globals of the session, so a name
  one line assigns is there on the next (ADR-0033). The functions in a chunk keep the rules above.

```text
stat ::= 'nonlocal' Name {',' Name}   -- `nonlocal` is a name, a keyword only here, before a name
```

```lua
count = 0                   -- a local of the chunk
function bump()             -- bump is a local of the chunk too
  nonlocal count            -- without it, count += 1 would read bump's own unassigned count
  count += 1
end
global function report()    -- a global, which other chunks can call
  print(f"count = {count}")
end
```

## Lists, tuples, and sets (ADR-0025)

| Type | Built by | Changes | Holds | As a key |
| :- | :- | :- | :- | :- |
| `list` | `[1, 2]`, `[]` | Yes | Any values, `nil` included, in order | Not allowed |
| `tuple` | `(1, 2)`, `(1,)`, `()` | No | Any values, `nil` included, in order | By value, when its elements can be keys |
| `set` | `set([1, 2])`, `set()` | Yes | Distinct values that can be keys, in no order | Not allowed |

Tables stay, as dictionaries, records, modules, and metatables. Most of what follows comes from
ADR-0026.

- `#` gives a collection's exact length. A list or a tuple is indexed by an integer from `-#c` to
  `#c - 1`, a negative index counting from the end; any other index raises
  `list index out of range` or `tuple index out of range`, as Python's `IndexError` does
  (ADR-0050: Python's messages). A float with an integer value indexes as that integer.
  `xs[i] = v` replaces an element, and `xs:append(v)` adds one. A tuple and a set can't be assigned
  into.
- `in` tests a list's or a tuple's values with `==`, and a set's members.
- `==` compares lists, tuples, and sets by value. `<`, `<=`, `>`, and `>=` compare lists and tuples
  element by element, and sets as subsets, as in Python. `is` still tests identity.
- Elements compare as `==` and the orderings do, so a pair of tables calls `__eq`, `__lt`, or
  `__le`, as Python calls `__eq__`, and a pair that is the same object is equal without a call
  (ADR-0050: element metamethods). Collections nested more than 200 deep in one comparison raise
  `C stack overflow`, as Python's recursion limit stops one, so two lists that each hold themselves
  can't be compared.
- `+` joins two lists or two tuples into a new one, and `*` with an integer repeats one. `|`, `&`,
  `-`, and `^` give the union, intersection, difference, and symmetric difference of two sets.
- A tuple that holds no list or set, at any depth, hashes by value, so `t[(1, 2)]` finds any equal
  tuple; `nil` and NaN may be elements, and a NaN element equals nothing, so a tuple that holds one
  finds only itself, as in Python (ADR-0050: tuples that hold `nil` as keys). A list or a set used as
  a table key or a set element, alone or in a tuple, raises `unhashable type: 'list'` or
  `unhashable type: 'set'`, and so does looking one up. A tuple used as a key may have at most 200
  levels of tuples, and a deeper one raises `C stack overflow`. Tables, functions, threads, and
  userdata still hash by handle (ADR-0020).
- Each type has one metatable, shared the way strings share theirs, whose `__index` is the type's
  library, so `xs:append(v)` calls `list.append`. `setmetatable` on a collection raises an error.
  [`stdlib.md`](stdlib.md#lists-tuples-and-sets) lists the functions.
- A generic `for` over a list, tuple, or set visits its values: `for v in xs do`, `nil` included,
  and gives `nil` to any other variable of the loop. Each pass reads the element at its position as
  it is then, so a loop over a list that changes sees the change, as in Python. `ipairs(xs)` gives
  positions too. A set visits its members in an order the hash seed fixes, as a table's keys are.
- `list(c)`, `tuple(c)`, and `set(c)` build a collection from another one or from a table's
  sequence, and an empty one with no argument. Each calls the library itself, whose metatable's
  `__call` builds the collection, so `type(list)` is `"table"` (ADR-0063: callable libraries).
- The last expression in a list or tuple literal expands to all its results, as in a table
  constructor, so `[...]` collects the varargs.
- Multiple results stay Lua's: `return a, b` returns two values, not a tuple, and `a, b = t`
  assigns the tuple to `a`. `t:unpack()` gives a tuple's elements as results.
- `type` returns `"list"`, `"tuple"`, or `"set"`.
- `[[` always starts a long string, so a list whose first element is a list is written with a
  space: `[ [1, 2], [3] ]`. A `(` or `[` at the start of a line continues the expression before it,
  as `(` does in Lua, so `f()` followed by a line that starts with `[1]` indexes `f()`'s result.
- A table field that starts with `[` is a key, as in Lua, when the brackets hold one expression
  and `=` follows them: `{[k] = v}`. Otherwise the brackets are a list literal that starts the
  field's value, so `{[1, 2], [3]}` holds two lists and `{[1] + xs}` one. A field that PUC-Rio
  reads as a key with a mistake after it, Lunite reads as a list, so these broken fields get
  other messages, and `{[1]}` is valid:

  | Source | Lunite | PUC-Rio Lua 5.5.1 |
  | :- | :- | :- |
  | `x = {[1] 2}` | `'}' expected near '2'` | `'=' expected near '2'` |
  | `x = {\n[1]` | `'}' expected (to close '{' at line 1) near <eof>` | `'=' expected near <eof>` |
  | `x = {[1, 2] = 3}` | `'}' expected near '='` | `']' expected near ','` |
  | `x = {[] = 1}` | `'}' expected near '='` | `unexpected symbol near ']'` |
  | `x = {[\n1,` | `unexpected symbol near <eof>` | `']' expected near ','` |

  Each is on line 1, apart from the two whose source holds a line break, `\n`, which are on
  line 2 in both.

```lua
local xs = [3, 1, 2]
xs:append(nil)
print(#xs, xs[-2])                  --> 4  2
local seen = set([(0, 0), (1, 2)])
print((1, 2) in seen, [1] == [1])   --> true  true
for v in (10, 20) do print(v) end   --> 10, then 20
```

## Truth (ADR-0025)

Python's rule decides which values are false; ADR-0024 had kept Lua's, where only `nil` and
`false` are. These values are false:

- `nil` and `false`;
- `0`, `0.0`, and `-0.0`;
- `""`;
- an empty list, tuple, or set;
- a table with no entries and no metatable, as an empty Python dictionary is (ADR-0026);
- a table or userdata whose metatable's `__bool` returns `false` (ADR-0026).

Every other value is true, including `nan`, every function and thread, a class instance, and a
table that has a metatable but no `__bool`, which acts as an object. `__bool` must return a
boolean, or the test raises an error.

- `if`, `while`, `repeat ... until`, `not`, `and`, `or`, a conditional expression, and `assert`
  test truth this way, and so do the results of `__eq`, `__lt`, `__le`, and `__contains`, and of
  `table.sort`'s comparator.
- `and` and `or` still return one of their operands: `0 or 5` is 5, and `"" and f()` is `""`. So
  `x = x or default` now replaces a 0 or an empty string too.
- Library functions that take `nil` or `false` to mean "no value", such as `string.gsub` with a
  replacement function and `load` with a reader, keep testing for exactly those two (ADR-0026).

## Compound assignment (ADR-0023)

```text
stat ::= var compoundop exp
compoundop ::= '+=' | '-=' | '*=' | '/=' | '//=' | '%=' | '**=' | '&=' | '|=' | '^=' | '<<=' | '>>='
```

- `v op= e` means `v = v op (e)`, except that the parts of `v` are evaluated once. For
  `t[f()] += g()`, Lunite evaluates `t`, then calls `f` once, reads `t[k]`, calls `g`, adds,
  and stores into `t[k]`.
- The operator and the store use the usual rules, metamethods included: `t.n += 1` may call
  `__index`, `__add`, and `__newindex`, in that order. `s += "!"` joins strings, and `x ^= 1` is
  XOR.
- Each is a statement with one target. `a, b += 1` is a syntax error, and none is an expression,
  so `x = (y += 1)` is a syntax error. Python has no `++`, and neither does Lunite.
- Assigning to a `<const>` variable or a `for` loop's control variable is the same compile error
  plain assignment gives.

## Type annotations (ADR-0006)

Annotations go after a name and its attribute, and after a parameter list for the return type. The
compiler drops them, apart from the hints it records for the JIT. [`types.md`](types.md) defines
what the type checker does with them.

```text
attnamelist ::= Name [attrib] [':' type] {',' Name [attrib] [':' type]}
param       ::= Name ['?'] [':' type]
varargparam ::= '...' [Name] [':' type]
funcbody    ::= [generics] '(' [parlist] ')' [':' rettype] block 'end'
stat        ::= 'type' Name [generics] '=' type

generics    ::= '<' Name {',' Name} '>'
rettype     ::= type | '(' [type {',' type}] ')'
type        ::= optional {'|' optional}
optional    ::= primary ['?']
primary     ::= 'nil' | 'true' | 'false' | String
              | Name {'.' Name} [typeargs]
              | '(' [type {',' type}] ')' '->' rettype
              | '{' type '}'
              | '{' '[' type ']' ':' type '}'
              | '{' Name ':' type {fieldsep Name ':' type} [fieldsep] '}'
              | '(' type ')'
typeargs    ::= '<' type {',' type} '>'
```

```lua
type Point = { x: number, y: number }

local origin <const>: Point = { x = 0, y = 0 }

function distance(a: Point, b: Point?): number
  b = b or origin
  return math.sqrt((a.x - b.x) ** 2 + (a.y - b.y) ** 2)
end
```

- `local x <const>: number = 1` puts the attribute before the type, because `<` after a type would
  read as the start of type arguments.
- The built-in type names are `any`, `unknown`, `never`, `nil`, `boolean`, `number`, `integer`,
  `string`, `function`, `table`, `thread`, `userdata`, `list`, `tuple`, and `set`. `list<T>`,
  `set<T>`, and `tuple<A, B>` give the element types, and `{T}` stays the type of a table used as a
  sequence.
- `type` declares an alias with the scope of a local. An alias is visible to the type checker
  only, and the compiler emits nothing for it.

## Classes (ADR-0007, proposed)

This section was never built. ADR-0094 replaces its syntax: `type Point(x, y) { … }` declares a
type, whose methods name its fields directly. [`dense.md`](dense.md#types) starts from the behavior
below and says what changes, and M7.3 builds it.

```text
stat      ::= ['local' | 'global'] 'class' Name ['extends' Name {'.' Name}] {member} 'end'
member    ::= Name [':' type] ['=' exp]
            | 'function' Name funcbody
```

```lua
class Point
  x: number = 0
  y: number = 0

  function new(self, x: number, y: number)
    self.x = x
    self.y = y
  end

  function length(self): number
    return math.sqrt(self.x ** 2 + self.y ** 2)
  end
end

class Point3 extends Point
  z: number = 0

  function new(self, x: number, y: number, z: number)
    super.new(self, x, y)
    self.z = z
  end
end

local p = Point3(3, 4, 12)
print(p:length())  --> 5.0, because length is Point's method and reads only x and y
```

- `class Name` assigns the class to `Name` as `function Name` would. `local class Name` declares a
  local, and `global class Name` a global.
- Calling the class creates an instance. Lunite evaluates each field's default in declaration
  order, parent fields first, then calls `new` with the instance and the call's arguments, and
  returns the instance. A default is evaluated for each instance, so `items: {string} = {}` gives
  every instance its own table.
- An instance has exactly the fields its class and its ancestors declare, in a fixed layout.
  Reading or writing any other field raises an error.
- Methods are found on the class, then on each ancestor in turn. `super.m(self, ...)` calls the
  parent's method `m`.
- A method named after a metamethod, such as `__tostring`, `__eq`, or `__add`, works as that
  metamethod for instances.
- Without a `__tostring` method, an instance prints as its class name and its ID, such as
  `Point: #7` (ADR-0019: objects print as IDs, never addresses).
- An instance refers to its class, and a class to its parent, each with a counted reference.
  Nothing refers back, so classes and instances make no reference loops, and an instance is
  freed as soon as it is dropped, without the loop collector (ADR-0018).
- [`dense.md`](dense.md#types) says what `type`, `pairs`, `rawget`, `in`, `getmetatable`, and
  `setmetatable` do with an instance, and how code checks that a value is an instance of a type.

## Strict checks (ADR-0086)

Lunite is strict only: two checks apply to every chunk, whether it is a script, a module, the text
`load` compiles, a line at the interactive prompt, or a chunk the host loads. No directive, host
option, or setting turns either one off, and `--!strict` is an ordinary comment. M8.3 builds the
first check and M8.5 the second. Until then, an undeclared name reads as `nil`, a missing argument
is `nil`, and an extra one is dropped, as in Lua.

### Undeclared-variable errors

A chunk compiles as if it started with a `global` declaration that lists the names the state's
libraries and its host define. An assignment always declares its name, as a local or
through `global` ([Scoping](#scoping-adr-0025)), so the check is on reads: reading a name that is
neither a local, declared with `global`, nor one of those names is a compile-time error. PUC-Rio Lua
5.5.1's message for an undeclared name is recorded in M8.3, and Lunite uses the same wording.

```lua
print("hello")      -- print is defined by the base library
count = 1           -- fine: a local of the chunk
print(cuont)        -- compile error: cuont is not declared
global total = 0    -- declares the global total
total += 1          -- fine
```

M8.3 will also give this error the hints that a runtime error gets for Python's names (ADR-0083:
Python's names get a hint of their own). For `True`, `False`, and `None`, it comes with a fix that
writes `true`, `false`, or `nil`.

M8.4 will report every undeclared name of a chunk in one run, and not only the first (ADR-0103). It
will also report a call of a library function that doesn't exist, as in `string.upcase(s)`, which
the compiler can tell because no script changes the library (ADR-0098). Reading such a field without
calling it stays allowed, so `if string.upcase then` compiles.

The names a state defines are the ones that the chunk's environment holds when the chunk is
compiled, with any value but `nil` (ADR-0088: a name counts as declared when the environment holds
it):

- The environment is the state's globals, or the table that a script gives `load` or a host gives
  `Chunk::env`. A table that its `__index` leads to counts as part of it, as at the interactive
  prompt, where a line reads the names that earlier lines assigned.
- So a global counts whoever set it: a library, an installed `Api`, `lua.globals().set`, or an
  earlier chunk.
- An `__index` that is a function declares no name, because the compiler can't ask it without
  running a script's code (ADR-0090: an `__index` function declares no names). The chunk declares
  each name it reads through one.
- A chunk is compiled before it runs, so a global that a module sets doesn't count yet in the script
  that requires the module. The script declares it.
- A script that tests for a library the host may not grant declares its name, or reads it from `_G`:

```lua
global io           -- without this line, a state without io refuses the chunk
if io then
  print("files are available")
end
```

`global *` declares the names that its function and the functions nested in it assign, and no
others, so it doesn't turn the check off, as it would in Lua 5.5 (ADR-0089: `global *` declares only
the names that its function assigns). `global <const> *` declares none, because it makes every
assignment it covers an error.

```lua
global *
function start() score = 0 end    -- assigns the global score
function show() print(score) end  -- fine: a function under global * assigns it
print(scroe)                      -- compile error: nothing assigns or declares scroe
```

### Arity enforcement

A function checks, when it is called, that it got as many arguments as it has parameters. What it
does with an extra one depends on who makes the call (ADR-0087: the extra arguments of a call that
no script wrote are dropped):

| Who makes the call | A missing argument | An extra argument |
| :- | :- | :- |
| A script, as in `f(a, b)`, a tail call and a call through `__call` included | Raises the error | Raises the error |
| The VM, for a metamethod, a finalizer, `__close`, a hook, a message handler, or a generic `for`'s iterator | Raises the error | Dropped |
| A library function, such as `pcall`, `table.sort`, or `string.gsub`, or the host | Raises the error | Dropped |

- Parameters marked `?` are optional and must come after the required ones.
- A function with `...` accepts any number of extra arguments.
- A method defined with `:` counts its implicit `self`.
- A generic `for` calls its iterator with two arguments, the state and the control value. An
  iterator that needs neither, such as a closure, declares no parameters.
- `__close` gets the value, and the error only when one ends the block, so a function that takes the
  error marks it with `?`.
- A wrong count raises `bad argument count to 'f' (expected 2, got 3)`, or
  `(expected 2 to 3, got 1)` when some parameters are optional.

```lua
local function area(w: number, h: number?)
  return w * (h or w)
end
area(2)        --> 4
area(2, 3)     --> 6
area(2, 3, 4)  -- error: bad argument count to 'area' (expected 1 to 2, got 3)

print(setmetatable({}, {__tostring = function() return "custom" end}))  --> custom
```

## Modules and script crates (ADR-0038, ADR-0081)

Modules stay Lua's: a module is a file that returns a value, usually a table, and `require` loads
it once and returns that value. ADR-0038 (packages and modules, as Cargo has) and ADR-0081 (packages
are Rust crates, managed by Cargo) add script crates around them, with no new syntax:

- A script crate is a Rust crate that also holds Lunite modules, the files under its `src/` folder.
  `src/init.lit` is the root module, and the name `a.b` names `src/a/b.lit`.
- Inside a script crate, the first part of a name in `require` is the crate's own name, a dependency
  its `Cargo.toml` lists, or a module the host added. `require("json.stream")` loads the `stream`
  module of the `json` dependency, and only when `json`'s `Cargo.toml` exports it.
- A script outside every script crate uses `require` as Lua 5.5 does, with the host's modules first
  (ADR-0036).

```lua
local json = require("json")          -- a dependency's root module
local rules = require("game.rules")   -- a module of this crate
return { load = function(text) return rules.check(json.decode(text)) end }
```

[`package.md`](package.md) gives the manifest, the layout, and how names resolve.

## Invariants

1. **Precedence:** every expression groups as the precedence table says.
2. **Erasure:** deleting every type annotation from a program changes neither its output nor its
   bytecode, apart from the JIT hints.
3. **Single evaluation:** in a compound assignment, the target's prefix, its key, and the
   right-hand side are each evaluated exactly once, in that order; in a chained comparison, each
   middle operand is evaluated exactly once; a conditional expression evaluates its condition
   once and exactly one branch; and an f-string evaluates each field once, from left to right.
4. **Half-open ranges:** for every string `s` and integers `i` and `j`, `string.sub(s, i, j)`
   returns the bytes Python's `s[i:j]` returns, and for integers `a`, `b`, and a nonzero `c`,
   `for v = a, b, c do` runs once for each value of Python's `range(a, b, c)`, in the same order.
5. **Strict only:** no chunk that reads an undeclared name compiles, and a call that
   [Arity enforcement](#arity-enforcement) refuses raises its error before any of the function's
   code runs, whatever comments the chunk has and however it was loaded.
6. **Classes make no loops:** creating and dropping any number of instances returns the heap to its
   size before, with no collection.
7. **f-strings:** an f-string gives the string that joining its text with `format(v, spec)` of each
   field's value gives.
8. **No accidental globals:** an assignment writes a global only where a `global` declaration
   covers it.
9. **Truth:** a value is false exactly when [Truth](#truth-adr-0025) lists it, in every place that
   tests truth.
10. **Equal tuples hash alike:** two tuples that compare equal are one key in a table and one member
    in a set.

## Tests

- Invariant 1: a property test in `crates/syntax/tests/expression.rs` generates 3,000 expressions
  from the grammar of [Precedence](#precedence) with `lunite-testkit`, prints each parse fully
  parenthesized, and compares it with the grouping that the grammar gives and with the one that a
  separate precedence-climbing function in the test gives.
- Invariant 2: a property test in `lunite-compiler` compiles generated typed programs with and
  without their annotations and compares the bytecode (M8.2).
- Invariant 3: `tests/extensions/operators.lit` counts the calls of a function that a chained
  comparison and a conditional expression make, and `tests/extensions/compound_assignment.lit`
  (M7.2) counts calls through metamethods and functions with side effects.
- Invariant 4: a property test in `lunite-stdlib` compares `string.sub` with a slice function
  written in the test from Python's rules, built in M3.7 as `crates/stdlib/tests/sub.rs`, which
  checks 2,000 strings of up to 20 bytes of any value, with positions near the strings and at the
  ends of the 64-bit integers, and one in `lunite` runs generated numeric
  `for` loops and compares their iterations with a `range` function written the same way, built in
  M2.18 as `crates/lunite/tests/numeric_for.rs`.
- Invariant 5: the scripts in `tests/extensions/strict/` will read undeclared names and pass wrong
  counts in chunks loaded each way a script can load one, and tests in `crates/lunite/tests/` will
  do the same for a host's chunks (M8.3, M8.5).
- Invariant 6: a test in `lunite-vm` records the heap's size, creates and drops 100,000 instances
  of a type, and checks the size again (M7.3).
- Invariant 7: a property test in `lunite` generates f-strings and compares each with the same
  fields formatted by `format` and joined (M3.8). Built in M3.8 as
  `crates/lunite/tests/fstrings.rs`: 2,000 f-strings of up to eight parts of text and fields,
  each field with a value of each kind, a conversion, `=`, and a spec that may hold fields of its
  own, run beside the same text joined with `+` and `format`. Both give the same string or raise
  the same error. It also checks that `f"{x:>{w}.{p}f}"` gives what `format` gives for the same
  spec.
- Invariant 8: a property test in `crates/compiler/tests/scoping.rs` generates 2,000 programs of
  nested functions that assign names, declare locals, and declare names `global`, `nonlocal`, or
  `global *`, and checks that only names under a `global` declaration resolve to global writes,
  each as a model of the rules above, written apart from the compiler, expects.
- Invariant 9: `tests/extensions/truth.lit` tests each kind of value in each place that tests
  truth: `if`, `while`, `repeat`, `not`, `and`, `or`, and a conditional expression, `__bool`
  included since M2.11, and lists, tuples, and sets since M2.13 (ADR-0047).
- Invariant 10: a property test in `crates/vm/tests/collections.rs` builds 256 tuples of numbers,
  strings, `nil`, booleans, and tuples nested three deep, each twice, the second with its integers
  as floats, and checks that a table and a set each hold one entry for both copies.
- Each grammar rule has a parser test for the accepted form and for each nearby error, with the
  exact message.
