//! What the work inside an operation counts against the instruction limit (ADR-0107: an operation
//! whose work grows with its data counts that work). Every operator and every library function is
//! in one of two groups, and so are the other things a script does that can take long: lookups,
//! constructors, calls, formatted strings, compiling a source, collecting garbage, and calling the
//! functions that library functions return.
//!
//! - An operation whose work grows with its data runs on a large input under a small limit, which
//!   must stop it. It must also finish without a limit, so that nothing else stopped it.
//! - An operation whose work doesn't grow runs on a large input too, and must finish under the same
//!   limit.
//!
//! A library function that is in neither group, or in both, fails the test, so a new function has
//! to say which kind it is.
//!
//! The last test checks the exact count of a few scripts, which is the same on every target.

use std::fs;
use std::path::PathBuf;
use std::time::Duration;

use lunite::{Clock, Error, Function, Libraries, Limit, Limits, Lua, Options, Value, Variadic};
use lunite_testkit::wrong_counts;

/// The instructions and work units that each operation runs within: more than the instructions that
/// run the longest one, and fewer than the work of each one that grows.
const LIMIT: u64 = 1_000;

/// How many values the host gives a function that passes many on. `...` alone copies them within
/// [`LIMIT`], at a work unit for each four, so what else is done with them must pass it.
const MANY: usize = 3_000;

/// What the operations below make their data with: a string of 100,000 bytes, a list of 10,000
/// zeros, a table of 10,000 zeros, a set of 2,000 numbers, and a function whose code takes 2,000
/// lines.
const MAKERS: &str = "\
global function text() return ('x'):rep(100000) end
global function zeros() return [0] * 10000 end
global function array() return {zeros():unpack()} end
global function numbers() local made = set() for i = 0, 2000 do made:add(i) end return made end
global function code() return load(('x = 1\\n'):rep(2000)) end
";

/// Two operands that are both large, or one large and one small, each made anew, with the
/// operators whose work grows with them.
const OPERATORS: &[(&str, &str, &[&str])] = &[
    (
        "text()",
        "text()",
        &[
            "+", "==", "!=", "is", "is not", "<", "<=", ">", ">=", "in", "not in",
        ],
    ),
    ("'y'", "text()", &["in", "not in"]),
    (
        "zeros()",
        "zeros()",
        &["+", "==", "!=", "<", "<=", ">", ">="],
    ),
    ("[0]", "10000", &["*"]),
    ("10000", "[0]", &["*"]),
    ("1", "zeros()", &["in", "not in"]),
    (
        "tuple(zeros())",
        "tuple(zeros())",
        &["+", "==", "!=", "<", "<=", ">", ">="],
    ),
    ("(0,)", "10000", &["*"]),
    ("10000", "(0,)", &["*"]),
    ("1", "tuple(zeros())", &["in", "not in"]),
    (
        "numbers()",
        "numbers()",
        &["|", "&", "-", "^", "==", "!=", "<=", ">="],
    ),
    // One set is below another only when it is smaller.
    ("numbers()", "numbers() | set([-1])", &["<"]),
    ("numbers() | set([-1])", "numbers()", &[">"]),
    // The key is hashed the first time it is looked up.
    ("text()", "set([0])", &["in", "not in"]),
    ("tuple(zeros())", "set([0])", &["in", "not in"]),
    ("text()", "{x = 0}", &["in", "not in"]),
    ("tuple(zeros())", "{x = 0}", &["in", "not in"]),
    // Few elements, whose own comparison is long.
    ("[text()]", "[text()]", &["==", "!=", "<", "<=", ">", ">="]),
    (
        "(text(),)",
        "(text(),)",
        &["==", "!=", "<", "<=", ">", ">="],
    ),
];

/// The operators whose work doesn't grow, with operands that are as large as they take.
const FIXED_OPERATORS: &[(&str, &str, &[&str])] = &[
    (
        "math.maxinteger",
        "math.maxinteger",
        &[
            "+", "-", "*", "/", "//", "%", "**", "&", "|", "^", "==", "!=", "<", "<=", ">", ">=",
            "is", "is not", "and", "or",
        ],
    ),
    ("1e308", "0.5", &["+", "-", "*", "/", "//", "%", "**"]),
    ("math.maxinteger", "64", &["<<", ">>"]),
    // Either operand's truth, and the identity of two collections.
    ("text()", "text()", &["and", "or"]),
    ("zeros()", "zeros()", &["and", "or", "is", "is not"]),
    ("tuple(zeros())", "tuple(zeros())", &["is", "is not"]),
    ("numbers()", "numbers()", &["and", "or", "is", "is not"]),
    ("array()", "array()", &["==", "!=", "is", "is not"]),
    // A string whose hash is known, or that is short, takes one probe.
    ("'x'", "array()", &["in", "not in"]),
];

