# Lunite for people who know Lua or Python

Lunite comes from Lua 5.5, with Python's operators, indexes, ranges, truth, and
collections. This page lists what differs from Lua, then what differs from
Python. What it leaves out mostly works as in Lua 5.5.

A script's file name ends in `.lit`, and `lunite run main.lit` runs it. Each
example below is a whole `main.lit`, and the block after it is exactly what that
command writes: the script's output, then the error that stopped it, if any.
Some examples print a list, such as `[nil, "a"]`, which shows each value as code
writes it.

## If you know Lua

### Operators

| Lua | Lunite |
| :- | :- |
| `a .. b` | `a + b` |
| `a ~= b` | `a != b` |
| `a ^ b` | `a ** b`; `a ^ b` runs too, but it is bitwise XOR |
| `a ~ b` | `a ^ b` |
| `c and x or y` | `x if c else y` |
| `rawequal(a, b)` | `a is b`, and `a is not b` for the opposite |
| `t[k] ~= nil` | `k in t`, and `k not in t` for the opposite |

- Nothing converts between strings and numbers, not even `table.concat`. Use
  `tostring`, `tonumber`, or an f-string, `f"{n}"`, which writes the value of
  each expression in braces.
- Dividing by zero raises an error, for floats too.
- `&`, `|`, `^`, `~`, `<<`, and `>>` take integers only, so `3.0 | 1` raises an
  error, and `>>` keeps the sign.
- `not a == b` means `not (a == b)`, and `a < b < c` means `a < b and b < c`.

```lua
local n = 3
print(n ^ 2, n ** 2, n != 4, not n == 4, 1 < n < 5, "x" in {x = 1})
print("n = " + tostring(n), f"n = {n}, half = {n / 2:.2f}")
print("n = " + n)
```

```text
1	9	true	true	true	true
n = 3	n = 3, half = 1.50
lunite: main.lit:4: attempt to add a 'string' with a 'number'
 --> main.lit:4:7
4 | print("n = " + n)
  |       ^^^^^^^^^^
  = hint: convert with `tostring(n)`, or use an f-string
```

### Indexes and ranges

Positions count from 0, and a range stops before its end, in `for` loops and in
the libraries. `t = {10, 20}` puts 10 at `t[0]`, and `#t` is one past the last
position. So `t[#t] = v` appends, where `t[#t + 1] = v` leaves a gap. To visit
each element, write `for i = 0, #t do`, or `ipairs(t)`, which starts at 0 too:
`for i = 1, #t do` skips the first.

These still count from 1: a pattern's captures (`%1`), a script's arguments
(`arg[1]`), stack levels, lines, columns, and the months of `os.date`.

```lua
local t = {10, 20, 30}
t[#t] = 40
print(#t, t[0], t[#t])
for i = 0, #t do print(i, t[i]) end
for i = 1, 3 do print(i) end
```

```text
4	10	nil
0	10
1	20
2	30
3	40
1
2
```

This code is right in Lua. In Lunite it runs without an error, but does
something else:

| Lua's habit | What Lunite does | Write |
| :- | :- | :- |
| `s:sub(1, j)` | Skips the byte at 0 | `s:sub(0, j)` |
| `s:sub(i, i)` | Gives `""` | `s:sub(i, i + 1)` |
| `s:byte(1)` | Gives the second byte | `s:byte(0)` |
| `s:find(p, 1)` | Skips the byte at 0 | `s:find(p, 0)` |
| `if s:find(p) then` | Takes a match at 0 as false | `s:find(p) is not nil` |
| `select(1, ...)` | Skips the first argument | `select(0, ...)` |
| `math.random(1, n)` | Never gives `n` | `math.random(1, n + 1)` |
| `t[#t]` | Reads `nil` | `t[#t - 1]` |
| `table.insert(t, 1, v)` | Puts `v` second | `table.insert(t, 0, v)` |
| `table.remove(t, 1)` | Removes the second | `table.remove(t, 0)` |
| `table.remove(t, #t)` | Removes nothing | `table.remove(t)` |
| `table.concat(t, sep, 1)` | Skips `t[0]` | `table.concat(t, sep)` |
| `table.unpack(t, 1)` | Skips `t[0]` | `table.unpack(t)` |
| `for i = #t, 1, -1 do` | Stops before `t[1]` | `for i = #t - 1, -1, -1 do` |

Each pair in this example is Lua's habit, then what to write:

