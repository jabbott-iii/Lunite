# Subsystem: the dense syntax

This is the grammar of the syntax that ADR-0094 plans in place of the one in
[`language.md`](language.md), a dense one made of constructs that models know, and the design of the
library that goes with it. Coding agents are its readers and writers (ADR-0093: Lunite is a language
for AI coding agents), so each choice is judged by the tokens it costs and the mistakes it causes. A
token is a piece of text that a language model reads or writes as one unit.

**No crate reads this syntax yet.** M17.4 to M17.7 build it, and M17.8 moves it into `language.md`
and deletes this document. Until then, a [translator to today's
syntax](../../experiments/dense/README.md) runs programs in it. The text describes the language in
the present tense, as it will be after those tasks.

In M17.3's [test on seven models](../../experiments/tasks/README.md), each one did the tasks for
less in Python than in this syntax. On 2026-12-27 the owner chose to go on with it all the same
(ADR-0106: Lunite keeps the dense syntax). That record also settles the details that were still
open, and this document holds them.

- What this document doesn't mention stays as [`language.md`](language.md) says: the values, truth,
  the meaning of each operator, positions from 0, ranges that stop before their end, scoping, and
  the strict checks.
- ADR-0094 left many details open. [Choices for the owner](#choices-for-the-owner) numbers each one
  and says how it is settled here, and what else it could be.
- A model learns the language from [`experiments/reference.md`](../../experiments/reference.md), a
  page of at most 1,500 tokens, and not from this document. That page is the one that the models of
  the test read, so it still calls `sum`, `min`, and `max` methods. M17.9 writes the final one.

## Why this design

ADR-0094 gives the direction: leave out ceremony, keep words, and use constructs that models already
write. Four rules settled the rest, in this order:

1. **A mistake is an error, not a wrong result.** An agent fixes what it is told about. A program
   that prints the wrong answer costs far more than one that stops, so a form that two popular
   languages read differently is refused, or gets the meaning that can't surprise.
2. **A construct has the form that models know best,** and among forms known equally well, the one
   with the fewest tokens.
3. **There is one way to write each thing.** Every extra form costs tokens in the reference.
4. **When in doubt, refuse.** A form refused today can be allowed later without changing any
   program. A form allowed today can't be taken back.

The cost is that a model's first guess is sometimes refused. The [answers of M17.3's
test](../../experiments/tasks/README.md) hold each such guess, and M17.10 then allows it or gives it
an error that says what to write.

## Reading the grammar

The notation is that of §9 of the Lua 5.5 Reference Manual: `[x]` is optional, `{x}` repeats zero or
more times, `|` separates alternatives, and quoted text stands for itself. Each group of rules comes
with an example. In an example, `-->` starts a comment that gives what the line prints, with two
spaces between values, and `-- error:` gives the message that stops it.