/// The library functions whose work grows with their data: the function, a chunk that makes the
/// data, and a call that does the work. A function that raises an error does its work for the
/// error's message, so `pcall` catches it. `FOLDER` holds `long.lit`, whose text is one comment of
/// 100,000 bytes.
const FUNCTIONS: &[(&str, &str, &str)] = &[
    (
        "collectgarbage",
        // The first collection leaves nothing that allocations paid for, and the second visits
        // each table that `t` held.
        "local t = {} for i = 0, 2000 do t[i] = {t} end collectgarbage() t = nil",
        "collectgarbage()",
    ),
    ("dofile", "", "dofile(FOLDER + '/long.lit')"),
    (
        "error",
        "local s = text()",
        "pcall(function() error(s) end)",
    ),
    ("format", "local s = text()", "format(s, '>10')"),
    ("load", "local s = '--' + text()", "load(s)"),
    ("loadfile", "", "loadfile(FOLDER + '/long.lit')"),
    ("next", "local t = table.create(10000)", "next(t)"),
    ("print", "local s = text()", "print(s)"),
    ("rawequal", "local a, b = text(), text()", "rawequal(a, b)"),
    ("rawget", "local t, k = {x = 0}, text()", "rawget(t, k)"),
    ("rawset", "local t, k = {}, text()", "rawset(t, k, 0)"),
    ("require", "local s = text()", "pcall(require, s)"),
    (
        "setmetatable",
        "local t = array()",
        "setmetatable(t, {__mode = 'v'})",
    ),
    ("tonumber", "local s = ('0'):rep(100000)", "tonumber(s)"),
    ("tostring", "local xs = zeros()", "tostring(xs)"),
    ("warn", "local s = text()", "warn(s)"),
    ("string.byte", "local s = text()", "s:byte(0, 10000)"),
    ("string.dump", "local f = code()", "string.dump(f)"),
    ("string.find", "local s = text()", "s:find('y')"),
    ("string.format", "local s = text()", "('%s'):format(s)"),
    ("string.gsub", "local s = text()", "s:gsub('y', '')"),
    ("string.join", "local xs = ['x'] * 10000", "(','):join(xs)"),
    ("string.lower", "local s = text()", "s:lower()"),
    ("string.match", "local s = text()", "s:match('y')"),
    ("string.pack", "local s = text()", "string.pack('z', s)"),
    (
        "string.packsize",
        "local s = ('b'):rep(10000)",
        "string.packsize(s)",
    ),
    ("string.rep", "", "('x'):rep(100000)"),
    ("string.reverse", "local s = text()", "s:reverse()"),
    ("string.sub", "local s = text()", "s:sub(1)"),
    (
        "string.unpack",
        "local s = text() + '\\0'",
        "string.unpack('z', s)",
    ),
    ("string.upper", "local s = text()", "s:upper()"),
    ("table.concat", "local t = {'x', text()}", "table.concat(t)"),
    ("table.create", "", "table.create(10000)"),
    ("table.insert", "local t = array()", "table.insert(t, 0, 1)"),
    (
        "table.move",
        "local t = array()",
        "table.move(t, 0, 10000, 1)",
    ),
    ("table.remove", "local t = array()", "table.remove(t, 0)"),
    ("table.sort", "local t = array()", "table.sort(t)"),
    ("table.unpack", "local t = array()", "table.unpack(t)"),
    ("list", "local xs = zeros()", "list(xs)"),
    ("list.clear", "local xs = zeros()", "xs:clear()"),
    ("list.copy", "local xs = zeros()", "xs:copy()"),
    ("list.count", "local xs = zeros()", "xs:count(1)"),
    ("list.extend", "local xs = zeros()", "([]):extend(xs)"),
    (
        "list.index",
        "local xs = zeros()",
        "pcall(list.index, xs, 1)",
    ),
    ("list.insert", "local xs = zeros()", "xs:insert(0, 1)"),
    ("list.pop", "local xs = zeros()", "xs:pop(0)"),
    (
        "list.remove",
        "local xs = zeros()",
        "pcall(list.remove, xs, 1)",
    ),
    ("list.reverse", "local xs = zeros()", "xs:reverse()"),
    ("list.slice", "local xs = zeros()", "xs:slice(1)"),
    ("list.sort", "local xs = zeros()", "xs:sort()"),
    ("list.unpack", "local xs = zeros()", "xs:unpack()"),
    ("tuple", "local xs = zeros()", "tuple(xs)"),
    ("tuple.count", "local xs = tuple(zeros())", "xs:count(1)"),
    (
        "tuple.index",
        "local xs = tuple(zeros())",
        "pcall(tuple.index, xs, 1)",
    ),
    ("tuple.slice", "local xs = tuple(zeros())", "xs:slice(1)"),
    ("tuple.unpack", "local xs = tuple(zeros())", "xs:unpack()"),
    ("set", "local xs = zeros()", "set(xs)"),
    ("set.add", "local a, k = set(), text()", "a:add(k)"),
    ("set.clear", "local a = numbers()", "a:clear()"),
    ("set.copy", "local a = numbers()", "a:copy()"),
    (
        "set.difference",
        "local a, b = numbers(), numbers()",
        "a:difference(b)",
    ),
    (
        "set.discard",
        "local a, k = set([0]), text()",
        "a:discard(k)",
    ),
    (
        "set.intersection",
        "local a, b = numbers(), numbers()",
        "a:intersection(b)",
    ),
    (
        "set.isdisjoint",
        "local a, b = numbers(), set([-1])",
        "a:isdisjoint(b)",
    ),
    (
        "set.issubset",
        "local a, b = numbers(), numbers()",
        "a:issubset(b)",
    ),
    (
        "set.issuperset",
        "local a, b = numbers(), numbers()",
        "a:issuperset(b)",
    ),
    (
        "set.pop",
        // Each member but the last to be visited is gone, and the nodes that held them are left.
        "local a, kept = numbers(), nil \
         for v in a do kept = v end \
         for i = 0, 2000 do if i != kept then a:remove(i) end end",
        "a:pop()",
    ),
    (
        "set.remove",
        "local a, k = set([0]), text()",
        "pcall(set.remove, a, k)",
    ),
    (
        "set.symmetric_difference",
        "local a, b = numbers(), numbers()",
        "a:symmetric_difference(b)",
    ),
    (
        "set.union",
        "local a, b = numbers(), numbers()",
        "a:union(b)",
    ),
    (
        "utf8.codepoint",
        "local s = text()",
        "utf8.codepoint(s, 0, 10000)",
    ),
    ("utf8.len", "local s = text()", "utf8.len(s)"),
    ("utf8.offset", "local s = text()", "utf8.offset(s, 100000)"),
    ("os.date", "local s = text()", "os.date(s)"),
    ("os.execute", "local s = ': ' + text()", "os.execute(s)"),
    ("os.getenv", "local s = text()", "os.getenv(s)"),
    ("os.remove", "local s = text()", "os.remove(s)"),
    ("os.rename", "local s = text()", "os.rename(s, 'missing')"),
    ("os.setlocale", "local s = text()", "os.setlocale(s)"),
    ("io.input", "local s = text()", "pcall(io.input, s)"),
    ("io.lines", "local s = text()", "pcall(io.lines, s)"),
    ("io.open", "local s = text()", "io.open(s)"),
    ("io.output", "local s = text()", "pcall(io.output, s)"),
    ("io.popen", "local s = ': ' + text()", "io.popen(s)"),
    ("io.read", "io.input(FOLDER + '/long.lit')", "io.read('a')"),
    ("io.write", "local s = text()", "io.write(s)"),
    (
        "file:read",
        "local f = io.open(FOLDER + '/long.lit')",
        "f:read('a')",
    ),
    (
        "file:seek",
        "local s = text()",
        "pcall(io.stdout.seek, io.stdout, s)",
    ),
    (
        "file:setvbuf",
        "local s = text()",
        "pcall(io.stdout.setvbuf, io.stdout, s)",
    ),
    ("file:write", "local s = text()", "io.stdout:write(s)"),
    (
        "package.searchers[0]",
        "local s = text()",
        "package.searchers[0](s)",
    ),
    (
        "package.searchers[1]",
        "local s = text()",
        "package.searchers[1](s)",
    ),
    (
        "package.searchpath",
        "local s = text()",
        "package.searchpath(s, '?')",
    ),
    // The values wait in the coroutine, so that only their way out counts.
    (
        "coroutine.yield",
        "local co = coroutine.wrap(function(...) coroutine.yield() coroutine.yield(...) end) \
         co(([0] * 3000):unpack())",
        "co()",
    ),
    // The state's input is a line of 100,000 bytes, a comment, then `cont`.
    ("debug.debug", "", "debug.debug()"),
    ("debug.getinfo", "local f = code()", "debug.getinfo(f, 'L')"),
    (
        "debug.getlocal",
        "local f = load('return function(' + text() + ') end')()",
        "debug.getlocal(f, 0)",
    ),
    (
        "debug.getupvalue",
        "local f = load('local ' + text() + ' = 0 return function() return ' + text() + ' end')()",
        "debug.getupvalue(f, 0)",
    ),
    (
        "debug.sethook",
        "local s = text()",
        "debug.sethook(print, s)",
    ),
    (
        "debug.setlocal",
        "local f = load('local ' + text() + ' = 0 debug.setlocal(1, 0, 1)')",
        "f()",
    ),
    (
        "debug.setmetatable",
        "local t = array()",
        "debug.setmetatable(t, {__mode = 'v'})",
    ),
    (
        "debug.setupvalue",
        "local f = load('local ' + text() + ' = 0 return function() return ' + text() + ' end')()",
        "debug.setupvalue(f, 0, 1)",
    ),
    ("debug.traceback", "local s = text()", "debug.traceback(s)"),
    (
        "debug.upvalueid",
        "local f = load('local ' + text() + ' = 0 return function() return ' + text() + ' end')()",
        "debug.upvalueid(f, 0)",
    ),
    (
        "debug.upvaluejoin",
        "local f = load('local ' + text() + ' = 0 return function() return ' + text() + ' end')()",
        "debug.upvaluejoin(f, 0, f, 0)",
    ),
];

