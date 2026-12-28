//! Scripts that each take an exact number of instructions and work units, with which a test checks
//! that a script counts the same on every target, and so stops at the same point (ADR-0107: one
//! work unit for each 64 bytes in the VM). It is a module of its own, and in the test kit, because
//! two runners check the same list: a test of `lunite`, on every target that runs Rust's tests, and
//! the module of the web harness, in a browser.

/// The most instructions and work units that a script may take, so that the search for a script's
/// count ends.
const MOST: u64 = 1 << 20;

/// A script, and what it takes.
#[derive(Debug)]
struct Counted {
    /// What the script does, which names it in a report.
    name: &'static str,
    /// The script's text.
    source: &'static str,
    /// The least limit under which the script ends: the instructions and work units that it takes.
    units: u64,
}

/// Scripts that between them do each kind of work that counts work units.
const SCRIPTS: [Counted; 14] = [
    Counted {
        name: "operators on strings",
        source: r#"
            local s = ('x'):rep(5000)
            local t = s + s
            assert(t == s + s and t != s and s + 'a' < s + 'b' and s + 'b' >= s)
            assert('xx' in t and 'y' not in t and #f'{t}{s:>6000}{s!r}' == 21002)
            for i = 0, 200 do t = t + 'x' end
        "#,
        units: 44_488,
    },
    Counted {
        name: "operators on lists, tuples, and sets",
        source: r#"
            local a, b = [1, 'two', (3, 4)] * 200, (5, 6) * 300
            assert(a == a + [] and [1] < a and (3, 5) not in a and b + b != b)
            local p, q = set(a), set(b)
            assert((p | q) - q == p - q and p & q <= p and p ^ q != p)
            local function nested(n) local t = (0,) for i = 0, n do t = (t, t) end return t end
            assert(({[nested(40)] = true})[nested(40)] and nested(6) == nested(6))
        "#,
        units: 16_269,
    },
    Counted {
        name: "keys and lookups",
        source: r#"
            local t = {}
            for i = 0, 200 do
              t[i], t[i * 7.5], t[f'key {i}'], t[(i, 'pair')], t[f'{i:0>50}'] = i, i, i, i, i
            end
            local count = 0
            for key in pairs(t) do count = count + 1 t[key] = nil end
            assert(count > 800 and next(t) == nil)
            local base = {field = 1}
            for i = 0, 50 do base = setmetatable({}, {__index = base}) end
            assert(base.field == 1 and base.other == nil)
        "#,
        units: 31_999,
    },
    Counted {
        name: "calls and the values they move",
        source: r#"
            local function pass(...) return ... end
            local function named(...rest) return #rest end
            local function tail(n, ...) if n == 0 then return select('#', ...) end return tail(n - 1, ...) end
            local callable = setmetatable({}, {__call = pass})
            local values = {}
            for i = 0, 200 do values[i] = i end
            local a, b, c = {table.unpack(values)}, [table.unpack(values)], (table.unpack(values),)
            assert(#a == 200 and #b == 200 and #c == 200 and named(table.unpack(values)) == 200)
            assert(tail(20, table.unpack(values)) == 200)
            assert(select('#', callable(pcall(pass, table.unpack(values)))) == 202)
            local function holds() return a, b, c, values, pass, named, tail, callable end
            assert(select('#', holds()) == 8)
        "#,
        units: 5_140,
    },
    Counted {
        name: "compiling",
        source: r#"
            local source = ('local function f(a, b) return a * b + 1 end assert(f(2, 3) == 7) '):rep(20)
            local text = load(source, 'text')
            text()
            load(string.dump(text), 'binary', 'b')()
            local pieces = 0
            local piece = function() nonlocal pieces pieces = pieces + 1 return pieces < 50 and '--------' or nil end
            assert(load(piece) and not load('a = = b') and not load(source, 'text', 'b'))
        "#,
        units: 11_472,
    },
    Counted {
        name: "loop collections, weak tables, and finalizers",
        source: r#"
            collectgarbage()
            local finalized = 0
            local mt = {__gc = function() nonlocal finalized finalized = finalized + 1 end}
            local kept = {}
            for i = 0, 500 do kept[i] = setmetatable({list = [kept], name = f'number {i}'}, mt) end
            local keys, values = setmetatable({}, {__mode = 'k'}), setmetatable({}, {__mode = 'v'})
            for i = 0, 100 do keys[kept[i]], values[i] = [i], kept[i] end
            collectgarbage()
            for i = 0, 3 do local again = kept again = nil collectgarbage() end
            kept = nil
            collectgarbage()
            assert(finalized == 500)
            collectgarbage('param', 'pause', 0)
            for i = 0, 50 do local made = {i} end
        "#,
        units: 46_026,
    },
    Counted {
        name: "errors and tracebacks",
        source: r#"
            local long = load(('x'):rep(500) + ' = nil ' + ('x'):rep(500) + '()')
            local typed = setmetatable({}, {__name = ('T'):rep(300)})
            for i = 0, 10 do
              assert(not pcall(error, 'a message') and not pcall(function() local t = nil return t.field end))
              assert(not pcall(string.rep) and not pcall(string.rep, typed) and not pcall(long))
            end
            local function deep(n) if n == 0 then error('at the bottom') end return deep(n - 1) + 1 end
            assert(not xpcall(deep, debug.traceback, 100))
        "#,
        units: 14_073,
    },
    Counted {
        name: "the string library",
        source: r#"
            local s = ('key = value; '):rep(50)
            for k, v in s:gmatch('(%w+) = (%w+)') do assert(k + v == 'keyvalue') end
            s = s:gsub('%w+', '<%0>'):upper():reverse()
            assert(s:find('<[^;]*;') and not s:find('%b[]') and s:rep(3, ', ') != s)
            assert(#string.format('%10.3f %q %-20s %.2s %x', 1 / 3, s, 'x', s, 255) > #s)
            local packed = string.pack('>I4 s2 z !8 d', 7, s, 'the end', 0.5)
            assert(string.unpack('>I4 s2 z !8 d', packed) == 7 and string.packsize('i4 i4') == 8)
        "#,
        units: 14_620,
    },
    Counted {
        name: "the table library",
        source: r#"
            local t = {}
            for i = 0, 300 do t[i] = f'{i * 7919 % 1009}' end
            table.sort(t)
            table.sort(t, function(a, b) return a > b end)
            table.insert(t, 0, 'first')
            table.remove(t, 10)
            table.move(t, 0, 100, 200)
            assert(#table.concat(t, ', ') > 900)
        "#,
        units: 29_830,
    },
    Counted {
        name: "the list, tuple, and set libraries",
        source: r#"
            local xs = list([3, 1, 2] * 100)
            xs:sort()
            xs:insert(5, 9)
            xs:extend(xs)
            xs:reverse()
            assert(xs:count(1) == 200 and xs:index(9) and tuple(xs):count(2) == 200)
            local names = set(['a', 'b', 'c'] * 20)
            names:add('d')
            names:discard('a')
            assert(names:union(set(['e'])) != names and names:issuperset(set(['b'])) and #names == 3)
            assert(#(', '):join(['a', 'b'] * 50) == 298)
        "#,
        units: 7_148,
    },
    Counted {
        name: "the utf8, math, and os libraries",
        source: r#"
            local s, numbers, codes = ('ünïcödé '):rep(50), {}, {}
            for i = 0, 100 do numbers[i], codes[i] = i % 7, 233 end
            assert(utf8.len(s) == 400 and utf8.offset(s, 200) and utf8.codepoint(s, 0) == 252)
            for p, c in utf8.codes(s) do assert(c > 31) end
            assert(math.max(table.unpack(numbers)) == 6 and #utf8.char(table.unpack(codes)) == 200)
            assert(os.date('!%Y-%m-%d %H:%M:%S', 0) == '1970-01-01 00:00:00' and math.random(10) < 10)
        "#,
        units: 6_437,
    },
    Counted {
        name: "the text of values",
        source: r#"
            local xs = [1, 2.5, 'three\n', (4, nil), [true, {}], set(['x'])] * 20
            xs:append(xs)
            print(xs)
            print(f'{xs!r:>5000}', tostring(xs) == f'{xs}', 1e100, -0.0)
            warn('a warning ', 'in ', 'pieces')
            io.write('written ', 1, '\n')
        "#,
        units: 16_450,
    },
    Counted {
        name: "coroutines",
        source: r#"
            local values = {}
            for i = 0, 50 do values[i] = i end
            local function generate(n) for i = 0, n do coroutine.yield(table.unpack(values)) end end
            local co = coroutine.wrap(generate)
            for i = 0, 50 do assert(select('#', co(50)) == 50) end
            local closing = setmetatable({}, {__close = function() end})
            local broken = coroutine.create(function(...) local x <close> = closing error([...]) end)
            assert(not coroutine.resume(broken, table.unpack(values)) and not coroutine.close(broken))
        "#,
        units: 5_649,
    },
    Counted {
        name: "modules and the debug library",
        source: r#"
            package.preload['a module'] = function(name, extra) return {name = name} end
            assert(require('a module') == require('a module') and not pcall(require, 'no module'))
            local up = 1
            local function inspected(a, b)
              local c = a + b + up
              assert(debug.getinfo(1, 'nSltufL').name == 'inspected' and debug.getlocal(1, 2) == 'c')
              return debug.traceback('a message')
            end
            assert(#inspected(1, 2) > 40 and debug.getupvalue(inspected, 0) == 'up')
            debug.sethook(function() end, 'l')
            for i = 0, 20 do up = up + 1 end
            debug.sethook()
        "#,
        units: 1_635,
    },
];

/// Checks what each script of a fixed list takes, with `ends`, which runs a script under a limit on
/// its instructions and work units together, and returns whether it ended. Returns a line for each
/// script that takes another number than the one recorded here, which is the same on every target.
///
/// `ends` must run each script in a fresh state with hash seed 0, every library, no other limit, and
/// a clock that stays at the Unix epoch, as a chunk that error messages call `counted`.
pub fn wrong_counts(mut ends: impl FnMut(&str, u64) -> bool) -> Vec<String> {
    SCRIPTS
        .iter()
        .filter_map(|script| wrong_count(script, &mut ends))
        .collect()
}

/// Returns the line that [`wrong_counts`] gives for `script`, or `None` when it takes what is
/// recorded.
fn wrong_count(script: &Counted, ends: &mut impl FnMut(&str, u64) -> bool) -> Option<String> {
    let Counted {
        name,
        source,
        units,
    } = *script;
    if ends(source, units) && !ends(source, units - 1) {
        return None;
    }
    Some(least(source, ends).map_or_else(
        || format!("{name}: doesn't end within {MOST}"),
        |least| format!("{name}: takes {least}, and not {units}"),
    ))
}

/// Returns the least limit under which `source` ends, by bisection, or `None` when it doesn't end
/// under [`MOST`].
fn least(source: &str, ends: &mut impl FnMut(&str, u64) -> bool) -> Option<u64> {
    let (mut low, mut high) = (0, MOST);
    if !ends(source, high) {
        return None;
    }
    while high - low > 1 {
        let middle = low + (high - low) / 2;
        if ends(source, middle) {
            high = middle;
        } else {
            low = middle;
        }
    }
    Some(high)
}

#[cfg(test)]
mod tests {
    use super::{MOST, SCRIPTS, wrong_counts};

    /// Returns what the script `source` takes, as recorded.
    fn recorded(source: &str) -> u64 {
        SCRIPTS
            .iter()
            .find(|script| script.source == source)
            .map(|script| script.units)
            .expect("a script of the list")
    }

    #[test]
    fn a_runner_that_counts_as_recorded_gets_no_line() {
        assert_eq!(
            wrong_counts(|source, limit| limit >= recorded(source)),
            Vec::<String>::new()
        );
    }

    #[test]
    fn a_script_that_takes_one_unit_more_or_less_gets_a_line_with_its_count() {
        let first = &SCRIPTS[0];
        let lines = |takes: u64| {
            wrong_counts(|source, limit| {
                limit
                    >= if source == first.source {
                        takes
                    } else {
                        recorded(source)
                    }
            })
        };
        for takes in [first.units - 1, first.units + 1, MOST] {
            assert_eq!(
                lines(takes),
                [format!(
                    "{}: takes {takes}, and not {}",
                    first.name, first.units
                )]
            );
        }
        assert_eq!(
            lines(MOST + 1),
            [format!("{}: doesn't end within 1048576", first.name)]
        );
    }
}
