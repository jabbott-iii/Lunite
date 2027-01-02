# Rhai

Rhai is a small scripting language with a syntax close to Rust's and dynamic types. `// -->` shows what a line prints. `print` takes one value.

```text
fn join(parts, separator) {
    let text = "";
    for (part, i) in parts {
        if i > 0 { text += separator; }
        text += part;
    }
    text
}
let half = 7 / 2.0;
print(join(["a", half, 7 / 2], "-") + `|${half * 2}`); // --> a-3.5-3|7.0
```

## Syntax

- `let x = 1;` makes a variable, which lives in its block. Each statement ends with `;`. `+=` works, but there is no `++`, `a ? b : c`, `let [a, b] = pair`, class, or default argument.
- `if` and `switch` give values: `let sign = if n < 0 { -1 } else { 1 };`, `switch n { 1 | 2 => "low", 3..9 => "mid", _ => "high" }`.
- A condition is a `bool`, and nothing else counts as one: `if n != 0`, `if !xs.is_empty()`, `if x != ()`. `()` stands for no value, and `x ?? y` gives `y` when `x` is `()`.
- Loops: `for x in xs`, `for (x, i) in xs` with the position, `for i in 0..n`, `0..=n`, `range(9, 0, -1)`, `while`, and `loop`, with `break` and `continue`.
- `/` of integers rounds toward zero: `-7 / 2` is -3, and `-7 % 2` is -1. `2 ** 3` is 8.
- `"a\n"` has escapes and no fields. `` `${x}` `` has fields and no escapes. `'a'` is a character, which equals `"a"`.
- `call`, `case`, `default`, `is`, `match`, `new`, `print`, `static`, `use`, and `with` can't be names.

## Functions

- They stand at the top level, and see no variable of the script, only parameters and their own. They read a constant of it as `global::NAME`. The last expression is the result, with or without a `;`, as is `return x;`.
- Values are copied when they are assigned, passed, or visited by `for`, so a function can't change its caller's array: return the new one, or use `this`. Change a part through its path: `game.players[0].score += 1;`.
- `obj.f(x)` calls `fn f(x)` with `obj` as `this`, which `f` can change.
- Functions can share a name when their numbers of parameters differ: `fn f(a) { f(a, 1) }`. Yours hide built-in ones with the same name and number, also as methods.
- `|x| x + 1` is a closure. Call it with `f.call(x)`. It shares the variables around it, except `this` and the one that its method chain starts from: write `let keys = m.keys(); let n = this.n; keys.filter(|k| m[k] > n)`.
- At most 64 calls are in progress at once. Inside a function, keep to five nested blocks and 20 `else if`, because deeper code is a syntax error.

```text
const LIMIT = 3;
fn Counter() { #{counts: #{}, log: []} }
fn add(name, n) {
    if n > global::LIMIT { throw `too many: ${n}`; }
    this.counts[name] = (this.counts[name] ?? 0) + n;
    this.log.push([name, n]);
}
let c = Counter();
c.add("b", 2);
c.add("a", 1);
try { c.add("a", 9); } catch (e) { print(e); } // --> too many: 9
print(c.counts); // --> #{"a": 1, "b": 2}
```

`throw` takes any value. An error of Rhai's own is a map, with its text in `e.message`.

## Library

- String: `len()`, `s[0]`, `s[-1]`, `s[1..3]`, `sub_string(start)`, `sub_string(start, len)`, `split(separator)`, `split(separator, most_parts)`, `index_of(t)`, which gives -1 for none, `contains(t)`, `starts_with(t)`, `ends_with(t)`, `to_upper()`, `to_chars()`. `+` joins it with any value.
- `trim()`, `replace(a, b)`, and `pad(len, "0")`, which adds at the end, change the string and return nothing.
- Numbers: `parse_int(s)`, `parse_float(s)`, `to_string()`, `to_int()`, `to_float()`, `floor()` and `round()`, which give floats, `abs(x)`, `min(a, b)`, `max(a, b)`.
- Array: `len()`, `a[-1]`, `get(i)`, which gives `()` past the end, where `a[i]` fails, `push(x)`, `pop()`, `shift()`, `insert(i, x)`, `remove(i)`, `extract(start, len)`, not `a[1..3]`, `index_of(x)`, `x in a`, `a + b`, `map(f)`, `filter(f)`, `reduce(|sum, x| sum + x, 0)`, `find(f)`, `some(f)`, `all(f)`.
- `sort()` for strings or for numbers, `sort(|x, y| x.age - y.age)`, and `reverse()` change the array and return nothing.
- Map: `#{a: 1, "b c": 2}`, `m.a`, `m["b c"]`, `k in m`, `k !in m`, `m.remove(k)`, `m.len()`. `m.keys()` and `m.values()` are in alphabetical order. `for` takes `m.keys()`, not `m`. A missing key gives `()`.
- `type_of(x)` is `"i64"`, `"f64"`, `"string"`, `"char"`, `"array"`, or `"map"`. `==` compares arrays and maps by their contents.
- There is no `join`, no way to write a number with a fixed number of decimals, and no regular expression, set, or file.