```lua
local s, t = "Lunite", {"a", "b", "c"}
print([s:sub(1, 3), s:sub(0, 3)], [s:sub(2, 2), s:sub(2, 3)])
print([s:byte(1), s:byte(0)], [s:find("L", 1), s:find("L", 0)])
print("found" if s:find("L") else "missed", s:find("L") is not nil)
print([select(1, "x", "y")], [select(0, "x", "y")])
print(math.random(1, 2), math.random(1, 3) in (1, 2))
print([t[#t], t[#t - 1]], [table.concat(t, "", 1), table.concat(t, "")])
print([table.unpack(t, 1)], [table.unpack(t)])
for i = #t, 1, -1 do io.write(i, " ") end
for i = #t - 1, -1, -1 do io.write(i, " ") end
print(table.remove(t, #t), table.remove(t))
table.insert(t, 1, "2nd")
table.insert(t, 0, "1st")
print(table.concat(t, " "))
print(table.remove(t, 1), table.remove(t, 0))
```

```text
["un", "Lun"]	["", "n"]
[117, 76]	[nil, 0, 1]
missed	true
["y"]	["x", "y"]
1	true
[nil, "c"]	["bc", "abc"]
["b", "c"]	["a", "b", "c"]
3 2 2 1 0 nil	c
1st a 2nd b
a	1st
```

`s:find(p)` returns a range that stops before its end too, so
`s:sub(s:find(p))` is the match.

### Assigning makes a local

Assigning to a name makes it a local of the whole function around it, or of the
script outside every function, and so does `function name()`. To assign a
variable of an enclosing function or of the script, declare it `nonlocal`, and
to assign a global, `global`. `local` still makes a local of its block. No
script changes the library: `function string.trim(s)` raises an error, so write
`function trim(s)`.

```lua
count = 0
function bump()
  nonlocal count
  count = count + 1
end
bump()
if count == 1 then found = true end
global total = 5
print(count, found, _G.count, _G.total)
function broken()
  count = count + 1
end
broken()
```

```text
1	true	nil	5
lunite: main.lit:11: local 'count' read before assignment
  --> main.lit:11:11
11 |   count = count + 1
   |           ^^^^^
   = hint: add `nonlocal count`
```

### Truth

As in Python, `0`, `0.0`, `""`, and an empty table, list, tuple, or set are
false, as `nil` and `false` are. So `x or 10` replaces a 0 too: compare with
`nil` instead. A table with a metatable is true, unless its `__bool` says not.

```lua
local x = 0
print(x or 10, x if x is not nil else 10)
print(not 0, not "", not {}, not [], not ())
```

```text
10	0
true	true	true	true	true
```

### Lists, tuples, and sets

`[1, 2]` is a list. `(1, 2)` is a tuple, a list that can't change, and equal
tuples are the same key in a table. `set([1, 2])` holds each value once. A list
can hold `nil`, and reading past its end raises an error. Tables stay Lua's.

- `for v in xs do` visits the values of a list, a tuple, or a set.
- `v in xs` looks for a value in a list, but for a key in a table.
- Methods have Python's names and Lua's `:`, such as `xs:append(v)`, `xs:pop()`,
  `xs:sort()`, and `seen:add(v)`. A slice is a method too: `xs:slice(i, j)`.
- `[[` still starts a long string, so write a list of lists as `[ [1], [2] ]`.
- A line that starts with `[` or `(` continues the statement before it. End that
  statement with `;` to keep them apart.
- `f"x"` is an f-string, not a call of `f`, and `is` is a reserved word.
- `__concat` is gone. `__contains`, `__bool`, and `__format` are new.

```lua
local xs = [3, 1, 2]
xs:append(nil)
print(xs, #xs, xs[-2], xs:slice(1, 3), xs:pop())
xs:sort()
for v in xs do io.write(v, " ") end
local names = {[(0, 1)] = "a tuple"}
print(3 in xs, 3 in {3}, names[(0, 1)], set([1, 1]))
print(xs[3])
```

```text
[3, 1, 2]	4	2	[1, 2]	nil
1 2 3 true	false	a tuple	set([1])
lunite: main.lit:8: list index out of range
 --> main.lit:8:7
8 | print(xs[3])
  |       ^^^^^
  = hint: the list has 3 elements, at indexes -3 to 2
```

## If you know Python

Operators, indexes, ranges, truth, f-strings, and `nonlocal` are Python's.
Blocks, tables, and most functions are Lua's. `x = 1` makes a variable of the
whole function, as in Python, and `local x = 1` one of its block alone.

### Blocks

A word opens each block and `end` closes it. No line ends in `:`, and
indentation means nothing.

| Python | Lunite |
| :- | :- |
| `if a:` | `if a then` |
| `elif b:` | `elseif b then` |
| `else:` | `else`, with one `end` after the whole `if` |
| `while a:` | `while a do` and `end` |
| `for v in xs:` | `for v in xs do` and `end` |
| `for i in range(a, b, c):` | `for i = a, b, c do` and `end` |
| `def f(x):` | `function f(x)` and `end` |
| `lambda x: x + 1` | `function(x) return x + 1 end` |
| `# a comment` | `-- a comment` |

