//! Scripts that nest calls through Rust as deep as the VM lets them, each through another function
//! that calls a script back, with which a test checks that a thread with the stack that the
//! documents give holds them (ADR-0110: 200 nested calls in 1 MB of stack). It is a module of its
//! own, and in the test kit, because two runners check the same list: a test of `lunite`, on every
//! target that runs Rust's tests, and the module of the web harness, in a browser.
//!
//! A script's call of a function such as `table.sort`, which calls the script's comparator, takes
//! room on the native stack, the one that Rust's functions use, until the comparator returns. A
//! stack that overflows ends the process, and no test catches that, so a runner gives each script a
//! thread with the script's name, which one of the process's last messages then shows.

use std::io::{self, Cursor, Read};
use std::{thread, vec};

/// The bytes of native stack that the documents tell a host to give a thread that runs a state, by
/// the kind of build: a debug build's functions take more of it than a release build's.
const DOCUMENTED_STACK: usize = if cfg!(debug_assertions) {
    4 << 20
} else {
    1 << 20
};

/// The most levels that a script nests below its `pcall`, when each level is one nested call: the
/// VM's limit is 200 nested calls, and the `pcall` is one.
const LEVELS: usize = 199;

/// What a script gets when it nests one level more than the limit allows.
const OVERFLOW: &str = "C stack overflow";

/// What a script's run gives when its calls reached the depth it asked for and returned.
const REACHED: &str = "reached the bottom";

/// What a script's run gives when its calls returned without reaching that depth, because the
/// function that calls the script reports an error in another way than by raising it.
const STOPPED: &str = "stopped above the bottom";

/// The text of the module that a script requires, or the file it runs, to nest its next call: the
/// function `deep`, which nests the calls, is a global in every script.
pub const NESTED_MODULE: &str = "return deep()";

/// Where the text that a script runs comes from, when the standard input gives it.
#[derive(Clone, Copy, Debug)]
enum Reads {
    /// The script reads nothing.
    Nothing,
    /// [`NESTED_MODULE`] and the end of the input, again and again, for a function that runs what
    /// it reads up to there.
    Modules,
    /// This command on a line for each level, for `debug.debug`, and then `cont` on as many lines,
    /// which end the `debug.debug` of each level.
    Commands(&'static str),
}

/// One way in which Rust calls a script back, and a script that nests calls through it.
#[derive(Clone, Copy, Debug)]
struct Nested {
    /// The function that calls the script, and what it calls, which name the script in a report.
    name: &'static str,
    /// What the script does first, once `deep` is defined, with a table `mt` for a metatable.
    setup: &'static str,
    /// What `deep` does to nest one more level: it has the function call `deep`.
    body: &'static str,
    /// The value that `deep` returns at the bottom, where it nests no further.
    bottom: &'static str,
    /// The most levels that nest, each of which may be more than one nested call.
    levels: usize,
    /// What the script gets from that many levels.
    at_limit: &'static str,
    /// What the script gets from one more.
    past_limit: &'static str,
    /// What it reads from the standard input.
    reads: Reads,
}

impl Nested {
    /// A script whose `deep` nests one more level with `body`, one nested call, and returns
    /// `bottom` at the bottom.
    const fn new(name: &'static str, bottom: &'static str, body: &'static str) -> Self {
        Self {
            name,
            setup: "",
            body,
            bottom,
            levels: LEVELS,
            at_limit: REACHED,
            past_limit: OVERFLOW,
            reads: Reads::Nothing,
        }
    }

    /// The same script, which does `setup` first.
    const fn after(self, setup: &'static str) -> Self {
        Self { setup, ..self }
    }

    /// The same script, each of whose levels is `calls` nested calls.
    const fn calls_each(self, calls: usize) -> Self {
        let levels = LEVELS / calls;
        Self { levels, ..self }
    }

    /// The same script, which gets `at_limit` where another one reaches the bottom.
    const fn ends_with(self, at_limit: &'static str) -> Self {
        Self { at_limit, ..self }
    }

