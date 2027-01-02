---
name: lunite
description: "Write, run, fix, and embed Lunite, a scripting language for Rust programs, whose files end in .lit. Use whenever you read or write a .lit file, run the lunite command, call the lunite crate from Rust, or work in a script crate, and when you port Lua or Python code to Lunite. Lunite looks like Lua with Python's operators, but some correct Lua and Python runs in it without an error and does something else."
license: MIT
compatibility: "Needs the lunite command, which Cargo builds from source with Rust 1.100 or later."
---

# Lunite

Lunite has Lua 5.5's statements with Python's operators, ranges, truth, and
collections. Your training holds little or no Lunite, so don't write it from
memory of Lua or Python. Follow this page, and run what you write.

The language still changes. Where this page and the installed command differ,
the command is right.

## Work in this order

1. Run `lunite --help`. If the command is missing, ask the user before you
   install it:

   ```bash
   cargo install --git https://github.com/jabbott-iii/Lunite lunite-cli --locked
   ```

2. Run `lunite primer` once, before your first script. It prints the language on
   one page, from the version that is installed.
3. Write the script, then run `lunite parse main.lit`. It reports the syntax
   errors and runs nothing.
4. Run it with `lunite run --sandbox main.lit`, which sets limits and gives the
   script no files and no shell. That leaves out `io`, most of `os`, and
   `require` of other files. Use `lunite run main.lit` only for a script that
   needs them and that you trust: it can reach every file and the shell. Even
   the sandbox isn't ready yet for code from someone you don't trust.
5. When it fails, read the line that starts with `= hint:`, which often says
   what to write. `lunite explain P0026` explains the code of a syntax error,
   and `lunite run --format json main.lit` gives errors as JSON.
6. Check results with `assert(value, "message")` in scripts directly in
   `tests/`, and run them all with `lunite test --instructions 100000000`, which
   stops an endless one. Each test runs in a state of its own, passes if it ends
   without an error, and shows what it printed only when it fails. A test can
   reach every file and the shell, so run only tests that you trust.

## Runs without an error, and does something else

With `s = "moon"`, `t = {10, 20, 30}`, and `n = 0`:

| Habit | Gives | Write | Gives |
| :- | :- | :- | :- |
| `s:sub(1, 2)` | `"o"` | `s:sub(0, 2)` | `"mo"` |
| `s[0]` | `nil` | `s:sub(0, 1)` | `"m"` |
| `t[1]` | `20` | `t[0]` | `10` |
| `t[#t]` | `nil` | `t[#t - 1]` | `30` |
| `n or 5` | `5` | `n if n is not nil else 5` | `0` |
| `1 if s:find("m") else 2` | `2` | `1 if s:find("m") is not nil else 2` | `1` |
| `2 ^ 3` | `1` | `2 ** 3` | `8` |
| `True` | `nil` | `true` | `true` |
| `20 in t` | `false` | `20 in list(t)` | `true` |
| `{1, 2} == {1, 2}` | `false` | `[1, 2] == [1, 2]` | `true` |
| `[[1], [2]]` | `"1], [2"` | `[ [1], [2] ]` | `[[1], [2]]` |

- Positions count from 0, and a range stops before its end. `for i = 0, #t do`
  visits every element, and `math.random(1, 7)` rolls a die.
- `0`, `""`, `{}`, and `[]` are false.
- A misspelled name is `nil`, with no error until the script uses it.
- Assigning makes a local of the whole function. To assign a variable of the
  function around it, or of the script, declare it with `nonlocal name` first.
- `error("why")` puts the file and line before the message, and
  `error("why", 0)` doesn't.
- `a, b = pair` puts a whole tuple in `a`. Write `a, b = pair:unpack()`.
- A line that starts with `(` can call the value that ends the line before it.
  End that line with `;`.

## Stops with an error

With `s`, `t`, and `n` as above, and `xs = ["a", "b"]`:

| Not | Write |
| :- | :- |
| `print(s .. "!")` | `print(s + "!")` |
| `print("n: " + n)` | `print(f"n: {n}")` |
| `print(s ~= "sun")` | `print(s != "sun")` |
| `n += 1` | `n = n + 1` |
| `print(len(xs))` | `print(#xs)` |
| `xs.append("c")` | `xs:append("c")` |
| `print(xs[0:1])` | `print(xs:slice(0, 1))` |
| `print(table.concat(xs, ","))` | `print((","):join(xs))` |
| `print(s:split("o"))` | `for part in s:gmatch("[^o]+") do print(part) end` |
| `if n == 0: print(n)` | `if n == 0 then print(n) end` |
| `for i in range(3): print(i)` | `for i = 0, 3 do print(i) end` |
| `for v in t do print(v) end` | `for i, v in ipairs(t) do print(v) end` |
| `ys = [v + "!" for v in xs]` | `ys = [] for v in xs do ys:append(v + "!") end` |
| `def f(v): return v` | `function f(v) return v end` |
| `function string.f(v) return v end` | `function f(v) return v end` |
| `try: error("no")` | `ok, err = pcall(error, "no")` |

There is no `class`, `continue`, `import`, default argument, or argument passed
by name.

## A whole script

It shows a type with methods, a list, a table with string keys, splitting and
trimming text, catching an error, sorting by a key, and formatting.

```lua
Account = {}
Account.__index = Account

function Account.new(name)
  return setmetatable({name = name, total = 0, items = []}, Account)
end

function Account:add(item, price)
  self.total = self.total + price
  self.items:append(item)
end

function parse(line)
  local parts = []
  for part in (line + ","):gmatch("([^,]*),") do
    parts:append(part:match("^%s*(.-)%s*$"))
  end
  if #parts != 3 then error(f"expected 3 fields, got {#parts}") end
  return parts:unpack()
end

accounts, skipped = {}, 0

function read(line)
  nonlocal skipped
  ok, name, item, price = pcall(parse, line)
  if not ok then
    skipped = skipped + 1
    print(name)
    return
  end
  if name not in accounts then accounts[name] = Account.new(name) end
  accounts[name]:add(item, tonumber(price))
end

for line in ["ada, lamp, 30", "bo, map, 12.5", "ada, clock, 45", "oops"] do
  read(line)
end

ranked = []
for name, account in pairs(accounts) do ranked:append(account) end
ranked:sort(function(account) return account.total end, true)
for a in ranked do
  print(f"{a.name:<5}{a.total:>7.2f}  {(', '):join(a.items)}")
end
print(f"skipped {skipped}")
```

```text
main.lit:18: expected 3 fields, got 1
ada    75.00  lamp, clock
bo     12.50  map
skipped 1
```

## Read more only when you need it

- Before you call a library function that isn't on this page or in the primer:
  [references/library.md](references/library.md), every function with its
  arguments. There is no `split`, `strip`, JSON, or regular expression.
- To run Lunite from Rust: [references/embedding.md](references/embedding.md).
- To share modules between projects: `lunite new <path>` makes a script crate,
  and the
  [package guide](https://raw.githubusercontent.com/jabbott-iii/Lunite/main/docs/specs/package.md)
  describes one.
- For a question none of these answers:
  [the language](https://raw.githubusercontent.com/jabbott-iii/Lunite/main/docs/specs/language.md),
  as its differences from Lua 5.5.