/// The library functions whose work grows with the number of their arguments, or of the values that
/// they pass on: the function, a chunk that makes what else it needs, and a call with the values
/// `...`, which are [`MANY`] integers that the host gives.
const VARIADIC_FUNCTIONS: &[(&str, &str, &str)] = &[
    ("assert", "", "type(assert(true, ...))"),
    ("pcall", "", "pcall(type, ...)"),
    ("select", "", "type(select(0, ...))"),
    ("xpcall", "", "xpcall(type, print, ...)"),
    ("string.char", "", "string.char(...)"),
    ("table.pack", "", "table.pack(...)"),
    ("math.max", "", "math.max(...)"),
    ("math.min", "", "math.min(...)"),
    ("utf8.char", "", "utf8.char(...)"),
    (
        "coroutine.resume",
        "local co = coroutine.create(function() end)",
        "coroutine.resume(co, ...)",
    ),
];

/// The library functions whose work doesn't grow: the function, a chunk that makes large data, and
/// a call with it. `file` stands for a file handle.
const FIXED_FUNCTIONS: &[(&str, &str, &str)] = &[
    ("getmetatable", "local t = array()", "getmetatable(t)"),
    ("ipairs", "local xs = zeros()", "ipairs(xs)"),
    ("pairs", "local t = array()", "pairs(t)"),
    // A table's length is a border that a binary search finds.
    ("rawlen", "local t = array()", "rawlen(t)"),
    ("type", "local s = text()", "type(s)"),
    ("string.gmatch", "local s = text()", "s:gmatch('y')"),
    ("string.len", "local s = text()", "s:len()"),
    ("list.append", "local xs = zeros()", "xs:append(1)"),
    ("math.abs", "", "math.abs(math.mininteger)"),
    ("math.acos", "", "math.acos(0.1)"),
    ("math.asin", "", "math.asin(0.1)"),
    ("math.atan", "", "math.atan(1e308, 1e-308)"),
    ("math.ceil", "", "math.ceil(1e308)"),
    ("math.cos", "", "math.cos(1e308)"),
    ("math.deg", "", "math.deg(1e300)"),
    ("math.exp", "", "math.exp(700)"),
    ("math.floor", "", "math.floor(1e308)"),
    ("math.fmod", "", "math.fmod(1e308, 5e-324)"),
    ("math.frexp", "", "math.frexp(5e-324)"),
    ("math.ldexp", "", "math.ldexp(1.5, 1000)"),
    ("math.log", "", "math.log(1e308, 3)"),
    ("math.modf", "", "math.modf(1e308)"),
    ("math.rad", "", "math.rad(1e308)"),
    (
        "math.random",
        "",
        "math.random(math.mininteger, math.maxinteger)",
    ),
    ("math.randomseed", "", "math.randomseed(1, 2)"),
    ("math.sin", "", "math.sin(1e308)"),
    ("math.sqrt", "", "math.sqrt(1e308)"),
    ("math.tan", "", "math.tan(1e308)"),
    ("math.tointeger", "", "math.tointeger(2.0 ** 62)"),
    ("math.type", "", "math.type(1e308)"),
    ("math.ult", "", "math.ult(-1, 1)"),
    ("utf8.codes", "local s = text()", "utf8.codes(s)"),
    (
        "coroutine.close",
        "local co = coroutine.create(function(...) coroutine.yield() end) \
         coroutine.resume(co, zeros():unpack())",
        "coroutine.close(co)",
    ),
    ("coroutine.create", "", "coroutine.create(print)"),
    ("coroutine.isyieldable", "", "coroutine.isyieldable()"),
    ("coroutine.running", "", "coroutine.running()"),
    (
        "coroutine.status",
        "local co = coroutine.create(print)",
        "coroutine.status(co)",
    ),
    ("coroutine.wrap", "", "coroutine.wrap(print)"),
    ("os.clock", "", "os.clock()"),
    ("os.difftime", "", "os.difftime(1 << 60, 0)"),
    ("os.exit", "", "os.exit()"),
    ("os.time", "", "os.time({year = 2026, month = 1, day = 1})"),
    ("os.tmpname", "", "os.remove(os.tmpname())"),
    ("io.close", "io.output(FOLDER + '/closed')", "io.close()"),
    ("io.flush", "io.write(text())", "io.flush()"),
    ("io.tmpfile", "", "io.tmpfile()"),
    ("io.type", "local s = text()", "io.type(s)"),
    (
        "file:close",
        "local file = io.open(FOLDER + '/closed', 'w')",
        "file:close()",
    ),
    ("file:flush", "io.stdout:write(text())", "io.stdout:flush()"),
    (
        "file:lines",
        "local file = io.open(FOLDER + '/long.lit')",
        "file:lines()",
    ),
    (
        "file.__close",
        "local file = io.open(FOLDER + '/long.lit')",
        "debug.getmetatable(file).__close(file)",
    ),
    (
        "file.__gc",
        "local file = io.open(FOLDER + '/long.lit')",
        "debug.getmetatable(file).__gc(file)",
    ),
    (
        "file.__tostring",
        "local file = io.open(FOLDER + '/long.lit')",
        "debug.getmetatable(file).__tostring(file)",
    ),
    (
        "package.loadlib",
        "local s = text()",
        "package.loadlib(s, s)",
    ),
    ("debug.gethook", "", "debug.gethook()"),
    (
        "debug.getmetatable",
        "local t = array()",
        "debug.getmetatable(t)",
    ),
    ("debug.getregistry", "", "debug.getregistry()"),
    (
        "debug.getuservalue",
        "local file = io.open(FOLDER + '/long.lit')",
        "debug.getuservalue(file, 0)",
    ),
    (
        "debug.setuservalue",
        "local file = io.open(FOLDER + '/long.lit')",
        "debug.setuservalue(file, 1, 0)",
    ),
];