```lua
function sign(n)
  if n < 0 then
    return "-"
  elseif n == 0 then
    return "0"
  else
    return "+"
  end
end
for v in [-5, 0, 5] do print(v, sign(v)) end
for i = 0, 6, 2 do print(i) end
```

```text
-5	-
0	0
5	+
0
2
4
```

The error that `elif`, `def`, or a `:` at the end of a line causes has a hint
that says what to write, even when the error comes later than the mistake:

```lua
local x = 1
if x:
  print("yes")
end
```

```text
lunite: main.lit:4: 'then' expected near 'end'
 --> main.lit:4:1
4 | end
  | ^^^
  = hint: write `then` in place of the `:` at the end of line 2
```

### Names

| Python | Lunite |
| :- | :- |
| `True`, `False`, `None` | `true`, `false`, `nil` |
| `len(x)` | `#x` |
| `str(x)` | `tostring(x)` |
| `range(n)` | `for i = 0, n do`; no function gives a range |
| `x += 1` | `x = x + 1` |
| `raise ValueError("why")` | `error("why")` |
| `try:` and `except:` | `ok, err = pcall(f, x)`, which calls `f(x)` |
| `import m` | `local m = require("m")`, the value `m.lit` returns |
| `continue` | `goto continue`, with `::continue::` before the loop's `end` |

**A name that nothing defines is `nil`, and reading it raises no error.** So
`while True do` never runs its block. An error comes only from a use of the
`nil`, such as a call:

```lua
local runs = 0
while True do runs = runs + 1 end
print(runs, True, False, None)
print(len("abc"))
```

```text
0	nil	nil	nil
lunite: main.lit:4: attempt to call a nil value (global 'len')
 --> main.lit:4:7
4 | print(len("abc"))
  |       ^^^
  = hint: use `#x` for the length of `x`
```

```lua
local n = 1
n += 1
```

```text
lunite: main.lit:2: syntax error near '+='
 --> main.lit:2:3
2 | n += 1
  |   ^^
```

### Values and calls

| Python | Lunite |
| :- | :- |
| `xs.append(v)` | `xs:append(v)`: a method call has a `:` |
| `xs[1:3]`, `s[1:3]` | `xs:slice(1, 3)`, `s:sub(1, 3)` |
| `s[0]` | `s:sub(0, 1)`, because `s[0]` is `nil` |
| `"ab" * 2`, `", ".join(xs)` | `("ab"):rep(2)`, `(", "):join(xs)` |
| `{"a": 1, 7: 2}` | `{a = 1, [7] = 2}` |
| `for k, v in d.items():` | `for k, v in pairs(d) do`, in no fixed order |
| `del d[k]` | `d[k] = nil` |
| `a, b = pair` | `a, b = pair:unpack()` |
| `[f(v) for v in xs]` | A `for` loop that calls `append` |
| `def f(n=10):` | `n = 10 if n is nil else n` in the function |

- A dictionary is a table. A missing key reads as `nil`, `#t` counts only the
  values at 0, 1, 2, and so on, and two tables are equal only when they are the
  same table.
- `return a, b` returns two values, not a tuple. A missing argument is `nil`,
  and an extra one is dropped.
- Integers have 64 bits and wrap around. A string's length and positions count
  bytes.
- There is no `class`, `with`, or decorator, and no argument is passed by name.

```lua
local d = {name = "Ada", [7] = "seven"}
d.name = nil
for k, v in pairs(d) do print(k, v, d.missing, #d) end
local s = "Lunite"
print([s[0], s:sub(0, 1), s:sub(1, 3), ("ab"):rep(2), #"é"])
local pair = (1, 2)
a, b = pair:unpack()
function f(n)
  n = 10 if n is nil else n
  return n, 2 ** 63
end
print(a, b, f())
ok, err = pcall(error, "why")
print(ok, err)
for i = 0, 3 do
  if i == 1 then goto continue end
  print(i)
  ::continue::
end
local xs = ["a", "b"]
print((", "):join(xs))
xs.append("c")
```

```text
7	seven	nil	0
[nil, "L", "un", "abab", 2]
1	2	10	-9223372036854775808
false	why
0
2
a, b
lunite: main.lit:22: bad argument #1 to 'append' (list expected, got string)
```

## When a script fails

- `lunite parse main.lit` lists every syntax error, each with a code, and
  `lunite explain P0026` says what a code means.
- `lunite run --format json main.lit` writes the error as JSON, with a traceback
  and the seed that repeats the run.
- `lunite run --sandbox main.lit` runs untrusted code, with limits and no files.

`lunite --help` lists every command, and the language spec gives every detail:
<https://github.com/jabbott-iii/Lunite/blob/main/docs/specs/language.md>
