# Lunite

Lunite is Lua 5.5 with Python's operators, positions, ranges, truth, f-strings, and collections. What this page doesn't mention works as in Lua. `-->` shows what a line prints; `print(a, b)` puts a tab between values.

```lua
function mean(xs, digits)
  digits = 2 if digits is nil else digits
  if #xs == 0 then return nil end
  total = 0
  for x in xs do total = total + x end
  return f"{total / #xs:.{digits}f}"
end
print(mean([1, 2, 4]), mean([])) --> 2.33  nil
```

## Syntax

- Operators: `!=`, `//` floors, `/` gives a float, `**` is power, `^` is xor, `a if c else b`, `0 <= x < n`, `in`, `not in`, `is nil`, `is not nil`. `+` joins strings, lists, and tuples; there is no `..`.
- Nothing converts between strings and numbers: use `tostring(n)`, `tonumber(s)`, or `f"{n}"`.
- nil, false, 0, "", and an empty table, list, tuple, or set are false. A table with a metatable is true.
- Positions start at 0, and ranges stop before their end: `for i = 0, #xs do`, `s:sub(0, 3)`. `s:sub(i, i + 1)` is one character. In a string or a list, a negative position counts from the end.
- Assigning a name, or `function f()`, makes a local of the whole function around it, or of the script. To assign a variable of an outer function or of the script, declare `nonlocal x` first.
- There is no `+=`, `continue`, `class`, `try`, comprehension, slice in brackets, default argument, or named argument. A missing argument is nil. A function that ends without `return` gives no value, so `xs:append(f())` is then an error: end it with `return nil`.
- A line that starts with `(` or `[` continues the one before: end that one with `;`. `[[` starts a long string: write `[ [1], [2] ]`.

```lua
sum, odd = 0, []
function add(n)
  nonlocal sum
  sum = sum + n
end
for i = 0, 4 do
  if i % 2 == 0 then goto continue end
  odd:append(i)
  add(i)
  ::continue::
end
print(sum, odd, 1 in odd, "yes" if sum > 3 else "no") --> 4  [1, 3]  true  yes
```

## Values

- `[1, 2]` is a list, `(1, 2)` a tuple, which can't change and can be a key, and `set([1, 2])` a set. `{a = 1, [k] = 2}` is a table, for maps and objects. `==` compares tables by identity, and the others by content.
- `for x in xs do` visits a list, a tuple, or a set. `for i, x in ipairs(xs) do` counts from 0. `for k, v in pairs(t) do` visits a table, in no fixed order.
- `k in t` looks for a table's key, and `t[k] = nil` removes it. `#t` counts only the keys 0, 1, 2, and so on.
- A list can hold nil. Reading past its end is an error.

```lua
xs = [3, 1, 2]
p = (1, "b")
m = {name = "Ada", [p] = 7}
n, letter = p:unpack()
xs:sort()
print(xs, xs[-1], xs:slice(1), m[p], m.age, letter) --> [1, 2, 3]  3  [2, 3]  7  nil  b
```

## Errors and classes

`error("text")` raises an error. `ok, e = pcall(f, x)` gives true and the results of `f(x)`, or false and the error.

```lua
Account = {}
Account.__index = Account
setmetatable(Account, {__call = function(_, owner)
  return setmetatable({owner = owner, balance = 0}, Account)
end})
function Account:deposit(n)
  if n < 1 then error(f"bad amount: {n}") end
  self.balance = self.balance + n
end
a = Account("Ada")
a:deposit(5)
print(a.balance, pcall(a.deposit, a, 0)) --> 5  false  demo.lit:7: bad amount: 0
```

## Library

A method call has a `:`.

- List: `append(x)`, `extend(c)`, `insert(i, x)`, `pop(i)`, `remove(x)`, `index(x)`, `count(x)`, `sort(key, reverse)`, `reverse()`, `slice(i, j)`, `copy()`, `unpack()`. `sort` and `reverse` change the list and return nothing. `key` gets one value; to sort by two things, return a tuple.
- Set: `add(x)`, `discard(x)`, and the operators `|`, `&`, `-`, `<=`. `list(s)` gives its values.
- String: `sub(i, j)`, `find(p, start, plain)`, `match(p, start)`, `gmatch(p)`, `gsub(p, r)`, `rep(n)`, `upper()`, `lower()`, and `(", "):join(xs)`, for strings only. There is no `split`. Patterns are Lua's.
- `type(x)` also gives "list", "tuple", and "set". `math`, `table`, `utf8`, and `coroutine` are Lua's.

```lua
words = []
for word in ("b a b"):gmatch("%S+") do words:append(word) end
key, value = ("size = 10"):match("^(%w+)%s*=%s*(.*)$")
print(words, key, tonumber(value) + 1, f"[{key:>6}]", math.max(1, 2)) --> ["b", "a", "b"]  size  11  [  size]  2
```