/// What else a script does whose work grows with its data: a name, a chunk that makes the data,
/// and the code of a function that does the work.
const OTHER_OPERATIONS: &[(&str, &str, &str)] = &[
    // Lookups and stores.
    (
        "a read of a long key",
        "local t, k = {x = 0}, text()",
        "return t[k]",
    ),
    (
        "a store at a long key",
        "local t, k = {}, text()",
        "t[k] = 0",
    ),
    (
        "a read of a tuple as a key",
        "local t, k = {x = 0}, tuple(zeros())",
        "return t[k]",
    ),
    (
        "a read of a long key equal to one there",
        "local t, a, b = {}, text(), text() t[a] = 0 local first = t[b]",
        "return t[b]",
    ),
    (
        "a store that makes a table's parts grow",
        "local t = {} for i = 0, 4096 do t[-1 - i] = i end",
        "t.more = 0",
    ),
    (
        "a chain of __index tables",
        "local t = {} for i = 0, 1500 do t = setmetatable({}, {__index = t}) end",
        "return t.missing",
    ),
    (
        "a chain of __newindex tables",
        "local t = {} for i = 0, 1500 do t = setmetatable({}, {__newindex = t}) end",
        "t.missing = 1",
    ),
    // Formatted strings.
    (
        "the parts of an f-string",
        "local a, b = text(), text()",
        "return f'{a}{b}'",
    ),
    (
        "an f-string's field with a width",
        "local a = text()",
        "return f'{a:>10}'",
    ),
    (
        "an f-string's field with !r",
        "local a = text()",
        "return f'{a!r}'",
    ),
    (
        "an f-string's field that holds a list",
        "local xs = zeros()",
        "return f'{xs}'",
    ),
    (
        "an f-string's field with a long spec",
        "local s = ('0'):rep(100000)",
        "return f'{1:{s}}'",
    ),
    (
        "an f-string's field that holds a set",
        "local xs = numbers()",
        "return f'{xs}'",
    ),
    // Functions that library functions return.
    (
        "a step of string.gmatch",
        "local step = text():gmatch('y')",
        "step()",
    ),
    (
        "a line of io.lines",
        "local line = io.lines(FOLDER + '/long.lit')",
        "line()",
    ),
    (
        "a line of file:lines",
        "local line = io.open(FOLDER + '/long.lit'):lines()",
        "line()",
    ),
    (
        "a step of utf8.codes over many continuation bytes",
        "local s = 'a' + ('\\x80'):rep(100000) local step = utf8.codes(s)",
        "step(s, 0)",
    ),
    // The values wait in a coroutine, so that only what happens to them next counts.
    (
        "a return of many values",
        "local co = coroutine.wrap(function(...) \
         local function pass(...) coroutine.yield() return ... end type(pass(...)) end) \
         co(([0] * 3000):unpack())",
        "co()",
    ),
    (
        "two copies of the values of a named vararg table",
        "local co = coroutine.wrap(function(...t) \
         t.x = 1 coroutine.yield() type(...) type(...) end) \
         co(([0] * 3000):unpack())",
        "co()",
    ),
    // Compiling, collecting garbage, and errors.
    (
        "the finalizers of a loop collection",
        "local t = {} \
         for i = 0, 400 do t[i] = setmetatable({t}, {__gc = function() end}) end \
         collectgarbage() t = nil",
        "collectgarbage()",
    ),
    (
        "the errors caught in a chunk with a long name",
        "local f = load('pcall(error) pcall(function() local x = nil + 1 end) --' + text())",
        "for i = 0, 2 do f() end",
    ),
    (
        "the position that `error` adds in a chunk with a long name",
        "local f = load('pcall(function() error(\"x\") end) --' + text())",
        "f()",
    ),
];

