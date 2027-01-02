# Lunite's library

Every function a script can call, with its arguments. `[x]` may be left out.
What this page doesn't say works as in Lua 5.5.

- Positions count from 0, and a range from `i` to `j` stops before `j`. In
  strings, lists, and tuples, a negative position counts back from the end. In
  the `table` functions it doesn't.
- A function of `string`, `list`, `tuple`, or `set` is also a method of its
  first argument: `xs:append(v)` is `list.append(xs, v)`.
- No script changes the library. `string.trim = f` raises an error, so give a
  function of your own a name of its own, and call it as `trim(s)`.
- With `lunite run --sandbox`, and in a Rust program's default state, there is
  no `io`, `debug`, `package`, `dofile`, `loadfile`, or `string.dump`, and `os`
  has only `clock`, `date`, `difftime`, and `time`.

## Base

- `print(...)`, `tostring(v)`, `type(v)`: `type` also gives `"list"`, `"tuple"`,
  and `"set"`. `print` shows what a list holds, but not what a table holds.
- `tonumber(s, [base])`: `nil` when `s` isn't a number.
- `format(v, [spec])`: what `f"{v:spec}"` writes, with Python's specs, such as
  `,.2f`, `>8`, `03d`, `x`, and `.1%`. `f"{v!r}"` writes a value as code.
- `assert(v, [message])`, `error(v, [level])`, `pcall(f, ...)`,
  `xpcall(f, handler, ...)`: `pcall` returns `true` and the results, or `false`
  and the error's value. A string's error starts with its file and line, unless
  `level` is 0.
- `ipairs(c)`, `pairs(c)`: over a table, a list, or a tuple, from position 0.
  `pairs` visits a table's keys in no fixed order. `for v in xs do` visits the
  values of a list, a tuple, or a set.
- `next(t, [key])`, `select(i, ...)`, `rawequal(a, b)`, `rawget(t, k)`,
  `rawset(t, k, v)`, `rawlen(c)`: `select("#", ...)` counts the arguments.
- `setmetatable(t, meta)`, `getmetatable(v)`: `__index`, `__add`, `__eq`,
  `__lt`, `__call`, `__tostring`, and the rest of Lua's, but no `__concat`. New
  ones are `__contains`, for `in`, `__bool`, and `__format`.
- `require(name)`: runs `name.lit` once, and returns the value it returns.
  `require("a.b")` runs `a/b.lit`.
- `load(source, [name], [mode], [env])`: a function, or `nil` and an error.
- `dofile([path])`, `loadfile([path], [mode], [env])`.
- `collectgarbage([option], ...)`, `warn(message, ...)`, `_G`, `_VERSION`.
- `arg`: the arguments of `lunite run main.lit a b`, from `arg[1]`. They are
  also the script's `...`.

## list and tuple

`list(c)` and `tuple(c)` copy a list, a tuple, a set, or a table's elements. `+`
joins two of a kind, `*` repeats one, and `in`, `==`, and `<` compare by value,
element by element. A tuple can be a key: `seen[(x, y)] = true`.

- `list.append(xs, v)`, `list.extend(xs, c)`, `list.insert(xs, i, v)`
- `list.pop(xs, [i])`: removes and returns, the last by default.
- `list.remove(xs, v)`: removes the first equal to `v`, or raises an error.
- `list.index(xs, v, [i], [j])`, `tuple.index(xs, v, [i], [j])`: raise an error
  when `v` isn't there.
- `list.count(xs, v)`, `tuple.count(xs, v)`
- `list.sort(xs, [key], [reverse])`: in place, stable, by `<`. `key` takes one
  value, as in Python. It isn't Lua's function that compares two. To sort by two
  things, return a tuple, as in `(-count, word)`.
- `list.slice(xs, [i], [j])`, `tuple.slice(xs, [i], [j])`: a new one.
- `list.unpack(xs, [i], [j])`, `tuple.unpack(xs, [i], [j])`: several values.
- `list.reverse(xs)`, `list.clear(xs)`: in place. `list.copy(xs)`: a new one.

## set

`set(c)` makes one, and `set()` an empty one. `|`, `&`, `-`, `^`, `<=`, and `in`
work as in Python. A list or a set can't be a member of a set or a key of a
table: use a tuple. A set has no fixed order.

- `set.add(s, v)`, `set.discard(s, v)`, `set.pop(s)`, `set.clear(s)`,
  `set.copy(s)`
- `set.remove(s, v)`: raises an error when `v` isn't there.
- `set.union(s, ...)`, `set.intersection(s, ...)`, `set.difference(s, ...)`,
  `set.symmetric_difference(s, c)`
- `set.issubset(s, c)`, `set.issuperset(s, c)`, `set.isdisjoint(s, c)`

## string

Strings are bytes, and `#s` counts bytes. Patterns are Lua's, not regular
expressions: `%a` letters, `%d` digits, `%s` spaces, `%w` letters and digits,
`.` any, `[^,]` any but a comma, `*`, `+`, and `?`, `-` for the shortest match,
and `%.` for a real dot. There is no `|`.