`Name`, `Number`, and `String` are tokens, and `newline` is a line break that
[ends a statement](#where-a-statement-ends).

## Tokens

- **Comments** start with `--` and run to the end of the line. `#` is the length operator and `//`
  is floor division, so neither can start a comment. Block comments, `--[[ … ]]`, are gone.
- **Names** are Lua's: letters, digits, and `_`, not starting with a digit.
- **Reserved words:** `and`, `break`, `catch`, `continue`, `else`, `false`, `fn`, `for`, `global`,
  `if`, `in`, `is`, `match`, `nil`, `nonlocal`, `not`, `or`, `return`, `true`, `try`, and `while`.
  After `.` or `?.`, and before the `:` of a map's key, any of them is an ordinary name, so
  `{in: 1, match: 2}` and `m.in` work.
- `type` is a name too. It starts a declaration only at the start of a statement and followed by a
  name, so `type(x)` stays a call.
- **Numbers** are Lua's, but a decimal point needs a digit on both sides: `0.5`, not `.5`, and
  `1.0`, not `1.`. So `0..4` is a range.

```text
m = {in: 1, match: 2}   -- a reserved word is a name before `:` and after `.`
print(m.in + m.match, 0xff, 2.5e3, type(m))  --> 3  255  2500.0  map
```

### Strings

`"…"` and `'…'` mean the same, and both interpolate: each `{…}` in a string holds an expression,
whose value the string gets as text.

```text
field ::= '{' exp ['='] ['!r'] [':' spec] '}'
spec  ::= {a character other than '{' or '}' | field}
```

```text
name, n, price = "Ada", 3, 2.5
print("{name} has {n} items at {price:.2f}")   --> Ada has 3 items at 2.50
print("[{n:>4}] {n=} {name!r}")                --> [   3] n=3 "Ada"
print("\{n} is {n}")                           --> {n} is 3
print(r"\d{2,3}", 'it is "{n + 1}"')           --> \d{2,3}  it is "4"
print("""
one
two""")                                        --> one
                                               --> two
```

- **`\{` writes a `{`.** A `}` outside a field needs no escape. `\}` is accepted, and writes `}`.
- The other escapes are Lua's, such as `\n`, `\t`, `\\`, `\"`, and `\u{e9}`.
- A field keeps today's `=`, `!r`, and format spec, such as `:.2f` and `:>8`
  ([`stdlib.md`](stdlib.md#formatted-strings)). A `:` outside brackets always starts the spec,
  because `:` no longer calls a method. `!s` is gone, since it changes nothing.
- A field may hold any expression, a string with the same quotation marks included.
- An empty field, as in `"{}"`, is an error, and so is a field that holds only a string. Otherwise
  the JSON in `'{"a":5}'` would be the text `a` in five columns. JSON in a script needs `\{`, or the
  raw form.
- **`r"…"` is raw:** it has no fields and no escapes, so it suits patterns, JSON, and Windows paths.
  It can't hold its own quote.
- **`"""…"""` spans lines,** and so do `'''…'''` and the raw forms, `r"""…"""` and `r'''…'''`. A
  line break right after the opening quotes is left out. A string in single quotation marks or one
  pair of double ones ends on its line, though a field in it may span lines. Lua's `[[ … ]]` is
  gone, so `[[1, 2], [3]]` is a list of lists.
- There is no `f` before a string. `f"…"` is an error, whose hint says to drop the `f`.
- `string.format`'s `%q` and a field's `!r` write each `{` in a string as `\{`, so the text they
  write still reads back as the same string.

### Where a statement ends

A line break ends a statement, and so does `;`. A line break is ignored where the statement can't be
over:

- inside `(`, `[`, or the `{` of a map, up to the closing bracket;
- after a token that can't end a statement, such as a binary operator, a `,`, or `=`;
- before a line that starts with a token that can't start a statement: `.name`, `?.name`, `?[`,
  `else`, `catch`, `and`, `or`, `in`, `is`, `not in`, a `,`, or any binary operator other than `-`;
- before a line that starts with `-` and a space. `-x`, without the space, starts a new statement,
  so a function can end with a line that holds only `-1`.

```text
total = 10
  + 5
  - 3                          -- goes on: `-` has a space after it
label = "a,b"
  .upper()
  .split(",")
print(total, label)            --> 12  ["A", "B"]
fn find(xs, x) {
  for i, y in xs.enum() { if y == x { return i } }
  -1                           -- a new statement: `-1` has no space
}
print(find([5, 6], 6), find([5, 6], 7))   --> 1  -1
```

- A line that starts with `(`, `[`, or `{` starts a new statement, because a function often ends
  with a tuple, a list, or a map on a line of its own. The `(` of a call and the `[` of an index
  stay on the line of the value before them.
- The `{` that opens a body stays on the line of its header, as in Go.

### Which `{` opens a body

A `{` opens a body right after:

- the parameters of `fn`, or the type it returns;
- the expression of `if`, `while`, `for`, or `match`;
- `try`, `catch`, or the name after `catch`;
- the `else` of an `if` with bodies;
- the `=>` of an arm;
- the fields of a `type`.

Anywhere else, a `{` opens a map, the start of a statement included, because no body stands on its
own. A function whose result is a map puts the map in parentheses, as in JavaScript, or on a line of
its own. `fn() {}` has an empty body, so it returns `nil`.

```text
point = fn(x, y) ({x: x, y: y})
fn counts() {
  {seen: 0, kept: 0}           -- a map, the function's result
}
print(point(1, 2).y, counts().kept)   --> 2  0
if {} == nil { print("no") } else { print("a map is not nil") }  --> a map is not nil
```

## Statements

```text
chunk ::= [stats]
block ::= '{' [stats] '}'
stats ::= [sep] stat {sep stat} [sep] | sep
sep   ::= (';' | newline) {';' | newline}
stat  ::= lhs {',' lhs} '=' exp {',' exp}
        | Name ':' type '=' exp
        | place compound exp
        | 'fn' Name [generics] params [':' type] body
        | typedecl
        | 'for' target {',' target} 'in' exp block
        | 'while' exp block
        | 'return' [exp {',' exp}]
        | 'break'
        | 'continue'
        | ('global' | 'nonlocal') Name {',' Name}
        | exp
compound ::= '+=' | '-=' | '*=' | '/=' | '//=' | '%=' | '**=' | '&=' | '|=' | '^=' | '<<=' | '>>='
         | '??='
lhs   ::= place | '(' lhs ',' lhs {',' lhs} ')' | '{' Name {',' Name} [','] '}'
place ::= Name | suffixed '.' Name | suffixed '[' exp ']'
```

```text
x = 5; y = x * 2
x, y = y, x                    -- every value is read before any is stored
x += 1
seen = {}
seen.a ??= 0                   -- stores only when `seen.a` is nil
seen["b"] = 1
print(x, y, seen.a, seen["b"])  --> 11  5  0  1
while x > 8 {
  x -= 1
  if x == 9 { continue }
  if x < 9 { break }
}
print(x)                       --> 8
n = 7
n -= 1; n *= 5; n //= 4; n **= 2; n %= 30; n <<= 2; n |= 3; n &= 14; n ^= 5; n >>= 1; n /= 2
print(n)                       --> 2.5
```

- **An assignment makes a local of the whole function,** as today
  ([Scoping](language.md#scoping-adr-0025)). `local` is gone.
- **An assignment has no value.** `if x = 5 { … }` and `a = b = 0` are syntax errors.
- `return`, `break`, and `continue` are the last statement of their body, so code after one is an
  error, not code that never runs.
- `a.b ??= e` evaluates `e` only when `a.b` is `nil`. Each other compound assignment works as
  [`language.md`](language.md#compound-assignment-adr-0023) says.
- An expression is a statement of its own when it can do something: a call, an `if`, a `match`, a
  `try`, `e?`, or an `and`, `or`, or `??` with one of these on its right. Any other, such as
  `x + 1`, is an error unless it ends a body that gives a value, which a loop's doesn't. So a value
  that a line break cut off never disappears in silence.

### An outer function's variables

```text
count = 0
fn bump() {
  nonlocal count               -- without this, `count` would be a local of `bump`
  global last                  -- a variable that every chunk of the state can read
  count += 1
  last = count
}
bump(); bump()
print(count, last)             --> 2  2
```

`nonlocal` declares that a name is the variable of an enclosing function, and `global` that it is a
global, as today. They are needed only to assign. Reading an outer variable needs no declaration.

A rule without a declaration, where an assignment reuses an outer variable of the same name, would
save four tokens each time. It would also let a function overwrite the script's variables by
accident. In two of the six saved programs, a function and the script around it both assign the same
name, such as `totals`.

## Functions

```text
body     ::= block | exp
params   ::= '(' [param {',' param} [',']] ')'
param    ::= target [':' type] ['=' exp] | '...' Name [':' type]
target   ::= Name | '(' target ',' target {',' target} ')' | '{' Name {',' Name} [','] '}'
```

```text
fn area(w, h = w) w * h        -- the body may be one expression
fn stats(...xs) {
  if #xs == 0 { return nil }
  low, high = math.min(...xs), math.max(...xs)
  (low, high)                  -- the last expression is the result
}
double = fn(n) n * 2
norm = fn((x, y)) x ** 2 + y ** 2       -- takes a tuple apart
greet = fn({name, title}) "{title ?? "Dr."} {name}"
print(area(3), area(3, 2), stats(4, 1, 9), double(4))   --> 9  6  (1, 9)  8
print(norm((3, 4)), greet({name: "Ada"}))               --> 25  Dr. Ada
```

- **The result of a function is the value of its last statement:** of the last expression, or of the
  branch that ran when the last statement is an `if`, a `match`, or a `try`. A body that ends with
  any other statement, such as an assignment or a loop, returns `nil`. `return` leaves early.
- **A chunk works the same way,** so a module ends with the map of what it exports.
- **A function gives one value.** `return a, b` returns the tuple `(a, b)`.
- **A default stands in for an argument that is missing or `nil`.** It is evaluated at each such
  call, after the parameters before it, which it may read. So `items = {}` gives each call a map of
  its own. A parameter without a default can't follow one that has one.
- A missing argument without a default is an error, and so is an extra one
  ([Arity enforcement](language.md#arity-enforcement)). `b = nil` marks an optional parameter, and
  today's `b?` is gone.
- `...xs` comes last, and gathers the other arguments in a new list. In a call, `...xs` passes each
  element of a list or a tuple as an argument.
- A chunk's own arguments are the list `args`. A script's are the words after its name, so `args[0]`
  is the first.

### Library functions with several results

Some functions of today's library give several results, such as `pcall`, `string.find`, and
`math.modf`. In an expression, a call gives only the first. In `a, b = f()`, a function with several
results fills the names in order, with `nil` for each name that is left over. A `for` keeps them all
too, so `for k, v in pairs(t)` still works.

```text
whole = math.modf(3.5)
whole, part = math.modf(3.5)
start, stop = "hello".find("l")
print(whole, part, start, stop)         --> 3  0.5  2  3
print("aXbX".gsub("X", "-"))            --> a-b-
for word in "to be".gmatch("%a+") { print(word) }   --> to
                                                    --> be
```

## Expressions

From the loosest binding to the tightest. The operators mean what
[`language.md`](language.md#operators-adr-0023) says, and `??` and `..` are new:

| Level | Operators | Grouping |
| :- | :- | :- |
| 1 | `x if c else y`, `fn(…) …` | Right to left |
| 2 | `or` | Left to right |
| 3 | `and` | Left to right |
| 4 | `not` | |
| 5 | `in`, `not in`, `is`, `is not`, `<`, `<=`, `>`, `>=`, `!=`, `==` | Chained |
| 6 | `??` | Right to left |
| 7 | `..` | None: `a..b..c` is an error |
| 8 | `\|` | Left to right |
| 9 | `^` | Left to right |
| 10 | `&` | Left to right |
| 11 | `<<`, `>>` | Left to right |
| 12 | `+`, `-` | Left to right |
| 13 | `*`, `/`, `//`, `%` | Left to right |
| 14 | unary `-`, `~`, `#` | |
| 15 | `**` | Right to left |
| 16 | `.`, `?.`, `[ ]`, `?[ ]`, `( )`, and `?` after a value | Left to right |

```text
exp        ::= 'fn' params [':' type] body | orexp ['if' orexp 'else' exp]
orexp      ::= andexp {'or' andexp}
andexp     ::= notexp {'and' notexp}
notexp     ::= 'not' notexp | comparison
comparison ::= coalesce {compop coalesce}
compop     ::= '<' | '<=' | '>' | '>=' | '==' | '!=' | 'in' | 'not' 'in' | 'is' | 'is' 'not'
coalesce   ::= range ['??' coalesce]
range      ::= bitor ['..' bitor]
bitor      ::= bitxor {'|' bitxor}
bitxor     ::= bitand {'^' bitand}
bitand     ::= shift {'&' shift}
shift      ::= sum {('<<' | '>>') sum}
sum        ::= term {('+' | '-') term}
term       ::= unary {('*' | '/' | '//' | '%') unary}
unary      ::= ('-' | '~' | '#') unary | power
power      ::= simple ['**' unary]
simple     ::= 'nil' | 'true' | 'false' | Number | ifexp | matchexp | tryexp | suffixed
suffixed   ::= primary {suffix}
primary    ::= Name | String | '(' exp ')' | tuple | list | map
suffix     ::= ('.' | '?.') Name | ('[' | '?[') exp ']' | '[' slice ']' | '(' [args] ')' | '?'
slice      ::= [exp] ':' [exp] [':' [exp]]
args       ::= arg {',' arg} [',']
arg        ::= exp | '...' exp
```

```text
n = 7
print("odd" if n % 2 else "even", 0 <= n < 10, not n == 7)   --> odd  true  false
print(2 ** 3 ** 2, -2 ** 2, 7 // 2, 7 / 2, #"abc")           --> 512  -4  3  3.5  3
print(6 ^ 3, 6 | 3, 6 & 3, 1 << 4, 16 >> 2, ~0)              --> 5  7  2  16  4  -1
print(n > 9 or n >= 7 and n is not nil, 3 not in [1, 2])     --> true  true
print({a: 1}.a, [3, 1].sort()[0], (1, 2)[1], "a-b".split("-"))   --> 1  1  2  ["a", "b"]
m = {}
print(m.size ?? 3 == 3, n in 0..7, n in 0..8)                --> true  false  true
```

- **`??` binds tighter than a comparison,** as in Swift and Kotlin, so `a ?? 0 == 3` is
  `(a ?? 0) == 3`. JavaScript groups it the other way, where nobody wants the result, and code
  written for JavaScript puts the parentheses that make both readings agree.
- A string, a list, a tuple, and a map literal take a suffix without parentheses, as `",".join(xs)`
  does. A number, `nil`, `true`, `false`, and an `fn` don't.
- Unary `+` is gone, so a line that starts with `+` always goes on from the line before.
- A call needs its parentheses. `f "x"` and `f {…}`, which Lua allows, are errors.

### Indexes and slices

`x[i]` reads one element of a list, a tuple, or a string, and `x[i:j:k]` a slice, both as in Python:
a negative position counts back from the end, a slice stops before `j` and is cut to fit, and each
part may be left out. A slice of a list is a new list, of a tuple a tuple, and of a string a string.

```text
xs = [10, 20, 30, 40]
print(xs[-1], xs[1:3], xs[:2], xs[::-1])     --> 40  [20, 30]  [10, 20]  [40, 30, 20, 10]
s = "Lunite"
print(s[0], s[-3:], s[1:4])                  --> L  ite  uni
print(xs[4])                                 -- error: list index out of range
```

- A string's positions count bytes, as today, so `s[i]` is a string of one byte. `s[i]` past the end
  raises `string index out of range`.
- A slice can't be assigned to.

### `.`: fields and calls

`x.name`, without a call, reads a field:

| `x` is | `x.name` gives |
| :- | :- |
| A map | The value of the key `"name"`, or `nil`. It never gives a method |
| An instance of a type | The field `name`. Any other name is an error |
| A library, or a module's map | What it holds under `name`, or `nil` |
| A type | The method `name`, as a function whose first argument is the instance |
| Anything else | An error, such as `a list has no field 'length'` |

`x.name(…)` calls the first of these that exists:

1. **A function that `x` itself holds** under `name`, with the arguments alone. So `math.max(1, 2)`
   works, as do a module's functions and a map of functions.
2. **The method `name` of `x`'s type,** with `x` before the arguments. Every map has the methods of
   [the library](#the-denser-library), as a list has a list's.
3. Neither: an error, such as `a list has no method 'push'`.

```text
stack = [1, 2]
stack.append(3)                          -- a list's method, which gets `stack`
api = {get: fn(k) "got {k}", keys: 7}
print(api.get("a"), stack, math.max(1, 2))   --> got a  [1, 2, 3]  2
print(api.keys, {a: 1}.keys(), list.pop(stack))   --> 7  ["a"]  3
print({a: 1, keys: 2}.keys())            --> ["a", "keys"]
print(stack.length)                      -- error: a list has no field 'length'
```

- **A key named like a method:** a map's own function wins in a call, and any other value under that
  key doesn't hide the method. So `m.keys()` works on a map read from JSON that has a key `keys`. A
  map whose keys come from outside and whose values are functions is the one unsafe case. For it,
  `map.keys(m)` always calls the library's function.
- A function held under a name found through a metatable's `__index` counts as a method, so a host's
  userdata work as today.
- The value before the `.` is evaluated once, then the function is found, then the arguments are
  evaluated, from left to right.

### `nil`: `??`, `?.`, `?[ ]`, and `?`

```text
user = {name: "Ada", tags: ["x"]}
print(user.email ?? "none", user.address?.city)   --> none  nil
print(user.tags?[0], user.tags?[5], user.phones?[0])   --> x  nil  nil
fn first_tag(u) {
  tags = u.tags?                         -- returns nil from the function when it is nil
  tags[0]
}
print(first_tag(user), first_tag({}))    --> x  nil
```

- **`a ?? b`** is `a`, unless `a` is `nil`. Only then is `b` evaluated. `0`, `""`, and `false` are
  kept, where `a or b` would replace them.
- **`a?.b`** and `a?.f(x)` are `nil` when `a` is `nil`. The rest of the chain is then skipped, as in
  JavaScript, so `a?.b.c` needs one `?`.
- **`a?[i]`** is `nil` when `a` is `nil`, and also when a list, a tuple, or a string has no position
  `i`. A negative position still counts back from the end.
- **`e?`** leaves the function with the result `nil` when `e` is `nil`, and otherwise is `e`, as
  Rust's `?` does for an `Option`. Outside a function it is an error, so that a script never stops
  halfway without a word.
- `a?.b = 1` is an error: an assignment that may not happen needs an `if`.

## Taking values apart

Several names, or a pattern in parentheses, take a list or a tuple apart by position. `{a, b}` reads
fields by name. Both work in an assignment, a `for`, a parameter, and a comprehension.

```text
x, y = (1, 2)
(a, b), c = (3, 4), 5
{name, age} = {name: "Ada", age: 36, id: 9}
print(x, y, a, b, c, name, age)          --> 1  2  3  4  5  Ada  36
for i, {name, age} in [{name: "Bo", age: 5}].enum() { print(i, name, age) }  --> 0  Bo  5
q, r = [1, 2, 3]                         -- error: expected 2 values, got 3
```

- With several names and one value on the right:
  - a list or a tuple must have as many elements as there are names;
  - any other value goes to the first name, and the others get `nil`, so
    `start, stop = s.find(p)` works when nothing is found.
- With several values on the right, there must be as many as there are names. The compiler checks
  it.
- `{a, b}` reads `x.a` and `x.b` of a map or an instance. A key that a map lacks gives `nil`. To
  give a value another name, write `n = x.name`.

## Loops, ranges, and comprehensions

```text
list    ::= '[' [exp {',' exp} [',']] ']' | '[' exp clauses ']'
tuple   ::= '(' ')' | '(' exp ',' [exp {',' exp} [',']] ')'
map     ::= '{' [entry {',' entry} [',']] '}' | '{' entry clauses '}'
entry   ::= key ':' exp
key     ::= Name | String | Number | '[' exp ']'
clauses ::= 'for' target {',' target} 'in' orexp {clause}
clause  ::= 'for' target {',' target} 'in' orexp | 'if' orexp
```

```text
for i in 0..3 { print(i) }               --> 0
                                         --> 1
                                         --> 2
for i in range(10, 0, -5) { print(i) }   --> 10
                                         --> 5
ages = {ann: 30, bob: 25}
for name in ages { print(name) }         --> ann
                                         --> bob
for name, age in ages { print(name, age) }   --> ann  30
                                             --> bob  25
print([x * y for x in 1..3 for y in 1..4 if x != y])   --> [2, 3, 2, 6]
print({[name]: age + 1 for name, age in ages if age > 26})   --> {ann: 31}
print([w + v for w in "ab" for k, v in {x: "1", y: "2"} if k == "y"])   --> ["a2", "b2"]
```

| `for … in` a | One name gets | Two or more names get |
| :- | :- | :- |
| List, tuple, or set | Each element | Each element, [taken apart](#taking-values-apart) |
| Map | Each key | Each key and its value |
| String | Each byte, as a string | An error |
| Range | Each integer | An error |
| Function | Each result, until it is `nil` | Each result, taken apart, or several results in order |

- **`a..b` is the integers from `a` up to and not including `b`.** It is empty when `b <= a`. As a
  value, it is the list of them. `for`, `in`, and a comprehension don't build the list.
- `range(a, b, step)` is Python's function, for another step. `range(b)` starts at 0.
- **A loop's variable can be assigned.** That changes it for the rest of the pass and not the loop,
  as in Python. Today the compiler refuses it.
- Each pass has its own variables, so a function made in a pass keeps that pass's values. The names
  that a `for`, a comprehension, a pattern, or a `catch` gives exist only in its body.
- A loop over a list sees elements added to it while it runs, and a loop over a map sees keys added
  to it. Removing the key of the current pass is safe.
- In a comprehension of a map, a bare name as the key, as in `{k: v for k, v in m}`, is an error: it
  would name the same key each time. The hint says to write `[k]`.
- There is no `repeat … until` and no loop with a label. `while true { … if done { break } }` does
  the first.

## `if`, `match`, and `try`

All three are expressions, so each gives a value: that of the last expression in the body that ran.

```text
ifexp    ::= 'if' exp block {'else' 'if' exp block} ['else' block]
matchexp ::= 'match' exp '{' [armsep] arm {armsep arm} [armsep] '}'
armsep   ::= ',' | sep
arm      ::= pattern {',' pattern} ['if' exp] '=>' result
result   ::= block | place '=' exp | place compound exp | 'return' [exp] | 'break' | 'continue'
           | exp
pattern  ::= Name | constant
           | '(' [pattern ',' [pattern {',' pattern} [',']]] ')'
           | '[' [pattern {',' pattern} [',']] ']'
           | '{' entrypat {',' entrypat} [','] '}'
           | Name {'.' Name} '(' [pattern {',' pattern} [',']] ')'
entrypat ::= Name [':' pattern]
constant ::= 'nil' | 'true' | 'false' | String | ['-'] Number ['..' ['-'] Number]
tryexp   ::= 'try' block 'catch' [Name] block
```

### `if`

```text
fn sign(n) {
  if n < 0 { "-" } else if n > 0 { "+" } else { "0" }
}
print(sign(-5), sign(0), "big" if 7 > 5 else "small")   --> -  0  big
print(if false { 1 })                    --> nil
```

- An `if` without an `else` gives `nil` when its condition is false.
- `x if c else y` is the shorter form, seven tokens against eleven, for two plain values.
  `lunite fmt` will write it in place of an `if` whose bodies each hold one short expression.

### `match`

```text
type Circle(r)
fn describe(v) match v {
  0 => "zero"
  1, 2 => "one or two"
  3..10 => "a few"
  n if math.type(n) == "integer" => "{n} of them"
  "" => "no text"
  (x, 0) => "on the axis at {x}"
  [first, _] => "a pair that starts with {first}"
  {kind: "error", message} => "failed: {message}"
  Circle(r) => "a circle of {r}"
  _ => "something else"
}
print(describe(2), describe(9), describe(50))   --> one or two  a few  50 of them
print(describe((4, 0)), describe(["a", 1]))   --> on the axis at 4  a pair that starts with a
print(describe({kind: "error", message: "full"}))   --> failed: full
print(describe(Circle(3)))                    --> a circle of 3
kind = fn(v) match v { nil => "nil", true, false => "flag", -1 => "minus one", _ => "other" }
print(kind(nil), kind(false), kind(-1), kind("x"))   --> nil  flag  minus one  other
shapes = {Circle: Circle}                -- a module's map, for example
fn total(events) {
  n, last, open = 0, nil, true
  for e in events {
    match e {
      ("add", x) => n += x
      ("say", x) => last = x
      ("skip", _) => continue
      ("end", 0) => break
      ("end", _) => return nil
      shapes.Circle(r) => {
        n += r
        open = false
      }
    }
  }
  (n, last, open)
}
print(total([("add", 2), ("say", "hi"), Circle(5), ("end", 0), ("add", 9)]))   --> (7, "hi", false)
print(total([("skip", 1), ("end", 1)]))  --> nil
print(match 5 { 1 => "one" })            -- error: no arm matches 5
```

| Pattern | Matches |
| :- | :- |
| `0`, `-1`, `"a"`, `true`, `nil` | A value equal to it |
| `3..10` | An integer in the range |
| `(p, q)` and `[p, q]` | A tuple, or a list, of that many elements that each match |
| `{key: p, other}` | A map or an instance that has each key, with a value other than `nil` that matches. `other` alone also names the value |
| `Circle(p)` | An instance of the type, whose fields match in the order the type declares them. Trailing fields may be left out |
| `name` | Anything, which it names. `_` matches anything and names nothing |

- The arms are tried in order. Commas give several patterns for one arm, which then can't name
  values, and `if` adds a condition.
- **A value that no arm matches is an error,** so a forgotten case doesn't become a silent `nil`.
  `_ => nil` allows it.
- A pattern is never the value of a variable: `limit => …` matches anything. An arm after one that
  matches anything is a compile error, which catches that mistake unless it is in the last arm.

### `try`

```text
fn load(text) {
  if text == "" { error("no text") }
  text.upper()
}
result = try { load("") } catch e { "failed: {e}" }
print(result)                            --> failed: demo.lit:2: no text
print(try { load("ok") } catch { nil })  --> OK
fn first_ok(texts) {
  for t in texts { try { return load(t) } catch { continue } }
}
print(first_ok(["", "b"]))               --> B
```

- `try` gives the value of its body. If an error stops the body, it gives the value of the `catch`
  body, where the name after `catch` holds the error's value: what `error` was given, with the
  script's name and the line before a string, as today. The example is a script named `demo.lit`.
- `return`, `break`, and `continue` inside either body act on the function or loop around the `try`.
- An error of a limit, and `os.exit`, can't be caught, as `pcall` can't catch them today.
- There is no `finally` and no `throw`: `error(value)` raises an error. A file closes as soon as
  nothing refers to it, because Lunite counts references.
- `pcall` and `xpcall` stay for the test of today's library. Once the denser library is built,
  `try` replaces them.

## Maps

`{key: value}` is a map, the one type that Lua's tables become. Its type is `"map"`.

```text
name = "id"
m = {name: "Ada", [name]: 7, "two words": 1, 3: "three", [(0, 1)]: true}
print(m.name, m.id, m["two words"], m[3], m[(0, 1)], #m)   --> Ada  7  1  three  true  5
m.name = nil                             -- removes the key
m.zone = "UTC"
print(m)   --> {id: 7, "two words": 1, 3: "three", [(0, 1)]: true, zone: "UTC"}
print("id" in m, m.missing, {} == {})    --> true  nil  false
```

- **A name before `:` is the key's text,** as in JavaScript. `[e]` is the value of `e`. A string or
  a number needs no brackets.
- `{a, b}` isn't a map. It is a set in Python and `{a: a, b: b}` in JavaScript, so it is an error
  that names both ways to write it: `{a: a, b: b}` and `set([a, b])`.
- **A map keeps the order in which its keys were added.** Giving a key a new value keeps its place.
  Removing it and adding it again puts it last. So a program prints the same on every run, where
  today the order changes with the hash seed. A set keeps its order in the same way.
- **`#m` is the number of keys.** Today it counts only the values at 0, 1, 2, and so on.
- A missing key gives `nil`, and assigning `nil` removes a key, so a map never holds `nil`.
- A map prints its keys and values, in a form that reads back when they do, and `{...}` where it
  holds itself.
  Today it prints as `table: #7`.
- `==` is true only for the same map, as today, where two lists are equal when their elements are.
- What may be a key doesn't change: not `nil`, NaN, a list, or a set.
- `list`, `tuple`, `set`, and `join` refuse a map, because its elements could be its keys or its
  pairs. `m.keys()` and `m.values()` say which.

## Types

```text
typedecl  ::= 'type' Name [generics] fields ['{' [sep] [method {sep method} [sep]] '}']
            | 'type' Name [generics] '=' type
fields    ::= '(' [fielddecl {',' fielddecl} [',']] ')'
fielddecl ::= Name [':' type] ['=' exp]
method    ::= 'fn' Name [generics] params [':' type] body
```

```text
type Vec(x, y = 0) {
  fn len() (x ** 2 + y ** 2) ** 0.5      -- `x` and `y` are the instance's fields
  fn scale(k) { x *= k; y *= k; self }
  fn longer(other) len() > other.len()   -- `len()` calls the instance's own method
  fn __add(other) Vec(x + other.x, y + other.y)
}
print(Vec, type(Vec))                             --> type Vec  type
v = Vec(3, 4)
print(v.len(), v.longer(Vec(1)), v + Vec(1, 1))   --> 5.0  true  Vec(4, 5)
v.scale(2)
v.x += 1
print(v, v is Vec, type(v), v == Vec(7, 8))       --> Vec(7, 8)  true  Vec  false
print([Vec(3, 4), Vec(1)].sort(Vec.len)[0])       --> Vec(1, 0)
print(v.z)                                        -- error: a Vec has no field 'z'
print(2 + v)                                  -- error: attempt to perform arithmetic on a Vec value
```

- `type Vec(x, y) { … }` makes the local `Vec`. Calling it makes an instance, with one argument for
  each field, under the rules for parameters, defaults included. A field that the caller doesn't
  pass gets a default, which may use the fields before it, as in
  `type Grid(w, h, cells = [0] * (w * h))`.
- **A type is a value too.** `type(Vec)` is `"type"`, and it prints as `type Vec`.
- **An instance has exactly the fields of its type,** at fixed places. Reading or assigning any
  other is an error, so a misspelled field never passes as `nil`. The error's hint says to name the
  field in the type's first line, as in `type Stack(items = [])`. Models that know Python assign
  `self.items` in an `__init__` instead, and `fn __init__` is an error with the same hint.
- **In a method, a field's name is the field and a method's name is the method,** to read, assign,
  and call. A parameter of the same name hides it, and `self.x` still reaches it. `self` is the
  instance. A field and a method can't have the same name.
- **There is no inheritance.** Two types with the same method can stand in for each other, and an
  instance can hold another in a field.
- **There are no static functions.** A plain function beside the type does the same, as in
  `fn origin() Vec(0, 0)`. `Vec.len` is the method as a function, so it can be given to `sort`.
- **To check that a value is an instance,** write `v is Vec`, or use the pattern `Vec(x, y)` in a
  `match`. `is` still means "the same object" when its right side isn't a type. `type(v)` is the
  type's name, as a string.
- **An instance prints as the call that makes it,** `Vec(7, 8)`, unless its type has `__tostring`.
- **Two instances are equal only when they are the same one,** unless the type has `__eq`. As a key,
  an instance is always found by which one it is.
- `v in x`, `#x`, `x[k]`, and `x(…)` are errors on an instance `x`, unless its type has
  `__contains`, `__len`, `__index`, or `__call`. A `for` over one is always an error: loop over one
  of its fields.
- **An operator asks only the type on its left,** so that `self` is always the instance: `v + 2`
  calls `__add`, and `2 + v` is an error. As today, `a > b` is `b < a`, so `v > 2` is an error too.
  `x in v` asks `v`. `==` asks the type on its left and then the one on its right, each with its own
  instance as `self`. A map's own metatable still answers from either side, as today.
- The metamethods a type can have are `__add`, `__sub`, `__mul`, `__div`, `__idiv`, `__mod`,
  `__pow`, `__unm`, `__band`, `__bor`, `__bxor`, `__bnot`, `__shl`, `__shr`, `__eq`, `__lt`, `__le`,
  `__len`, `__contains`, `__bool`, `__call`, `__index`, `__newindex`, `__tostring`, `__format`, and
  `__gc`. For an instance, `__index` and `__newindex` get only `x[k]`, never `x.name`.
- `next`, `pairs`, `rawget`, `rawset`, `rawlen`, and `setmetatable` refuse an instance, and
  `getmetatable` gives `nil` for one.
- A type's name, used inside its own methods, is the type of `self` and not a captured variable. So
  a type never refers to itself, and dropping it leaves no loop for the loop collector ([invariant 6
  of `language.md`](language.md#invariants)).

## Type annotations

M4.3 builds annotations after this syntax, so M17.3's test didn't use them. The types mean what
[`types.md`](types.md) says.

```text
generics ::= '<' Name {',' Name} '>'
type     ::= 'fn' '(' [type {',' type} [',']] ')' [':' type] | opttype {'|' opttype}
opttype  ::= basetype ['?']
basetype ::= 'nil' | 'true' | 'false' | String | Name {'.' Name} ['<' type {',' type} '>']
           | '{' Name ':' type {',' Name ':' type} [','] '}' | '(' type ')'
```

```text
type Row = {name: string, score: number?}
type Mode = "read" | "write" | true | false | nil
type Handler = (fn(string, list<Row>): nil) | json.Value
type Pair<A, B>(left: A, right: B) {
  fn swap(): Pair<B, A> Pair(right, left)
  fn with<C>(other: C): Pair<A, C> Pair(left, other)
}
total: number = 0
half = fn(x: number): number x / 2
fn best<T>(xs: list<T>, key: fn(T): number, least: number = 0): T? {
  max(xs, key)
}
fn names(rows: list<Row>): list<string> [r.name for r in rows]
fn sizes(m: map<string, list<Row>>): list<number> [#rows for rows in m.values()]
print(best([3, 9, 4], fn(n) -n), names([{name: "Ada"}]), sizes({a: []}))   --> 3  ["Ada"]  [0]
print(Pair(1, "a").swap(), Pair(1, 2).with(half(3)))     --> Pair("a", 1)  Pair(1, 1.5)
```

- An annotation follows a name in a parameter, a field, or an assignment, and `:` after the
  parameters gives the result's type, as in TypeScript and in today's design. `->` would cost one
  more token.
- `list<T>`, `set<T>`, `tuple<A, B>`, and `map<K, V>` give the types of elements. Today's `{T}` and
  `{[K]: V}` are gone.
- An annotation in an assignment needs a value: `total: number = 0`.
- A type that `|` joins puts a function type in parentheses. In a type, `>>` closes two lists of
  arguments.

## What is gone

| Today | In this syntax |
| :- | :- |
| `local x = 1` | `x = 1` |
| `local x <const> = 1` | `x = 1`. Nothing marks a constant |
| `local f <close> = open()` | `f = open()`. A value is dropped as soon as nothing refers to it |
| `function f(x) … end` | `fn f(x) { … }` |
| `x:method()` | `x.method()` |
| `f"…"`, `[[…]]` | `"…"`, `"""…"""` or `r"""…"""` |
| `{1, 2}`, `{[k] = v}` | `[1, 2]`, `{[k]: v}` |
| `for i = a, b do … end` | `for i in a..b { … }` |
| `for k, v in pairs(t) do … end` | `for k, v in t { … }` |
| `for i, x in ipairs(xs) do … end` | `for i, x in xs.enum() { … }` |
| `do … end`, `repeat … until c` | Nothing, `while true { … if c { break } }` |
| `goto continue`, and any other `goto` | `continue`, and nothing |
| `...`, `select`, `table.pack` | `...rest`, a list |
| `global x <const> = 1`, `global function f`, `global *` | `global x`, then `x = 1` or `fn f() { … }` |
| `setmetatable({}, {__index = Class})` | `type Class(…) { … }` |

**Metatables** have no syntax of their own. A type holds its metamethods, and `setmetatable` and
`getmetatable` stay as library functions, for a map with weak keys and for a host's needs. A map's
own metatable is asked before the methods that every map has.

- `setmetatable(m, meta)` reads `meta` once, so a later change to `meta` has no effect on `m`.
  `getmetatable(m)` still gives `meta` itself.
- An empty map with a metatable of its own counts as true, as today, unless `__bool` says otherwise.

## The denser library

A row that starts with a value and a `.` is a method of that value's type, so `xs.tally()` is
`list.tally(xs)`. The others are functions. What isn't listed stays as [`stdlib.md`](stdlib.md)
says, such as `append`, `join`, `upper`, and `math`. M17.7 builds these functions. `dense/`, the
first of the two dense forms of the [saved programs](../../experiments/programs/README.md), uses
only `str` and `enum` of them.

ADR-0094 names `sum`, `tally`, `sort`, slices, `enum`, and JSON. Another function is here only when
a saved program needs it, or when a common job would otherwise take a loop or a Lua pattern.

`k` is a function of one element, or of a key and its value for a map. It may take fewer parameters
than that, as any function that the library calls may (ADR-0087: the extra arguments are dropped).
The work is what each function counts against the instruction limit, before it starts wherever it
knows the size, and beside what the functions it calls count.

| Function | Result | Its own errors | Work |
| :- | :- | :- | :- |
| `str(v)` | The text of `v`, as `"{v}"` writes it. It replaces `tostring` | `'__tostring' must return a string` | 1 for each byte |
| `map(c = nil)` | A new map of the pairs in a list or a tuple, or a copy of a map. A key given twice keeps its first place and its last value | `element 2 is not a pair` | 1 for each pair |
| `range(a, b = nil, step = 1)` | The list of integers from `a` up to and not including `b`, or down to it for a negative step. With `a` alone, from 0 to `a` | `step is zero` | 1 for each integer |
| `xs.enum(start = 0)` | A list of the tuples `(position, element)`, counted from `start`, for a list or a tuple | | 1 for each element |
| `sum(c, k = nil)` | 0, plus each element of a list, a tuple, or a set, or what `k` gives for each | Those of `+` | 1 for each element |
| `min(c, k = nil)`, `max(c, k = nil)` | The element of `c` that is least or greatest, or for which `k` is, and the first of equals. For a map, the tuple `(key, value)`. `nil` when `c` is empty | Those of `<` | 1 for each element |
| `min(a, b, …)`, `max(a, b, …)` | The least or the greatest of two or more values, and the first of equals | Those of `<` | 1 for each value |
| `xs.tally()` | A map from each distinct element of a list or a tuple to how often it occurs, in the order each is first met | Those of a map's key, such as `unhashable type: 'list'` | 1 for each element |
| `xs.sort(k = nil, reverse = false)` | Sorts a list in place, and returns that list. Equal elements keep their order | Those of `<`, and `list modified during sort` | 1 for each element and each comparison |
| `c.sort(k = nil, reverse = false)` | For a tuple or a set, a new sorted list. For a map, a new list of the tuples `(key, value)`, sorted by `k(key, value)`, or by key | The same | The same |
| `xs.reverse()` | Reverses a list in place, and returns that list | | 1 for each element |
| `x[i]`, `x[i:j:k]` | As [Indexes and slices](#indexes-and-slices) says | `string index out of range`, `slice step is zero` | 1 for each element or byte copied |
| `m.keys()`, `m.values()` | A list of the keys, or of the values, in the map's order | | 1 for each key |
| `m.pop(key, default = nil)` | Removes `key` and returns its value, or `default` when it is missing | | 1 |
| `m.pop_first()` | Removes the key added first, and returns the tuple `(key, value)`, or `nil` when the map is empty | | 1 |
| `m.add(key, n)` | Adds `n` to the value of `key`, or to 0 when it is missing, and returns the sum | Those of `+` | 1 |
| `m.copy()` | A new map of the same keys and values | | 1 for each key |
| `s.split(sep = nil)` | A list of the parts of `s` between each `sep`, which is plain text and not a pattern. Without `sep`, the words between runs of white space, and no empty ones | `empty separator` | 1 for each byte |
| `s.trim()` | `s` without the white space at both ends | | 1 for each byte |
| `s.find_all(p)` | A list of every match of the pattern `p`: the match, or its capture, or a tuple of its captures when it has several. It is what `gmatch` gives, as a list, but a `^` that starts `p` holds it to the start of `s`, where `gmatch` reads a character | Those of `gmatch` | 1 for each byte, and what `gmatch` counts |
| `s.replace(old, new)` | `s` with each `old`, as plain text, replaced by `new` | `empty string to replace` | 1 for each byte read and made |

- **Each function checks its arguments** as every library function does, with messages such as
  `bad argument #2 to 'sum' (function expected, got string)`.
- **`sum`, `min`, and `max` are functions** because models call them so (ADR-0106). In the test,
  they were methods. A second argument that is a function is `k`, because functions can't be
  compared.
- **`sum`, `min`, and `max` need a `k` for a map,** because `sum(m)` could mean its keys or its
  values. `sum(m.values())` says which.
- **A `k` with more parameters than it gets is an error,** such as
  `bad argument #1 to 'sort' (function of 1 parameter expected, got one of 2)`. Models that know
  other languages give `sort` a function that compares two elements, such as `fn(a, b) a < b`. The
  error's hint says that `k` gives the value to sort by, as in `xs.sort(fn(x) x.age)`.
- **A function that knows how large its result will be** also makes room for it under the memory
  limit before it starts.
- White space is what the pattern `%s` matches. The "first" of several elements is the one that
  comes first in the collection's order.

```text
words = "the cat and the dog and the bird".split()
counts = words.tally()
print(counts)              --> {the: 3, cat: 1, and: 2, dog: 1, bird: 1}
print(counts.sort(fn(w, n) (-n, w))[:2])                 --> [("the", 3), ("and", 2)]
print(max(counts, fn(w, n) n), sum(counts.values()))     --> ("the", 3)  8
print(max(4, 9, 2), max([3, -5], math.abs), min([]))     --> 9  -5  nil
print(map([("a", 1), ("b", 2)]), counts.pop("cat"), counts.pop("cow", 0))   --> {a: 1, b: 2}  1  0
stock = {pen: 1}
stock.add("pen", 4)
print(stock.add("ink", 2), stock.keys(), stock.pop_first())   --> 2  ["pen", "ink"]  ("pen", 5)
print(" a, b ".trim().split(", "), "a.b".replace(".", "::"))  --> ["a", "b"]  a::b
print([4, 2, 9].sort(), (3, 1).sort(nil, true), range(3))     --> [2, 4, 9]  [3, 1]  [0, 1, 2]
```

### JSON

`json(v)` writes a value as JSON, and `json.parse(s)` reads one. RFC 8259 defines the format.

| Function | Result | Its own errors | Work |
| :- | :- | :- | :- |
| `json(v, indent = 0, sort = false)` | The JSON text of `v`. With an `indent` above 0, each item on a line of its own, indented by that many spaces for each level. With `sort`, each object's keys in the order of their bytes | Those under **Writing** | 1 for each value and each byte written |
| `json.parse(s, null = nil)` | The value that the text `s` holds, with `null` for each JSON `null` | `invalid JSON at byte 7: `, then what is wrong | 1 for each value and each byte read |
| `json.null` | A value that `json` writes as `null` and a test takes as false. Its type is `"null"` | | |

```text
print(json({b: [1, 2.0, nil], a: "x\n"}))           --> {"b":[1,2.0,null],"a":"x\n"}
print(json({b: 1, a: 2}, 0, true))                  --> {"a":2,"b":1}
v = json.parse(r'{"id": 9007199254740993, "tag": null}')
print(v.id, v.tag, #v)                              --> 9007199254740993  nil  1
print(json(json.parse("[null]", json.null)))        --> [null]
print(json({a: fn() 1}))                            -- error: cannot write a function as JSON
```

- **Writing.** `nil` becomes `null`, a list or a tuple an array, a map an object in the map's order,
  and an instance an object of its fields. An integer is written with all its digits, and a float in
  the shortest form that reads back as the same float, always with a `.` or an exponent. These are
  errors:
  - a set, a function, a thread, or a userdata: `cannot write a set as JSON`;
  - NaN or an infinity: `cannot write nan as JSON`;
  - a key that isn't a string: `JSON key must be a string, got integer`;
  - a string that isn't UTF-8: `cannot write a string that is not UTF-8 as JSON`.
- **Integers above 2^53.** A number without a `.` or an exponent is an integer when 64 bits hold it,
  so every digit of an ID survives. Any other number is the nearest float, as in Lunite's own
  numbers, and one too large for a float is an error. `lunite-json` holds every number as a float
  today ([`json.md`](json.md#values)), so M17.7 gives it integers first.
- **`null` is `nil`.** So `user.email == nil` is true for a `null` and for a missing key alike. A
  map can't hold `nil`, so its key is dropped, and writing the map again leaves it out. A script
  that must keep each `null` passes `json.null` as `parse`'s second argument.
- **A key given twice** in one object is an error, as in `lunite-json`. The RFC leaves its meaning
  open, and two programs that read it differently are a known way to get past a check.
- **Depth.** Arrays and objects nest at most 128 levels, in both directions, as in `lunite-json`.
  Past it the error is `arrays and objects nest past the depth limit of 128`, which also stops a
  list or a map that holds itself.
- **Order.** Both directions keep the order of an object's keys.

## The variants that were tested

M17.3 gave each task to the models in Python and in this syntax, and to five of the seven in three
variants of it. No variant was better than this syntax for every model, so no task builds one
(ADR-0106). The translator reads them all, and M17.2 settled the details below as it was written.
ADR-0094 has the first counts of such forms.

### Indentation in place of braces

A body starts with `:` in place of `{`, and holds either the statements on the rest of the line or
the lines below that are indented deeper, as in Python. Maps keep their braces.

```text
fn count(xs, limit):
    total = 0
    for x in xs:
        if x > limit: continue
        total += x
    total
```

- The arms of a `match` and the methods of a `type` are such indented lines too. An arm's body
  follows its `=>`, on the same line or on deeper ones.
- An `if`, a `match`, or a `try` can be a whole statement, the whole right side of an assignment or
  a `return`, or the whole body of an `fn` statement. Inside a larger expression it isn't possible.
  `x if c else y` is.
- An `else` or a `catch` that starts a line stands in the column of the statement that it goes on
  from.
- An `fn` used as a value holds one expression, with or without the `:`. A longer one gets a name
  first, with an `fn` statement.
- A function has no annotation for its result, because the `:` after its parameters starts its body.
  M17.3 tested no annotations.

### No optional spaces

The same grammar, with no indentation, and without each space whose two neighbors stay separate
tokens when it is removed. So a space stays between two words, between a number and a word, as in
`0 and`, and after a `-` that starts a line and goes on from the one before. Strings keep theirs.
The reference for this variant writes its examples this way too.

```text
fn count(xs,limit){
total=0
for x in xs{if x>limit{continue};total+=x}
total
}
print(count([1,9,2],5))   --> 3
```

### A language of symbols

Each word below becomes a symbol, and four operators each do the work of a whole expression, as in
APL and K. Strings use only `"`, because `'` is an operator here. The other words stay, because they
are rare or already one short token.

| This syntax | The variant |
| :- | :- |
| `fn(x) e` | `\(x) e` |
| `return e` | `$ e` |
| `if c { a } else if d { b } else { e }` | `? c { a } : ? d { b } : { e }` |
| `x if c else y` | `? c { x } : { y }` |
| `for x in xs { … }` | `@ x : xs { … }` |
| `while c { … }` | `@@ c { … }` |
| `match v { … }` | `%% v { … }` |
| `break`, `continue` | `!<`, `!>` |
| `a and b`, `a or b`, `not a` | `a && b`, `a \|\| b`, `!a` |
| `[f(x) for x in xs]` | `f'xs` |
| `[x for x in xs if f(x)]` | `f?'xs` |
| `sum(xs)` | `+/xs` |
| `min(xs)`, `max(xs)` | `</xs`, `>/xs` |

- The four operators bind as tightly as unary `-`. A function written in place of `f` goes in
  parentheses, as in `(\(x) x * 2)'xs`.
- `?` starts an `if` only where an expression can start. After a value it is still `e?`.
- A word that a symbol replaces is an error, so that each program has one form. These stay words:
  `not in`, `is not`, the `for`, `in`, and `if` of a comprehension, and the `if` of a match arm.
- In a string's field, `? c { x } : { y }` goes in parentheses, because a `:` there starts the
  format spec.

## What this asks of the VM and the library

Most of the grammar compiles to what the VM has. These parts need more, and the task that needs each
one builds it:

| Part | What it needs | Task |
| :- | :- | :- |
| `x.f(…)` | An instruction that decides, as it runs, whether `x` holds `f` or its type does | M17.5 |
| One value for each call, and `a, b = f()` | An instruction that takes one value apart, or keeps a library function's several results | M17.5 |
| `try` whose body returns or leaves a loop | A protected call that runs in its function's own frame, or a way to pass the exit on | M17.5 |
| Errors for a field that a list or a string lacks | A check where `__index` finds nothing | M17.5 |
| Types | [Types](#types), with a type's own name read through `self` | M17.6 |
| Maps that keep their order, `#m`, their text, and their methods | A new layout for the table's hash part, and a shared metatable for tables that have none | M17.7 |
| `s[i]`, slices, and `for` over a string | Indexing in the VM that takes an integer | M17.7 |
| Integers in JSON | An integer value in `lunite-json` | M17.7 |

The new layout of maps is the largest. Every table in the VM uses it, so it changes the charge for
each node that [`memory.md`](memory.md) lists. It needs a decision record of its own, and M18.1's
measurements of the interpreter, which come before it in the roadmap.

## Choices for the owner

ADR-0094 left these open, or the saved programs use them and the record doesn't list them. Each is
settled above in the way the third column says. On 2026-12-26 the owner agreed to test all 40 as
they stood, and on 2026-12-27 to keep them after the test (ADR-0106). That record changed one of
them, 36: `sum`, `min`, and `max` are functions, because models called them so.

| # | Question | Settled as | The other way, and why not |
| -: | :- | :- | :- |
| 1 | Does `.` pass the value before it? | Only to a method of the value's type. A function the value holds gets its arguments alone | Always, as Lua's `:` does: `math.max(1, 2)` would then fail |
| 2 | A map's key named like a method | The map's own function wins a call. Other values don't hide the method, and reading `m.keys` gives only a key | The method always wins: a map of functions, such as a module, could then not name one `get` or `sort` |
| 3 | A field that a value lacks | `nil` for a map, an error for every other value | `nil` for all, as today: `xs.length` is then `nil` without a word |
| 4 | Where a statement goes on | Inside brackets, after an operator, and before a line that can't start a statement. `- x` goes on and `-x` starts anew | Only inside brackets, as in Python: a line that starts with `.` or `+` would then be an error |
| 5 | A `{` for a body or a map | A body right after a header, and a map anywhere else | Decide by what follows the `{`: it saves two parentheses, but `{}` and `{x: number = 1}` would still need a rule |
| 6 | A body whose last statement isn't an expression | `nil`. An assignment has no value | The assigned value: shorter by one line in `cache.txt`, but `if x = 5` would then compile |
| 7 | Conditional expressions | `x if c else y`, and `if` with bodies is an expression too | Only the second: four more tokens each time |
| 8 | Assigning an outer function's variable | `nonlocal`, as today | No declaration: four tokens fewer, but a function could overwrite the script's variables by accident |
| 9 | Several results | None. `return a, b` gives a tuple | As in Lua: `a, b = f()` could then not tell a list from two results |
| 10 | When a default is used | For a missing argument and for `nil` | Only for a missing one, as in Python: passing on an optional value would then need `??` |
| 11 | Variable arguments | `...rest`, a list, and `args` for a chunk | `*rest`, as in Python: the same cost |
| 12 | Type annotations | `x: T`, and `fn f(x: T): R` | `-> R`, as in Rust and Python: one token more |
| 13 | Format specs | As today, after `:` in a field | A function: more tokens |
| 14 | How a string writes `{` | `\{`, and `r"…"` for raw text | `{{`, as in Python: `"{{x}}"` is then a different string, and costs a token more |
| 15 | `%q` and `!r` | They write `\{` | Leave `{` as it is: the text would then not read back |
| 16 | Metatables | No syntax. Types hold metamethods, and the two functions stay | Remove them: weak maps would need something new |
| 17 | `goto`, `repeat`, `do`, `<const>`, `<close>`, unary `+` | Gone. `continue` is new | Keep them: each costs a line in the reference and is rare |
| 18 | Inheritance | None | One parent, as ADR-0007 proposed: more to teach, and methods then name fields that another type declares |
| 19 | Static functions | None: a function beside the type | `static fn`: a second kind of method |
| 20 | `type(x)` of an instance | The type's name, as a string | The type itself: `match type(v)` would then mix strings and types |
| 21 | Is a value an instance? | `v is Vec`, or a pattern in `match` | A function such as `isinstance`: more tokens |
| 22 | `in`, `#`, `[ ]`, and `for` on an instance | An error without the metamethod, and always for `for` | Treat it as a map of its fields: a mistake would then pass |
| 23 | Metatable functions on an instance | They refuse it, and `getmetatable` gives `nil` | Give them the type: a script could then change the metamethods of every instance |
| 24 | Fields that the caller doesn't set | A default in the type's header | Assignments in its body: a second place to look for fields |
| 25 | `try e` | `try { … } catch e { … }`, an expression | `try e` as a pair of results: seven tokens fewer, but in Zig and Swift the same words pass the error on |
| 26 | `e?` | Returns `nil` from the function when `e` is `nil` | Leave it out: about nine more tokens each time |
| 27 | `a?[i]` past the end | `nil` | An error, as `a[i]` gives: nothing short would then read a grid's edge |
| 28 | A range | `a..b` without `b`, a list outside a loop. `range` for another step | `range` alone: at most a token less when it starts at 0, and two more when it doesn't |
| 29 | A computed key | `{[k]: v}`. A bare name is the key's text | The variable's value, as in Python: ADR-0094 chose `{name: "Ada"}` |
| 30 | `{a, b}` as a map | An error | `{a: a, b: b}`, as in JavaScript: Python reads it as a set, so `x in {a, b}` would be wrong in silence |
| 31 | `for` over a map | Keys with one name, keys and values with two | Always both: a loop over keys would then need `_` |
| 32 | A map's order, length, and text | In the order added, the number of keys, and its contents. It costs a new layout for every table, and the conformance scripts that check Lua's length, order, and text of a table | As today: an order that changes from run to run, a length of 0 for `{a: 1}`, and `table: #7` |
| 33 | The type of `{}` | `"map"` | `"table"`, as today: the reference would then need both words |
| 34 | Assigning a loop's variable | Allowed, for that pass | An error, as today: `path_search.txt` does it, and Python allows it |
| 35 | No arm of `match` fits | An error | `nil`: a forgotten case would then pass in silence |
| 36 | Functions that ADR-0094 doesn't name, and which are methods | `str`, `map`, `range`, `min`, and `max` are functions, as ADR-0094's `sum` is. `keys`, `values`, `pop`, `pop_first`, `add`, `copy`, `split`, `trim`, `find_all`, and `replace` are methods | Leave them out: a loop or a pattern each time. `xs.max()`, as in the test: 25 first answers wrote `max(…)` |
| 37 | What `xs.sort()` and `xs.reverse()` return | The list they changed | `nil`, as today and in Python: `xs = xs.sort()` then loses the list |
| 38 | Are two maps with equal contents equal? | No, only a map and itself, as today | Compare the contents, as Python does: a map could then not be a key, because `==` and a lookup would disagree |
| 39 | Named arguments, as in `f(x, n = 2)` | None. A parameter such as `{n, m}` takes a map apart | Add them: each call would check names as it runs. In M17.3's test, a model named one only where its answer was a whole program in Python |
| 40 | JSON | Exact 64-bit integers, `null` as `nil`, an error for a key given twice, 128 levels, and the map's order | See [JSON](#json) |

## Invariants

1. The grammar gives each program one reading, once [Which `{` opens a body](#which--opens-a-body)
   and [Where a statement ends](#where-a-statement-ends) have settled the braces and the line
   breaks.
2. Every rule has an example in this document that uses it.
3. The dense programs in `experiments/programs/` follow the grammar, and call only functions that
   today's library has or that [The denser library](#the-denser-library) lists.
4. The text that `%q` and `!r` write for a string reads back as the same string.
5. `json.parse(json(v))` gives a value equal to `v` in each part, when `v` holds only booleans,
   finite numbers, UTF-8 strings, lists, and maps with string keys, and no list holds `nil`.

## Tests

- Invariants 1 to 3: on 2026-12-26 a throwaway program read the grammar from this document, parsed
  each example and each dense program with it, and found one reading for each. It left out only the
  example of indentation, which this grammar doesn't cover. It also ran them, and compared what each
  example printed with its comments, and each program with its version in today's syntax. Then it
  took out every optional space, and each example still had the same reading. The program isn't in
  the repository. The tests of [`experiments/dense/`](../../experiments/dense/README.md) now run
  each example and each dense program through the translator, with and without optional spaces, and
  compare what it prints in the same way. M17.4's parser tests replace them.
- The variants: the same tests run the six programs in each one, and a script for each of the two
  with a form of its own.
- Invariant 4: M17.5 adds `{` and `}` to the strings that today's test of `%q` reads back.
- Invariant 5: M17.7 adds a property test, with the documents that `generate_json` in
  `lunite-testkit` writes.
