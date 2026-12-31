//! Every operator and every library function of Lunite, and what else a script does that can take
//! long or much memory, each on data as large as a test asks for: the tables that `work_units.rs`,
//! which checks what each counts against the instruction limit, and `process_memory.rs`, which
//! checks what memory each takes, run. `work_units.rs` checks that no library function is missing.

use std::fs::{self, File};
use std::io::{self, BufRead, BufReader, Read};
use std::path::{Path, PathBuf};

use lunite::{Lua, Options};

/// How large the data of the operations is. Scripts see each size as a global of its name in
/// capitals.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Sizes {
    /// The bytes of a long string, of the comment in `long.lit`, and of the line in the input.
    pub(crate) bytes: usize,
    /// The values of a long list, tuple, or table.
    pub(crate) count: usize,
    /// The members of a large set.
    pub(crate) members: usize,
    /// The nodes of a table that one more entry makes grow: a power of two.
    pub(crate) nodes: usize,
    /// The lines of a long source, of a statement each.
    pub(crate) lines: usize,
    /// The local variables, one after another, that a function declares in blocks of their own.
    pub(crate) locals: usize,
    /// The tables of a chain, and half the levels of a deep stack.
    pub(crate) links: usize,
    /// The values of a call that passes many on.
    pub(crate) many: usize,
}

/// What the operations below make their data with, in the sizes that [`Sizes`] gives: a string, a
/// list and a table of zeros, a set of numbers, and a function whose code takes many lines.
const MAKERS: &str = "\
global function text() return ('x'):rep(BYTES) end
global function zeros() return [0] * COUNT end
global function array()
  local made = table.create(COUNT)
  for i = 0, COUNT do made[i] = 0 end
  return made
end
global function numbers() local made = set() for i = 0, MEMBERS do made:add(i) end return made end
global function code() return load(('x = 1\\n'):rep(LINES)) end
";