- `string.sub(s, i, [j])`: bytes `i` to `j - 1`.
- `string.find(s, pattern, [init], [plain])`: the match's start and end, so
  `s:sub(s:find(p))` is the match. The start can be 0, which is false.
- `string.match(s, pattern, [init])`: the captures, or the whole match.
- `string.gmatch(s, pattern, [init])`: for a `for` loop.
- `string.gsub(s, pattern, replacement, [n])`: the new string and how many it
  replaced. The replacement is a string with `%1`, a table, or a function.
- `string.join(separator, c)`: joins strings only.
- `string.rep(s, n, [separator])`, `string.reverse(s)`, `string.len(s)`,
  `string.lower(s)`, `string.upper(s)`
- `string.format(format, ...)`: C's formats, such as `%5.2f` and `%q`.
- `string.byte(s, [i], [j])`, `string.char(...)`
- `string.pack(format, ...)`, `string.unpack(format, s, [i])`,
  `string.packsize(format)`, `string.dump(f, [strip])`

## table

For tables only, not lists. An insert at 0 puts a value first.

- `table.insert(t, [i], v)`, `table.remove(t, [i])`: at the end by default.
- `table.concat(t, [separator], [i], [j])`: joins strings only, not numbers.
- `table.sort(t, [less])`: `less(a, b)` compares two. It isn't stable.
- `table.unpack(t, [i], [j])`, `table.pack(...)`: `pack` puts the count in `n`.
- `table.move(from, i, j, to, [target])`, `table.create(n, [m])`

## math

- `math.random([m], [n])`: an integer from `m` to `n - 1`, one from 0 to
  `m - 1`, or a float from 0 up to 1. `math.randomseed([x], [y])`
- `math.floor(x)`, `math.ceil(x)`, `math.tointeger(x)`, `math.type(x)`,
  `math.abs(x)`, `math.max(x, ...)`, `math.min(x, ...)`
- `math.sqrt(x)`, `math.exp(x)`, `math.log(x, [base])`, `math.fmod(x, y)`,
  `math.modf(x)`, `math.frexp(x)`, `math.ldexp(m, e)`, `math.ult(a, b)`
- `math.sin(x)`, `math.cos(x)`, `math.tan(x)`, `math.asin(x)`, `math.acos(x)`,
  `math.atan(y, [x])`, `math.deg(x)`, `math.rad(x)`
- `math.pi`, `math.huge`, `math.maxinteger`, `math.mininteger`

## coroutine

- `coroutine.wrap(f)`: a function that resumes `f`, also for a `for` loop.
- `coroutine.create(f)`, `coroutine.resume(co, ...)`, `coroutine.yield(...)`,
  `coroutine.status(co)`, `coroutine.close([co])`, `coroutine.running()`,
  `coroutine.isyieldable([co])`

## utf8

Positions are bytes, from 0.

- `utf8.len(s, [i], [j], [lax])`, `utf8.codes(s, [lax])`, `utf8.char(...)`,
  `utf8.codepoint(s, [i], [j], [lax])`, `utf8.offset(s, n, [i])`,
  `utf8.charpattern`

## io and os

A function that fails returns `nil`, a message, and a number, so wrap it in
`assert`.

- `io.open(path, [mode])`: a file with `f:read(...)`, `f:write(...)`,
  `f:lines(...)`, `f:seek([whence], [offset])`, `f:flush()`,
  `f:setvbuf(mode, [size])`, and `f:close()`.
  `read` takes `"a"` for the rest, `"l"` for a line, or `"n"` for a number.
- `io.lines([path], ...)`, `io.read(...)`, `io.write(...)`, `io.stdin`,
  `io.stdout`, `io.stderr`, `io.input([file])`, `io.output([file])`,
  `io.close([file])`, `io.flush()`, `io.type(v)`, `io.tmpfile()`,
  `io.popen(command, [mode])`
- `os.time([fields])`, `os.date([format], [time])`, `os.clock()`,
  `os.difftime(a, b)`, `os.getenv(name)`, `os.exit([status], [close])`,
  `os.remove(path)`, `os.rename(from, to)`, `os.tmpname()`,
  `os.execute([command])`, `os.setlocale([locale], [category])`

`debug` and `package` hold what Lua 5.5's do, with locals and upvalues from 0.
`debug.traceback([message])` is the one to know.

## Example

```lua
local path = os.tmpname()
local file = assert(io.open(path, "w"))
file:write("name=Ada\n", "born = 1815\n", "# a comment\n")
file:close()

local fields = {}
for line in io.lines(path) do
  local key, value = line:match("^(%w+)%s*=%s*(.*)$")
  if key then fields[key] = tonumber(value) or value end
end
os.remove(path)

local keys = []
for key in pairs(fields) do keys:append(key) end
keys:sort()
for key in keys do print(f"{key:<6}{fields[key]!r}") end
print(("a-b-c"):gsub("-", "+"))
print(("moonlight"):find("light"), ("moonlight"):sub(("moonlight"):find("li")))
print(set(["a", "b"]) & set(["b", "c"]), [1, 2] + [3], (1, 2) in [(1, 2)])
```

```text
born  1815
name  "Ada"
a+b+c	2
4	li
set(["b"])	[1, 2, 3]	true
```