/// Work that its results don't show, because they are short or an error: a name, a chunk that makes
/// the data, and the code of a function that does the work.
///
/// A chunk that an error leaves has a short name of its own here. An error in a chunk without one
/// copies the chunk's whole source as its name, which would stop the script before the work named.
const HIDDEN_WORK: &[(&str, &str, &str)] = &[
    (
        "the search for the end of a pattern's set",
        "local p = '[' + text()",
        "pcall(string.find, 'x', p)",
    ),
    (
        "a replacement string that adds nothing at each match",
        "local s, r = ('x'):rep(20), ('%0'):rep(100)",
        "s:gsub('', r)",
    ),
    (
        "the search for a zero byte that %.1s makes",
        "local s = text()",
        "('%.1s'):format(s)",
    ),
    (
        "the search for a zero byte in a string that z packs",
        "local s = text() + '\\0'",
        "pcall(string.pack, 'z', s)",
    ),
    (
        "the search for the zero byte of a string that z unpacks",
        "local s = text()",
        "pcall(string.unpack, 'z', s)",
    ),
    (
        "the digits of a number in another base",
        "local s = ('0'):rep(100000)",
        "tonumber(s, 16)",
    ),
    (
        "the second name that os.rename gets",
        "local s = text()",
        "os.rename('missing', s)",
    ),
    (
        "the mode that io.open gets",
        "local s = text()",
        "pcall(io.open, 'missing', s)",
    ),
    (
        "the search through a function's locals for one that is active",
        "local f = load('return function(p)' + (' do local x end'):rep(20000) + ' end')()",
        "debug.getlocal(f, 0)",
    ),
    (
        "a separator that package.searchpath doesn't find in the name",
        "local s = text()",
        "package.searchpath('missing', '?', s)",
    ),
    (
        "a replacement that package.searchpath doesn't put in the name",
        "local s = text()",
        "package.searchpath('missing', '?', '.', s)",
    ),
    (
        "the zeros before a size in a pack format",
        "local f = 'i' + ('0'):rep(100000) + '4'",
        "string.packsize(f)",
    ),
    (
        "the search for a function's name in the loaded modules",
        "local rep = string.rep string.rep = nil \
         for i = 0, 2000 do _G[tostring(i)] = i end",
        "pcall(rep)",
    ),
    (
        "a long name in an error's message",
        "local f = load(text() + '()', '=f')",
        "pcall(f)",
    ),
    (
        "the long name of a function that debug.getinfo leaves out",
        "local name = text() \
         local f = load(f'local function {name}() debug.getinfo(1, \"l\") end {name}()')",
        "f()",
    ),
    (
        "the search for the name of a local that is nil",
        "local f = load('local t if t then' + (' do local x end'):rep(20000) \
         + ' end t.x = 0', '=f')",
        "pcall(f)",
    ),
    (
        "the search for the name of a local that can't be closed",
        "local f = load('local t if t then' + (' do local x end'):rep(20000) \
         + ' end local x <close> = 0', '=f')",
        "pcall(f)",
    ),
    (
        "the message of an error that leaves a function of coroutine.wrap",
        "local s = text() local f = coroutine.wrap(function() error(s, 0) end)",
        "pcall(function() f() end)",
    ),
    (
        "the levels that `error` goes down to find a position",
        "local co = coroutine.wrap(function() \
         local function down(n) \
         if n > 0 then down(n - 1) end coroutine.yield() pcall(error, 'x', 4000) coroutine.yield() end \
         down(3000) end) co()",
        "co()",
    ),
    (
        "a long name in an argument error's message",
        "local name = text() _G[name] = string.rep string.rep = nil \
         local f = load(name + '()', '=f')",
        "pcall(f)",
    ),
    (
        "a type's long name in an argument error's message",
        "local t = setmetatable({}, {__name = text()})",
        "pcall(string.rep, t)",
    ),
    (
        "a long mode of a weak table",
        "local m = {__mode = text()}",
        "setmetatable({}, m)",
    ),
    (
        "a source that its mode refuses",
        "local s = text()",
        "load(s, 'chunk', 'b')",
    ),
    (
        "a comparison of two keys that hold one long string many times",
        "local t, a, b = {}, (text(),) * 100, (text(),) * 100 t[a] = 0",
        "return t[b]",
    ),
    (
        "a comparison of sets whose members hold one large tuple",
        "local function make(part) \
         local made = set() for i = 0, 100 do made:add((i, part)) end return made end \
         local a, b = make(tuple(zeros())), make(tuple(zeros()))",
        "return a == b",
    ),
    (
        "a set of equal long strings",
        "local xs = [] for i = 0, 100 do xs:append(text()) end",
        "set(xs)",
    ),
    // Each of these takes a number of steps with a fixed bound, up to 200 calls or 255 variables, so
    // a few of them take more than the limit.
    (
        "the calls of a message handler that fails each time",
        "",
        "for i = 0, 10 do xpcall(error, error) end",
    ),
    (
        "the calls of a native function that is its own metamethod",
        "local meta = {__tostring = tostring} local t = setmetatable({}, meta)",
        "for i = 0, 10 do pcall(tostring, t) end",
    ),
    (
        "the variables that a closure captures",
        "local xs = [] for i = 0, 190 do xs:append(f'v{i}') end local names = (', '):join(xs) \
         local make = load(f'local {names} \
         for i = 0, 50 do local f = function() return {{{names}}} end end')",
        "make()",
    ),
    (
        "what the load of an empty source takes",
        "",
        "for i = 0, 60 do load('') end",
    ),
];

