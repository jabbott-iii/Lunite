# Lunite

`--` starts a comment; `-->` shows what a line prints. `print(a, b)` puts a tab between values.

```text
fn mean(xs, digits = 2): -- digits is optional
    if #xs == 0: return nil -- # is length
    "{xs.sum() / #xs:.{digits}f}" -- the last expression is the result
double = fn(x) x * 2 -- a function without a name holds one expression
print(mean([1, 2, 4]), double(4)) --> 2.33  8
```

## Grammar

```text
stat: a, b = e, e | p += e | fn f(params): body | type T(params): methods | for a, b in e: body | while e: body | return e | break | continue | nonlocal x | global x | e | block
block: if e: body else if e: body else: body | match e: arms | try: body catch x: body
arm: pattern, pattern if e => body
e: fn(params) e | e if e else e
a: x | (a, b) | {x, y}
params: a, b = e, ...rest
body: stat; stat | indented lines
```

- A line break or `;` ends a statement. A line that starts with an operator or `.` continues the one before. Each `else` and `catch` starts a line.
- Assigning makes a local of the whole function. To assign an outer function's variable, declare `nonlocal x` first.
- A block can also be the whole right side of `=` or `return`, but no smaller part of an expression.
- A function that ends with an assignment or a loop returns nil.
- nil, false, 0, "", and empty collections are false. Use `and`, `or`, `not`, `!=`, `in`, `not in`, `is`, `0 <= x < n`.
- Positions start at 0. Ranges and slices stop before their end.
- `/` gives a float, `//` floors, `**` is power, `^` is xor. `+` joins strings but never converts: write `"{n}"`.
- Errors: a wrong number of arguments, an index past the end, a field that a value lacks (a map gives nil).
- There is no inheritance, no named argument, no `++`. `m = require("name")` gives the last value of the module `name`.

## Values

```text
s = "a {1 + 1} \{x}" -- { } holds an expression, \{ is a brace
raw = r"\d{2}" -- no fields, no escapes; """ spans lines
xs = [3, 1, 2]
p = (1, 2) -- a tuple can't change, and can be a key
m = {name: "Ada", [p]: 7} -- a bare key is text, [k] a value
m.age = 36; m.name = nil -- nil removes a key
print(s, xs[-1], xs[1:], m[p], #m, m.zip ?? "none") --> a 2 {x}  2  [1, 2]  7  2  none
print(set([1, 1]), [x * x for x in xs if x > 1], {[x]: 0 for x in 0..2}) --> set([1])  [9, 4]  {0: 0, 1: 0}
```

Maps keep the order of their keys. `==` compares lists by content, maps by identity. `a ?? b` is b when a is nil. `a?.b` and `a?[i]` are nil when a is nil or has no position i. `e?` returns nil from the function when e is nil.

## Control

```text
for i in 0..3:
    if i == 1: continue
    print(i) --> 0
--> 2
for i, {n} in [{n: "a"}].enum(): print(i, n) --> 0  a
for k, v in {a: 1}: print(k, v) --> a  1
fn area(shape): match shape:
    {kind: "square", side} => side ** 2
    (w, h) if w > 0 => w * h
    0, nil => 0
    other => error("bad shape {other}") -- no match is an error too
print(area({kind: "square", side: 3}), area((2, 5))) --> 9  10
try: area("x")
catch e: print("caught {e}") --> caught demo.lit:11: bad shape x
```

## Types

```text
type Account(owner, balance = 0):
    fn deposit(n): balance += n; self -- fields and methods by name
    fn __lt(other): balance < other.balance -- also __add, __eq, __tostring
a = Account("Ada").deposit(5)
print(a, a.balance, a is Account, a < Account("Bo", 9)) --> Account("Ada", 5)  5  true  true
```

## Library

`x.f(a)` calls a method of x's type, or a function that x holds.

- List, tuple, set, map: `sum(f)`, `min(f)`, `max(f)`, `sort(f)`; f is optional, and gets key and value of a map. Sorting a map gives `(key, value)` tuples.
- List: `append(x)`, `extend(c)`, `insert(i, x)`, `pop(i)`, `remove(x)`, `index(x)`, `reverse()`, `enum()`, `tally()` (a map of counts). `sort` and `reverse` change the list and return it.
- Map: `keys()`, `values()`, `pop(k, default)`, `add(k, n)`, `copy()`.
- Set: `add(x)`, `discard(x)`, `union(s)`, `intersection(s)`, `difference(s)`.
- String: `split(sep)`, `trim()`, `replace(old, new)`, `upper()`, `lower()`, `sep.join(xs)`, `find_all(pattern)`. In a pattern, `%a` is a letter, `%d` a digit, `%s` a space.
- `range(a, b, step)`, `str(x)`, `tonumber(s)`, `type(x)`, `json(v)`, `json.parse(s)`.

```text
print("b a b".split().tally().sort(fn(w, n) (-n, w))[:1], json({a: [1, nil]})) --> [("b", 2)]  {"a":[1,null]}
```