    /// The same script, which reads `reads`, and whose function reports an error on the standard
    /// error stream when `past_limit` is [`STOPPED`].
    const fn reading(self, reads: Reads, past_limit: &'static str) -> Self {
        Self {
            reads,
            past_limit,
            ..self
        }
    }

    /// Returns the script's text. It nests one level more than the limit allows, then as many as
    /// it allows, and returns what it got from each, so it shows too that the state goes on after
    /// the error. At the bottom it does the work that calls no script and takes the most of the
    /// native stack: hashing a tuple, matching a pattern, and reading a source, each nested as deep
    /// as it can be.
    fn script(&self) -> String {
        let Self {
            setup,
            body,
            bottom,
            levels,
            ..
        } = self;
        let past = levels + 1;
        format!(
            "\
local mt, left = {{}}, {{n = 0}}
local function deepest()
  local nested = (1,)
  for i = 0, 199 do nested = (nested,) end
  assert(({{[nested] = true}})[nested])
  assert(('a'):rep(400):find(('a?'):rep(199)) == 0)
  assert(load(('if x then '):rep(196) + ('end '):rep(196)))
end
local function deep(...)
  if left.n <= 0 then
    if left.n == 0 then
      left.n = -1
      deepest()
    end
    return {bottom}
  end
  left.n = left.n - 1
  {body}
end
_G.deep = deep
{setup}
local function nest(levels)
  left.n = levels
  local ok, message = pcall(deep)
  if not ok then return (message:gsub('main:%d+: ', '')) end
  return left.n < 0 and '{REACHED}' or '{STOPPED}'
end
return f'{{nest({past})}}, then {{nest({levels})}}'
"
        )
    }

    /// Returns what the script returns when its calls nest as deep as the limit allows, and no
    /// deeper.
    fn expected(&self) -> String {
        format!("{}, then {}", self.past_limit, self.at_limit)
    }

    /// Returns the script's standard input.
    fn input(&self) -> Input {
        let runs = [self.levels + 1, self.levels];
        let texts = match self.reads {
            Reads::Nothing => Vec::new(),
            Reads::Modules => vec![NESTED_MODULE.to_owned(); runs.iter().sum()],
            Reads::Commands(command) => vec![
                runs.map(|run| format!("{command}\n").repeat(run) + &"cont\n".repeat(run))
                    .concat(),
            ],
        };
        Input {
            text: Cursor::new(String::new()),
            rest: texts.into_iter(),
            ended: true,
        }
    }
}

/// The standard input of a script that [`wrong_nestings`] runs: some texts, with the end of the
/// input after each, as a terminal gives it for each Ctrl+D.
#[derive(Debug)]
pub struct Input {
    /// The text it gives now.
    text: Cursor<String>,
    /// The texts after it.
    rest: vec::IntoIter<String>,
    /// Whether it has given the end of the input after `text`.
    ended: bool,
}

impl Read for Input {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        if self.ended {
            self.text = Cursor::new(self.rest.next().unwrap_or_default());
        }
        let read = self.text.read(buffer);
        self.ended = matches!(read, Ok(0));
        read
    }
}