/// Work that no run could finish, on lists and tuples of 60 levels that each hold the level below
/// twice, so that few values are reached in 2^60 ways: a name, a chunk that makes the data, and the
/// code of a function that does the work.
const ENDLESS: &[(&str, &str, &str)] = &[
    ("== of nested lists", NESTED, "return a == b"),
    ("< of nested lists", NESTED, "return a < b"),
    ("== of nested tuples", NESTED, "return p == q"),
    ("<= of nested tuples", NESTED, "return p <= q"),
    ("the text of a nested tuple", NESTED, "return tostring(p)"),
];

/// Makes the lists of [`ENDLESS`], `a` and `b`, and its tuples, `p` and `q`.
const NESTED: &str = "\
local function lists() local xs = [0] for i = 0, 60 do xs = [xs, xs] end return xs end
local function tuples() local xs = (0,) for i = 0, 60 do xs = (xs, xs) end return xs end
local a, b, p, q = lists(), lists(), tuples(), tuples()";

/// What a script does whose work grows with the number of the values `...`, which are [`MANY`]
/// integers that the host gives: a name, a chunk that makes what else it needs, and the code of a
/// function that does the work.
const VARIADIC_OPERATIONS: &[(&str, &str, &str)] = &[
    ("two copies of `...`", "", "type(...) type(...)"),
    (
        "a tail call with many arguments",
        "local function f() end",
        "return f(...)",
    ),
    ("a table of many values", "", "local t = {...}"),
    ("a list of many values", "", "local xs = [...]"),
    ("a tuple of many values", "", "local xs = (0, ...)"),
    (
        "a call through __call with many arguments",
        "local t = setmetatable({}, {__call = type})",
        "t(...)",
    ),
    (
        "a call of a function of coroutine.wrap with many arguments",
        "local f = coroutine.wrap(function() end)",
        "f(...)",
    ),
    (
        "the tabs between many values that print writes",
        "",
        "print(...)",
    ),
];

/// A call that passes the values `...` on, which are [`MANY`] integers that the host gives. `...`
/// counts the copies that it makes, and the call moves none, so the call finishes under [`LIMIT`].
const PASSING_CALL: &[(&str, &str, &str)] = &[("a call with many arguments", "", "type(...)")];