/// Two operands that are both large, or one large and one small, each made anew, with the
/// operators whose work grows with them.
pub(crate) const OPERATORS: &[(&str, &str, &[&str])] = &[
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
    ("[0]", "COUNT", &["*"]),
    ("COUNT", "[0]", &["*"]),
    ("1", "zeros()", &["in", "not in"]),
    (
        "tuple(zeros())",
        "tuple(zeros())",
        &["+", "==", "!=", "<", "<=", ">", ">="],
    ),
    ("(0,)", "COUNT", &["*"]),
    ("COUNT", "(0,)", &["*"]),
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
pub(crate) const FIXED_OPERATORS: &[(&str, &str, &[&str])] = &[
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
/// error's message, so `pcall` catches it. `FOLDER` holds `long.lit`, whose text is one long
/// comment.
pub(crate) const FUNCTIONS: &[(&str, &str, &str)] = &[
    (
        "collectgarbage",
        // The first collection leaves nothing that allocations paid for, and the second visits
        // each table that `t` held.
        "local t = {} for i = 0, MEMBERS do t[i] = {t} end collectgarbage() t = nil",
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
    ("next", "local t = table.create(COUNT)", "next(t)"),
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
    ("tonumber", "local s = ('0'):rep(BYTES)", "tonumber(s)"),
    ("tostring", "local xs = zeros()", "tostring(xs)"),
    ("warn", "local s = text()", "warn(s)"),
    ("string.byte", "local s = text()", "s:byte(0, COUNT)"),
    ("string.dump", "local f = code()", "string.dump(f)"),
    ("string.find", "local s = text()", "s:find('y')"),
    ("string.format", "local s = text()", "('%s'):format(s)"),
    ("string.gsub", "local s = text()", "s:gsub('y', '')"),
    ("string.join", "local xs = ['x'] * COUNT", "(','):join(xs)"),
    ("string.lower", "local s = text()", "s:lower()"),
    ("string.match", "local s = text()", "s:match('y')"),
    ("string.pack", "local s = text()", "string.pack('z', s)"),
    (
        "string.packsize",
        "local s = ('b'):rep(COUNT)",
        "string.packsize(s)",
    ),
    ("string.rep", "", "('x'):rep(BYTES)"),
    ("string.reverse", "local s = text()", "s:reverse()"),
    ("string.sub", "local s = text()", "s:sub(1)"),
    (
        "string.unpack",
        "local s = text() + '\\0'",
        "string.unpack('z', s)",
    ),
    ("string.upper", "local s = text()", "s:upper()"),
    ("table.concat", "local t = {'x', text()}", "table.concat(t)"),
    ("table.create", "", "table.create(COUNT)"),
    ("table.insert", "local t = array()", "table.insert(t, 0, 1)"),
    (
        "table.move",
        "local t = array()",
        "table.move(t, 0, COUNT, 1)",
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
         for i = 0, MEMBERS do if i != kept then a:remove(i) end end",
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
        "utf8.codepoint(s, 0, COUNT)",
    ),
    ("utf8.len", "local s = text()", "utf8.len(s)"),
    ("utf8.offset", "local s = text()", "utf8.offset(s, BYTES)"),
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
         co(([0] * MANY):unpack())",
        "co()",
    ),
    // The state's input is a long line, a comment, then `cont`.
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
/// `...`, which are [`Sizes::many`] integers that the caller gives.
pub(crate) const VARIADIC_FUNCTIONS: &[(&str, &str, &str)] = &[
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
pub(crate) const FIXED_FUNCTIONS: &[(&str, &str, &str)] = &[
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
pub(crate) const OTHER_OPERATIONS: &[(&str, &str, &str)] = &[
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
        "local t = {} for i = 0, NODES do t[-1 - i] = i end",
        "t.more = 0",
    ),
    (
        "a chain of __index tables",
        "local t = {} for i = 0, LINKS do t = setmetatable({}, {__index = t}) end",
        "return t.missing",
    ),
    (
        "a chain of __newindex tables",
        "local t = {} for i = 0, LINKS do t = setmetatable({}, {__newindex = t}) end",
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
        "local s = ('0'):rep(BYTES)",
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
        "local s = 'a' + ('\\x80'):rep(BYTES) local step = utf8.codes(s)",
        "step(s, 0)",
    ),
    // The stack of a new coroutine is short, so what a function pushes makes it grow.
    (
        "the values that table.unpack pushes on a new stack",
        "local t = array()",
        "coroutine.wrap(table.unpack)(t)",
    ),
    (
        "the values that utf8.codepoint pushes on a new stack",
        "local s = text()",
        "coroutine.wrap(utf8.codepoint)(s, 0, COUNT)",
    ),
    // The values wait in a coroutine, so that only what happens to them next counts.
    (
        "a return of many values",
        "local co = coroutine.wrap(function(...) \
         local function pass(...) coroutine.yield() return ... end type(pass(...)) end) \
         co(([0] * MANY):unpack())",
        "co()",
    ),
    (
        "two copies of the values of a named vararg table",
        "local co = coroutine.wrap(function(...t) \
         t.x = 1 coroutine.yield() type(...) type(...) end) \
         co(([0] * MANY):unpack())",
        "co()",
    ),
    // Compiling, collecting garbage, and errors.
    (
        "the pieces that load gets from a function",
        "local s, n = '--' + text(), 0",
        "load(function() nonlocal n n = n + 1 return s if n < 3 else nil end)",
    ),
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
        "the warning of a finalizer's error with a long message",
        "local s = text() local meta = {__gc = function() error(s, 0) end}",
        "setmetatable({}, meta)",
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
pub(crate) const HIDDEN_WORK: &[(&str, &str, &str)] = &[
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
        "local s = ('0'):rep(BYTES)",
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
    ("the name that load gets", "local s = text()", "load('', s)"),
    (
        "the mode that load gets",
        "local s = text()",
        "load('', 'chunk', s)",
    ),
    (
        "the mode that loadfile gets",
        "local s = text()",
        "loadfile('missing', s)",
    ),
    (
        "the search through a function's locals for one that is active",
        "local f = load('return function(p)' + (' do local x end'):rep(LOCALS) + ' end')()",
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
        "local f = 'i' + ('0'):rep(BYTES) + '4'",
        "string.packsize(f)",
    ),
    (
        "the search for a function's name in the loaded modules",
        "local seek = io.stdout.seek for i = 0, MEMBERS do _G[tostring(i)] = i end",
        "pcall(seek)",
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
        "the long name of a local that debug.getlocal finds at a level",
        "local f = load('local ' + text() + ' = 0 debug.getlocal(1, 0)')",
        "f()",
    ),
    (
        "the search for the name of a local that is nil",
        "local f = load('local t if t then' + (' do local x end'):rep(LOCALS) \
         + ' end t.x = 0', '=f')",
        "pcall(f)",
    ),
    (
        "the search for the name of a local that can't be closed",
        "local f = load('local t if t then' + (' do local x end'):rep(LOCALS) \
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
         if n > 0 then down(n - 1) end coroutine.yield() pcall(error, 'x', LINKS * 3) coroutine.yield() end \
         down(LINKS * 2) end) co()",
        "co()",
    ),
    (
        "a long name in an argument error's message",
        "local name = text() _G[name] = io.stdout.seek local f = load(name + '()', '=f')",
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
    // Each of these takes a number of steps with a fixed bound, up to 200 calls or 255 variables,
    // so a few of them take more than the limit.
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

/// What a script does whose work grows with the number of the values `...`, which are
/// [`Sizes::many`] integers that the caller gives: a name, a chunk that makes what else it needs,
/// and the code of a function that does the work.
pub(crate) const VARIADIC_OPERATIONS: &[(&str, &str, &str)] = &[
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

/// A call that passes the values `...` on, which are [`Sizes::many`] integers that the caller
/// gives. `...` counts the copies that it makes, and the call moves none, so that its work doesn't
/// grow.
pub(crate) const PASSING_CALL: &[(&str, &str, &str)] =
    &[("a call with many arguments", "", "type(...)")];

/// What else a script does whose work doesn't grow with its data: a name, a chunk that makes large
/// data, and the code of a function that uses it.
pub(crate) const FIXED_OPERATIONS: &[(&str, &str, &str)] = &[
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
        "the ID that %p gives a table",
        "local t = array()",
        "('%p'):format(t)",
    ),
    (
        "a conversion of string.format with more flags than it reads",
        "local f = '%' + ('-'):rep(BYTES) + 'd'",
        "pcall(string.format, f, 1)",
    ),
];

/// Makes a value of each type that holds others or bytes, all large: a string, a table, a list, a
/// tuple, and a set.
const ONE_OF_EACH: &str =
    "local s, t, xs, ys, a = text(), array(), zeros(), tuple(zeros()), numbers()";

/// Returns a state made with `options`, with every library and file, whose scripts make data of
/// `sizes` with the functions of [`MAKERS`]. Its global `FOLDER` names `folder`, and its input is a
/// long line, a comment, and then `cont`. What scripts write is dropped.
pub(crate) fn state(options: Options, sizes: Sizes, folder: &Path) -> Lua {
    let mut lua = Lua::new(options).expect("a state");
    lua.set_output_sink(|_| {});
    lua.set_error_sink(|_| {});
    lua.set_warning_sink(|_| {});
    lua.set_input_source(input(sizes));
    let globals = lua.globals().expect("the globals");
    let set = |lua: &mut Lua, name: &str, size: usize| {
        let size = i64::try_from(size).expect("a small size");
        globals.raw_set(lua, name, size).expect("a store");
    };
    set(&mut lua, "BYTES", sizes.bytes);
    set(&mut lua, "COUNT", sizes.count);
    set(&mut lua, "MEMBERS", sizes.members);
    set(&mut lua, "NODES", sizes.nodes);
    set(&mut lua, "LINES", sizes.lines);
    set(&mut lua, "LOCALS", sizes.locals);
    set(&mut lua, "LINKS", sizes.links);
    set(&mut lua, "MANY", sizes.many);
    let folder = folder.to_str().expect("the folder's path is UTF-8");
    globals
        .raw_set(&mut lua, "FOLDER", folder)
        .expect("the state has room for the path");
    lua.load(MAKERS).exec().expect("the makers compile");
    lua
}

/// Returns the input that [`state`] gives a state. Neither its line nor the copy of that line in a
/// file is ever in the test's own memory as a whole.
pub(crate) fn input(sizes: Sizes) -> impl BufRead {
    BufReader::new(comment(sizes).chain(&b"cont\n"[..]))
}

/// Returns a line that is a comment of [`Sizes::bytes`] bytes, piece by piece.
fn comment(sizes: Sizes) -> impl Read {
    let bytes = u64::try_from(sizes.bytes).expect("a small size");
    (&b"--"[..])
        .chain(io::repeat(b'x').take(bytes))
        .chain(&b"\n"[..])
}

/// Returns the folder of the test `name` in the one Cargo keeps for tests' files, the one that
/// `CARGO_TARGET_TMPDIR` names when the test runs, as `cargo xtask test` sets it on a device, or
/// else the one Cargo fixed when it compiled the test. It holds `long.lit`, whose only line is a
/// comment of [`Sizes::bytes`] bytes.
pub(crate) fn folder(name: &str, sizes: Sizes) -> PathBuf {
    let folder = std::env::var_os("CARGO_TARGET_TMPDIR")
        .map_or_else(|| PathBuf::from(env!("CARGO_TARGET_TMPDIR")), PathBuf::from)
        .join(name);
    fs::create_dir_all(&folder).expect("the folder is made");
    let file = folder.join("long.lit");
    if !file.exists() {
        let mut file = File::create(&file).expect("the file is made");
        io::copy(&mut comment(sizes), &mut file).expect("the file is written");
    }
    folder
}

/// One operation of a table above, ready to run.
#[derive(Clone, Debug)]
pub(crate) struct Operation {
    /// What a report calls it.
    pub(crate) name: String,
    /// The chunk that makes its data.
    pub(crate) data: String,
    /// The body of the function that does the work, which can use the locals of `data`.
    pub(crate) code: String,
    /// How many values the function gets as `...`.
    pub(crate) values: usize,
}

impl Operation {
    /// Returns the operations of `table`, whose functions get `values` values.
    pub(crate) fn all(table: &[(&str, &str, &str)], values: usize) -> Vec<Self> {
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
    pub(crate) fn operators(table: &[(&str, &str, &[&str])]) -> Vec<Self> {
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
}