/// Each function of the library that calls a script back, or runs its metamethods, from Rust, with
/// each thing it may call; the instructions that do; and the functions of a host. The first name in
/// each script's name is the function's.
const SCRIPTS: [Nested; 66] = [
    // The base library.
    Nested::new(
        "assert, __bool",
        "true",
        "assert(setmetatable({}, {__bool = deep})) return true",
    ),
    Nested::new("dofile", "nil", "dofile()").reading(Reads::Modules, OVERFLOW),
    Nested::new(
        "format, __format",
        "'text'",
        "return format(setmetatable({}, {__format = deep}), 'x')",
    ),
    Nested::new(
        "ipairs, __index",
        "nil",
        "for _ in ipairs(setmetatable({}, {__index = deep})) do end",
    ),
    Nested::new("load, a reader", "nil", "assert(load(deep))"),
    Nested::new(
        "pairs, __pairs",
        "next",
        "pairs(setmetatable({}, {__pairs = deep})) return next",
    ),
    Nested::new(
        "print, __tostring",
        "'text'",
        "print(setmetatable({}, {__tostring = deep})) return 'text'",
    ),
    Nested::new(
        "tostring, __tostring",
        "'text'",
        "return tostring(setmetatable({}, {__tostring = deep}))",
    ),
    Nested::new(
        "tostring, a list's element",
        "'text'",
        "return tostring([setmetatable({}, {__tostring = deep})])",
    )
    .calls_each(2),
    Nested::new(
        "tostring, a set's member",
        "'text'",
        "return tostring(set([setmetatable({}, {__tostring = deep})]))",
    )
    .calls_each(2),
    // The `string` and `utf8` libraries.
    Nested::new(
        "string.dump, __bool",
        "true",
        "string.dump(deep, setmetatable({}, {__bool = deep})) return true",
    ),
    Nested::new(
        "string.find, __bool",
        "true",
        "('x'):find('x', 0, setmetatable({}, {__bool = deep})) return true",
    ),
    Nested::new(
        "string.format, __tostring",
        "'text'",
        "return ('%s'):format(setmetatable({}, {__tostring = deep}))",
    ),
    Nested::new(
        "string.gsub, a function",
        "'y'",
        "return (('x'):gsub('x', deep))",
    ),
    Nested::new(
        "string.gsub, __index",
        "'y'",
        "return (('x'):gsub('x', setmetatable({}, {__index = deep})))",
    ),
    Nested::new(
        "utf8.len, __bool",
        "true",
        "utf8.len('x', 0, 1, setmetatable({}, {__bool = deep})) return true",
    ),
    // The `table` library.
    Nested::new(
        "table.concat, __index",
        "'text'",
        "return table.concat(setmetatable({}, {__index = deep, __len = function() return 2 end}))",
    ),
    Nested::new(
        "table.insert, __newindex",
        "nil",
        "table.insert(setmetatable({}, {__newindex = deep}), 1)",
    ),
    Nested::new(
        "table.move, __eq",
        "true",
        "table.move(setmetatable({1, 2}, mt), 0, 2, 1, setmetatable({}, mt)) return true",
    )
    .after("mt.__eq = deep"),
    Nested::new(
        "table.move, __index",
        "1",
        "table.move(setmetatable({}, {__index = deep}), 0, 2, 5) return 1",
    ),
    Nested::new(
        "table.remove, __index",
        "1",
        "table.remove(setmetatable({}, {__index = deep, __len = function() return 2 end})) return 1",
    ),
    Nested::new(
        "table.sort, a comparator",
        "false",
        "table.sort({2, 1}, deep) return false",
    ),
    Nested::new(
        "table.sort, a comparator that many elements call",
        "false",
        "\
local calls, numbers = {n = 0}, {}
for i = 0, 128 do numbers[i] = i end
table.sort(numbers, function(a, b)
  calls.n = calls.n + 1
  if calls.n == 262 then deep() end
  return a < b
end)",
    ),
    Nested::new(
        "table.sort, __bool of a comparator's result",
        "true",
        "table.sort({2, 1}, function() return setmetatable({}, {__bool = deep}) end) return true",
    ),
    Nested::new(
        "table.sort, __index",
        "1",
        "\
table.sort(setmetatable({}, {
  __index = deep, __newindex = function() end, __len = function() return 2 end,
}))
return 1",
    ),
    Nested::new(
        "table.sort, __lt",
        "false",
        "table.sort({setmetatable({}, mt), setmetatable({}, mt)}) return false",
    )
    .after("mt.__lt = deep"),
    Nested::new(
        "table.sort, __newindex",
        "nil",
        "\
table.sort(setmetatable({}, {
  __index = function(_, key) return -key end, __newindex = deep, __len = function() return 2 end,
}))",
    ),
    Nested::new(
        "table.unpack, __index",
        "1",
        "table.unpack(setmetatable({}, {__index = deep}), 0, 2) return 1",
    ),
    Nested::new(
        "table.unpack, __len",
        "0",
        "table.unpack(setmetatable({}, {__len = deep})) return 0",
    ),
    // The `list` and `tuple` libraries.
    Nested::new(
        "list.count, __eq",
        "true",
        "([setmetatable({}, mt)]):count(setmetatable({}, mt)) return true",
    )
    .after("mt.__eq = deep"),
    Nested::new(
        "list.index, __eq",
        "true",
        "([setmetatable({}, mt)]):index(setmetatable({}, mt)) return true",
    )
    .after("mt.__eq = deep"),
    Nested::new(
        "list.remove, __eq",
        "true",
        "([setmetatable({}, mt)]):remove(setmetatable({}, mt)) return true",
    )
    .after("mt.__eq = deep"),
    Nested::new("list.sort, a key", "1", "([2, 1]):sort(deep) return 1"),
    Nested::new(
        "list.sort, __bool",
        "true",
        "([2, 1]):sort(nil, setmetatable({}, {__bool = deep})) return true",
    ),
    Nested::new(
        "list.sort, __lt",
        "false",
        "([setmetatable({}, mt), setmetatable({}, mt)]):sort() return false",
    )
    .after("mt.__lt = deep"),
    Nested::new(
        "list.sort, __lt of an element's element",
        "false",
        "([ [setmetatable({}, mt)], [setmetatable({}, mt)] ]):sort() return false",
    )
    .after("mt.__lt, mt.__eq = deep, function() return false end"),
    Nested::new(
        "tuple.index, __eq",
        "true",
        "((setmetatable({}, mt),)):index(setmetatable({}, mt)) return true",
    )
    .after("mt.__eq = deep"),
    // The `math` and `os` libraries.
    Nested::new(
        "math.max, __lt",
        "false",
        "math.max(setmetatable({}, mt), setmetatable({}, mt)) return false",
    )
    .after("mt.__lt = deep"),
    Nested::new(
        "math.min, __lt",
        "false",
        "math.min(setmetatable({}, mt), setmetatable({}, mt)) return false",
    )
    .after("mt.__lt = deep"),
    Nested::new(
        "os.exit, __bool",
        "nil",
        "os.exit(0, setmetatable({}, {__bool = deep}))",
    )
    .ends_with("'__bool' must return a boolean, not a nil value"),
    Nested::new(
        "os.time, __bool",
        "true",
        "\
os.time({year = 2026, month = 1, day = 1, isdst = setmetatable({}, {__bool = deep})})
return true",
    ),
    Nested::new(
        "os.time, __index",
        "1",
        "os.time(setmetatable({}, {__index = deep})) return 1",
    ),
    // `require`, by where it finds the module.
    Nested::new(
        "require, a crate's module",
        "nil",
        "require('nested_crate')",
    ),
    Nested::new("require, a file", "nil", "require('nested_file')"),
    Nested::new("require, a host's module", "nil", "require('nested_host')"),
    Nested::new("require, package.preload", "nil", "require('m')")
        .after("package.preload.m = deep"),
    Nested::new(
        "require, __index of package.loaded",
        "1",
        "return require('m')",
    )
    .after("setmetatable(package.loaded, {__index = deep})"),
    Nested::new(
        "require, __newindex of package.loaded",
        "nil",
        "require('m')",
    )
    .after(
        "\
package.preload.m = function() return 1 end
setmetatable(package.loaded, {__newindex = deep})",
    ),
    Nested::new(
        "require, __index of package.preload",
        "function() end",
        "require('m') return function() end",
    )
    .after("setmetatable(package.preload, {__index = deep})")
    .calls_each(2),
    // Only the host, or a script with the `debug` library, gives `package` a metatable (ADR-0098).
    Nested::new("require, package.path", "''", "require('m') return ''")
        .after(
            "\
package.path = nil
debug.setmetatable(package, {__index = deep})
package.searchers[2] = function() return function() end end",
        )
        .calls_each(2),
    Nested::new(
        "require, package.searchers",
        "{function() return function() end end}",
        "require('m') return {function() return function() end end}",
    )
    .after("package.searchers = nil debug.setmetatable(package, {__index = deep})"),
    Nested::new(
        "require, a searcher",
        "function() end",
        "require('m') return function() end",
    )
    .after("package.searchers = {deep}"),
    // The `debug` library, whose hooks run again in each coroutine.
    Nested::new("debug.debug", "nil", "debug.debug()").reading(Reads::Commands("deep()"), STOPPED),
    Nested::new(
        "debug.debug, __tostring of an error",
        "'text'",
        "debug.debug() return 'text'",
    )
    .reading(
        Reads::Commands("error(setmetatable({}, {__tostring = deep}))"),
        STOPPED,
    ),
    Nested::new(
        "debug.sethook, a call",
        "nil",
        "\
local co = coroutine.create(function() end)
debug.sethook(co, deep, 'c')
assert(coroutine.resume(co))",
    )
    .calls_each(2),
    Nested::new(
        "debug.sethook, a line",
        "nil",
        "\
local co = coroutine.create(function() local x = 1 end)
debug.sethook(co, deep, 'l')
assert(coroutine.resume(co))",
    )
    .calls_each(2),
    Nested::new(
        "debug.sethook, a return",
        "nil",
        "\
local co = coroutine.create(function() end)
debug.sethook(co, deep, 'r')
assert(coroutine.resume(co))",
    )
    .calls_each(2),
    // The instructions that write text.
    Nested::new(
        "an f-string's field",
        "'text'",
        "return f'{setmetatable({}, {__tostring = deep})} text'",
    ),
    Nested::new(
        "an f-string's field with !r",
        "'text'",
        "return f'{setmetatable({}, {__tostring = deep})!r}'",
    ),
    Nested::new(
        "an f-string's field with a spec",
        "'text'",
        "return f'{setmetatable({}, {__format = deep}):x}'",
    ),
    Nested::new(
        "an f-string's field, a number",
        "'text'",
        "return f'{1} text'",
    )
    .after("debug.setmetatable(0, {__tostring = deep})"),
    // A host's functions, and those of its userdata.
    Nested::new("a Rust function", "nil", "call(deep)"),
    Nested::new("a Rust function, a chunk", "nil", "call(load('deep()'))"),
    Nested::new("a userdata's method", "nil", "object:call(deep)"),
    Nested::new("a userdata's __call", "nil", "object(deep)"),
    Nested::new("a userdata's __index", "nil", "local _ = object[deep]").calls_each(3),
];