/// What else a script does whose work doesn't grow with its data: a name, a chunk that makes large
/// data, and the code of a function that uses it.
const FIXED_OPERATIONS: &[(&str, &str, &str)] = &[
    (
        "the unary operators on a number",
        "local n = math.mininteger",
        "return -n, +n, ~n, not n",
    ),
    (
        "# of each type that has a length",
        ONE_OF_EACH,
        "return #s, #t, #xs, #ys, #a",
    ),
    (
        "not of each type",
        ONE_OF_EACH,
        "return not s, not t, not xs, not ys, not a",
    ),
    (
        "a conditional expression",
        ONE_OF_EACH,
        "return s if xs else t",
    ),
    (
        "a read and a store of an element",
        ONE_OF_EACH,
        "t[5000] = xs[5000] xs[-1] = ys[-1]",
    ),
    (
        "a step of ipairs and one of pairs over a list",
        "local xs = zeros() \
         local step, state, first = ipairs(xs) local next, inner, start = pairs(xs)",
        "step(state, first) next(inner, start)",
    ),
    (
        "a step of utf8.codes",
        "local step, s, before = utf8.codes(text())",
        "step(s, before)",
    ),
    (
        "a conversion of string.format with more flags than it reads",
        "local f = '%' + ('-'):rep(100000) + 'd'",
        "pcall(string.format, f, 1)",
    ),
];

/// Makes a value of each type that holds others or bytes, all large: a string, a table, a list, a
/// tuple, and a set.
const ONE_OF_EACH: &str =
    "local s, t, xs, ys, a = text(), array(), zeros(), tuple(zeros()), numbers()";

/// Returns a state with every library and file, no limits, and the functions of [`MAKERS`], whose
/// global `FOLDER` names a folder of its own for the test `name`, with `long.lit` in it, and whose
/// input is a line of 100,000 bytes and `cont`. What scripts write is dropped.
fn state(name: &str) -> Lua {
    let folder = folder(name);
    let mut lua = Lua::new(Options::trusted().hash_seed(3)).expect("a state");
    lua.set_output_sink(|_| {});
    lua.set_error_sink(|_| {});
    lua.set_warning_sink(|_| {});
    let line = format!("--{}\ncont\n", "x".repeat(100_000));
    lua.set_input_source(std::io::Cursor::new(line.into_bytes()));
    lua.load(MAKERS).exec().expect("the makers compile");
    let globals = lua.globals().expect("the globals");
    let folder = folder.to_str().expect("the folder's path is UTF-8");
    globals
        .raw_set(&mut lua, "FOLDER", folder)
        .expect("the state has room for the path");
    lua
}

/// Returns the folder of the test `name` in the one Cargo keeps for tests' files, the one that
/// `CARGO_TARGET_TMPDIR` names when the test runs, as `cargo xtask test` sets it on a device, or
/// else the one Cargo fixed when it compiled the test. It holds `long.lit`, a comment of 100,000
/// bytes.
fn folder(name: &str) -> PathBuf {
    let folder = std::env::var_os("CARGO_TARGET_TMPDIR")
        .map_or_else(|| PathBuf::from(env!("CARGO_TARGET_TMPDIR")), PathBuf::from)
        .join(format!("work-units-{name}"));
    fs::create_dir_all(&folder).expect("the folder is made");
    let file = folder.join("long.lit");
    if !file.exists() {
        fs::write(&file, format!("--{}\n", "x".repeat(100_000))).expect("the file is written");
    }
    folder
}

/// One operation of a table above, ready to run.
struct Operation {
    /// What the report calls it.
    name: String,
    /// The chunk that makes its data, with no limits.
    data: String,
    /// The body of the function that does the work, which can use the locals of `data`.
    code: String,
    /// How many values the host gives the function as `...`.
    values: usize,
}

impl Operation {
    /// Returns the operations of `table`, whose functions get `values` values.
    fn all(table: &[(&str, &str, &str)], values: usize) -> Vec<Self> {
        table
            .iter()
            .map(|&(name, data, code)| Self {
                name: name.to_owned(),
                data: data.to_owned(),
                code: code.to_owned(),
                values,
            })
            .collect()
    }

    /// Returns the operations of `table`, a table of operators.
    fn operators(table: &[(&str, &str, &[&str])]) -> Vec<Self> {
        table
            .iter()
            .flat_map(|&(left, right, operators)| {
                operators.iter().map(move |operator| Self {
                    name: format!("{left} {operator} {right}"),
                    data: format!("local a, b = {left}, {right}"),
                    code: format!("return a {operator} b"),
                    values: 0,
                })
            })
            .collect()
    }

    /// Makes the data in a new state for the test `test`, with no limits, then does the work under
    /// `limits`, and returns how it ended.
    fn run(&self, test: &str, limits: Limits) -> Result<(), Error> {
        let mut lua = state(test);
        let source = format!("{}\nreturn function(...) {} end", self.data, self.code);
        let function: Function = lua
            .load(&source)
            .name("=data")
            .eval()
            .unwrap_or_else(|error| panic!("{}: {error}", self.name));
        lua.set_limits(limits);
        function.call(&mut lua, Variadic(vec![Value::Integer(65); self.values]))
    }
}