/// Runs `run` on a thread of its own, named `name`, with as much stack as the documents tell a host
/// to give a thread that runs a state, 1 MB in a release build and 4 MB in a debug build, and
/// returns what it returns. If the stack is too small, the process ends with a message that names
/// the thread.
///
/// # Panics
///
/// Panics when `run` does, and when the system starts no thread, as in a browser.
///
/// # Example
///
/// ```
/// assert_eq!(lunite_testkit::on_documented_stack("adds", || 1 + 1), 2);
/// ```
pub fn on_documented_stack<T: Send + 'static>(
    name: &str,
    run: impl FnOnce() -> T + Send + 'static,
) -> T {
    thread::Builder::new()
        .name(name.to_owned())
        .stack_size(DOCUMENTED_STACK)
        .spawn(run)
        .expect("the thread starts")
        .join()
        .expect("the thread ends without a panic")
}

/// Checks that calls nest as deep as the VM's limit allows, and no deeper, through each function
/// that calls a script back from Rust, with `run`, which runs a script, given its name, its text,
/// and its standard input, and returns the text that the script returns, or its error's message.
/// Returns a line for each script that gave something else than it must.
///
/// `run` must run each script in a fresh state with every library and no limits, and drop what the
/// script writes. The state must also have:
///
/// - the global `call`, a Rust function that calls the function it gets;
/// - the global `object`, a userdata whose method `call`, whose `__call`, and whose `__index` call
///   the function they get;
/// - the modules `nested_host`, which the host adds, `nested_crate`, the root module of a script
///   crate, and `nested_file`, a file, each with the text [`NESTED_MODULE`].
pub fn wrong_nestings(
    mut run: impl FnMut(&'static str, String, Input) -> Result<String, String>,
) -> Vec<String> {
    SCRIPTS
        .iter()
        .filter_map(|nested| {
            let expected = nested.expected();
            let got = run(nested.name, nested.script(), nested.input());
            (got.as_ref() != Ok(&expected))
                .then(|| format!("{}: {got:?}, and not {expected:?}", nested.name))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;
    use std::io::Read;
    use std::{iter, thread};

    use super::{
        Input, NESTED_MODULE, Nested, OVERFLOW, Reads, SCRIPTS, STOPPED, on_documented_stack,
        wrong_nestings,
    };

    /// Returns what the script `name` of the list must give.
    fn expected(name: &str) -> String {
        SCRIPTS
            .iter()
            .find(|nested| nested.name == name)
            .map(Nested::expected)
            .expect("a script of the list")
    }

    /// Returns each text that `input` gives up to an end of the input, until it gives an empty one.
    fn texts(mut input: Input) -> Vec<String> {
        iter::from_fn(|| {
            let mut text = String::new();
            input.read_to_string(&mut text).expect("the input is text");
            (!text.is_empty()).then_some(text)
        })
        .collect()
    }

    #[test]
    fn a_runner_whose_calls_nest_as_they_must_gets_no_line() {
        assert_eq!(
            wrong_nestings(|name, _, _| Ok(expected(name))),
            Vec::<String>::new()
        );
    }

    #[test]
    fn a_script_that_gives_something_else_or_fails_gets_a_line() {
        assert_eq!(
            wrong_nestings(|name, _, _| match name {
                "dofile" => Ok("reached the bottom, then reached the bottom".to_owned()),
                "debug.debug" => Err("main:1: stop".to_owned()),
                name => Ok(expected(name)),
            }),
            [
                "dofile: Ok(\"reached the bottom, then reached the bottom\"), and not \
                 \"C stack overflow, then reached the bottom\"",
                "debug.debug: Err(\"main:1: stop\"), and not \
                 \"stopped above the bottom, then reached the bottom\"",
            ]
        );
    }

    #[test]
    fn each_script_of_the_list_has_a_name_of_its_own() {
        let names: HashSet<&str> = SCRIPTS.iter().map(|nested| nested.name).collect();
        assert_eq!(names.len(), SCRIPTS.len());
    }

    #[test]
    fn a_script_nests_one_level_past_the_limit_and_then_up_to_it() {
        // Two nested calls for each level leave room for 99 levels below the `pcall`.
        let nested = Nested::new("a function, what it calls", "'bottom'", "return call(deep)")
            .after("mt.__eq = deep")
            .calls_each(2)
            .ends_with("an error of its own")
            .reading(Reads::Nothing, STOPPED);
        let script = nested.script();
        assert!(script.contains(
            "\n    return 'bottom'\n  end\n  left.n = left.n - 1\n  return call(deep)\nend\n\
             _G.deep = deep\nmt.__eq = deep\nlocal function nest(levels)\n"
        ));
        assert!(script.ends_with("\nreturn f'{nest(100)}, then {nest(99)}'\n"));
        assert_eq!(
            nested.expected(),
            "stopped above the bottom, then an error of its own"
        );
        assert_eq!(texts(nested.input()), Vec::<String>::new());
    }

    #[test]
    fn a_script_that_runs_its_input_gets_a_text_for_each_level() {
        // 4 levels, one more than the limit allows, and then 3.
        let nested = Nested::new("dofile", "nil", "dofile()")
            .calls_each(66)
            .reading(Reads::Modules, OVERFLOW);
        assert_eq!(texts(nested.input()), [NESTED_MODULE; 7]);
    }

    #[test]
    fn a_script_that_runs_commands_gets_one_for_each_level_and_then_the_end_of_each() {
        // 3 levels, one more than the limit allows, and then 2.
        let nested = Nested::new("debug.debug", "nil", "debug.debug()")
            .calls_each(99)
            .reading(Reads::Commands("deep()"), STOPPED);
        assert_eq!(
            texts(nested.input()),
            ["deep()\ndeep()\ndeep()\ncont\ncont\ncont\ndeep()\ndeep()\ncont\ncont\n"]
        );
    }

    #[test]
    fn a_test_on_the_documented_stack_runs_on_a_thread_of_the_name_it_gives() {
        assert_eq!(
            on_documented_stack("nests calls", || thread::current()
                .name()
                .map(str::to_owned)),
            Some("nests calls".to_owned())
        );
    }
}