/// Checks that [`LIMIT`] stops each of `operations` in the test `test`, and that each finishes with
/// no limits. Reports every one that doesn't.
#[track_caller]
fn stops(test: &str, operations: impl IntoIterator<Item = Operation>) {
    let mut wrong = Vec::new();
    for operation in operations {
        let limited = operation.run(test, Limits::none().instructions(LIMIT));
        if limited != Err(Error::Limit(Limit::Instructions(LIMIT))) {
            wrong.push(format!("{}: under the limit: {limited:?}", operation.name));
        }
        let free = operation.run(test, Limits::none());
        if free != Ok(()) {
            wrong.push(format!("{}: with no limit: {free:?}", operation.name));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[test]
fn a_small_limit_stops_each_operator_on_large_operands() {
    stops("operators", Operation::operators(OPERATORS));
}

#[test]
fn a_small_limit_stops_each_library_function_on_large_data() {
    stops(
        "functions",
        Operation::all(FUNCTIONS, 0)
            .into_iter()
            .chain(Operation::all(VARIADIC_FUNCTIONS, MANY)),
    );
}

#[test]
fn a_small_limit_stops_lookups_calls_constructors_compiling_and_collections_on_large_data() {
    stops(
        "others",
        Operation::all(OTHER_OPERATIONS, 0)
            .into_iter()
            .chain(Operation::all(VARIADIC_OPERATIONS, MANY)),
    );
}

#[test]
fn a_small_limit_stops_the_work_that_an_operations_results_do_not_show() {
    stops("hidden", Operation::all(HIDDEN_WORK, 0));
}

#[test]
fn a_limit_stops_work_on_nested_collections_that_would_never_finish() {
    let limit = 100_000;
    for operation in Operation::all(ENDLESS, 0) {
        assert_eq!(
            operation.run("endless", Limits::none().instructions(limit)),
            Err(Error::Limit(Limit::Instructions(limit))),
            "{}",
            operation.name
        );
    }
}

#[test]
fn a_nested_tuple_as_a_key_takes_a_few_units_for_each_level() {
    // A lookup can't stop partway, so it compares each pair of parts once, and finishes.
    let lookup = Operation {
        name: "a lookup of a nested tuple".to_owned(),
        data: format!("{NESTED} local t, u = {{}}, set()"),
        code: "t[p] = 0 u:add(p) return assert(t[q] == 0 and q in u)".to_owned(),
        values: 0,
    };
    assert_eq!(
        lookup.run("nested", Limits::none().instructions(LIMIT)),
        Ok(())
    );
}

#[test]
fn a_small_limit_leaves_the_operations_whose_work_does_not_grow() {
    let mut wrong = Vec::new();
    for operation in Operation::operators(FIXED_OPERATORS)
        .into_iter()
        .chain(Operation::all(FIXED_FUNCTIONS, 0))
        .chain(Operation::all(FIXED_OPERATIONS, 0))
        .chain(Operation::all(PASSING_CALL, MANY))
    {
        let ended = operation.run("fixed", Limits::none().instructions(LIMIT));
        match ended {
            Ok(()) => {}
            // `os.exit` ends the call.
            Err(Error::Exit { .. }) if operation.name == "os.exit" => {}
            _ => wrong.push(format!("{}: {ended:?}", operation.name)),
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// Lists every function that a script reaches by a name, sorted: each global, each field of a
/// library, as `library.field`, each library that can be called, by its own name, each searcher, as
/// `package.searchers[0]`, and each method and metamethod of a file handle, as `file:read` and
/// `file.__gc`. `package.loaded` and `package.preload` hold modules, not functions of `package`.
const NAMES: &str = "\
local names = []
local function add(name, value) if type(value) == 'function' then names:append(name) end end
for name, value in pairs(_G) do
  add(name, value)
  if type(value) == 'table' and name != '_G' then
    local metatable = getmetatable(value)
    if metatable then add(name, metatable.__call) end
    for field, inner in pairs(value) do
      add(name + '.' + field, inner)
      if type(inner) == 'table' and field not in {loaded = 0, preload = 0} then
        for index, searcher in ipairs(inner) do add(f'{name}.{field}[{index}]', searcher) end
      end
    end
  end
end
local file = debug.getmetatable(io.stdout)
for name, method in pairs(file.__index) do add('file:' + name, method) end
for name, method in pairs(file) do add('file.' + name, method) end
names:sort()
return names
";

#[test]
fn every_library_function_is_in_one_of_the_two_groups() {
    let mut lua = Lua::new(Options::trusted().hash_seed(3)).expect("a state");
    let reached: Vec<String> = lua.load(NAMES).eval().expect("the names");
    let mut listed: Vec<&str> = [FUNCTIONS, VARIADIC_FUNCTIONS, FIXED_FUNCTIONS]
        .concat()
        .iter()
        .map(|&(name, _, _)| name)
        .collect();
    listed.sort_unstable();
    assert_eq!(reached, listed);
}

#[test]
fn the_first_call_of_a_new_state_pays_nothing_for_the_collection_it_starts_with() {
    let limits = Limits::none().instructions(10);
    let mut lua = Lua::new(Options::trusted().hash_seed(3).limits(limits)).expect("a state");
    lua.record_collections();
    // The first instruction runs a collection, over all that the libraries made.
    assert_eq!(lua.load("return 1 + 1").eval::<i64>(), Ok(2));
    assert_eq!(lua.collections().len(), 1);
}

/// A clock that stays at the Unix epoch, as that of the web harness's module does, since a state in
/// a browser has no clock of its own.
#[derive(Debug)]
struct Epoch;

impl Clock for Epoch {
    fn time(&self) -> i64 {
        0
    }

    fn processor_time(&self) -> Duration {
        Duration::ZERO
    }
}

#[test]
fn a_script_takes_the_same_instructions_and_work_units_on_every_target() {
    let wrong = wrong_counts(|source, limit| {
        let options = Options::default()
            .hash_seed(0)
            .limits(Limits::none())
            .clock(Epoch)
            .libraries(Libraries::ALL);
        let mut lua = Lua::new(options).expect("a state");
        lua.set_limits(Limits::none().instructions(limit));
        match lua.load(source).name("=counted").exec() {
            Ok(()) => true,
            Err(Error::Limit(Limit::Instructions(_))) => false,
            Err(error) => panic!("{error}\n{source}"),
        }
    });
    assert_eq!(wrong, Vec::<String>::new());
}
