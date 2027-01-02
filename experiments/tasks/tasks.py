r"""Write the prompts of the eight tasks in this folder, and check the programs that answer them.

Run it from the repository's root:

    python3 experiments/tasks/tasks.py prompt log_report dense
    python3 experiments/tasks/tasks.py prompt log_report dense next
    python3 experiments/tasks/tasks.py check log_report dense answer.txt
    python3 experiments/tasks/tasks.py verify

`prompt` prints what to send to a model, and with `next`, what to send to one that has done another
task in the same conversation, and so has read the form's page. `check` runs a program against the
task's hidden checks, and prints the message to send back when one fails. `verify` checks the
solutions in this folder, that no program that a task starts from passes, and the examples of the
pages in `reference/`.

It needs Linux, with its `prlimit` command, Python 3.12, Node.js, Ruby, Perl, PUC-Rio Lua 5.5, and
LuaJIT. LUNITE_PUC_LUA and LUNITE_LUAJIT name the last two when they aren't on the PATH. It also
needs two release builds, which LUNITE and LUNITE_DENSE can name:

    cargo build --release -p lunite-cli --locked
    cargo build --release --manifest-path experiments/dense/Cargo.toml --locked

And it needs the programs that run a script in Monty and in Rhai, whose builds download these two
languages from crates.io. It looks for them in `target/hosts/`, or in the folder that LUNITE_HOSTS
names:

    for name in monty rhai; do
        cargo build --release --manifest-path "benches/hosts/$name/Cargo.toml" --locked \
            --target-dir "target/hosts/$name"
    done

It runs programs that a model wrote, with limits on their time and memory only. Run it where such a
program can reach neither the network nor your files.
"""

import json
import os
import re
import shutil
import subprocess
import sys
import tempfile
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

# So that the import leaves no `__pycache__` folder in the repository.
sys.dont_write_bytecode = True

from subset import refusal

HERE = Path(__file__).resolve().parent
ROOT = HERE.parent.parent
LUNITE = os.environ.get("LUNITE", ROOT / "target/release/lunite")
TRANSLATOR = os.environ.get(
    "LUNITE_DENSE", ROOT / "experiments/dense/target/release/lunite-dense"
)
LIBRARY = ROOT / "experiments/dense/library.lit"
LUA = os.environ.get("LUNITE_PUC_LUA", "lua")
LUAJIT = os.environ.get("LUNITE_LUAJIT", "luajit")
HOSTS = Path(os.environ.get("LUNITE_HOSTS", ROOT / "target/hosts"))
NODE = shutil.which("node") or "node"

TASKS = [
    *["log_report", "free_slots", "stock", "interpreter"],
    *["table", "schedule", "paragraphs", "store"],
]

# The forms, what the translator calls those that it reads, and what a task's text calls a few
# things in each. `subset` is Python without the parts that `subset.py` names, `monty` is Python as
# Monty runs it, `lua` is Lua 5.5, and `today` is the syntax that Lunite had when the test ran.
FORMS = [
    *["python", "subset", "lua", "today", "dense", "compact", "indented", "symbols"],
    *["luajit", "javascript", "ruby", "perl", "monty", "rhai"],
]
PYTHONS = ("python", "subset", "monty")
LUAS = ("lua", "luajit")
READERS = {"dense": "braces", "compact": "braces", "indented": "indented", "symbols": "symbols"}
PYTHON_WORDS = {"map": "dictionary", "type": "class", "table": "table", "new": "Stock()"} | {
    word: f"`{value}`" for word, value in (("true", True), ("false", False), ("nil", None))
}
DENSE_WORDS = {"map": "map", "type": "type", "table": "table", "new": "Stock()"} | {
    word: f"`{word}`" for word in ("true", "false", "nil")
}
# `table` is a library there, so the function of that task has another name.
TODAY_WORDS = DENSE_WORDS | {"map": "table", "type": "class", "table": "make_table"}
# A list of Lua's can't hold nil, so a missing value is `false`.
LUA_WORDS = TODAY_WORDS | {"nil": "`false`"}
RUBY_WORDS = DENSE_WORDS | {"map": "hash", "type": "class", "new": "Stock.new"}
PERL_WORDS = RUBY_WORDS | {"new": "Stock->new", "nil": "`undef`"}
PERL_WORDS |= {"true": "a true value", "false": "a false value"}
JAVASCRIPT_WORDS = DENSE_WORDS | {"map": "object", "type": "class"}
JAVASCRIPT_WORDS |= {"new": "new Stock()", "nil": "`null`"}
RHAI_WORDS = DENSE_WORDS | {"map": "object map", "type": "class", "nil": "`()`"}
WORDS = dict.fromkeys(FORMS, DENSE_WORDS) | dict.fromkeys(PYTHONS, PYTHON_WORDS)
WORDS |= {"today": TODAY_WORDS} | dict.fromkeys(LUAS, LUA_WORDS)
WORDS |= {"javascript": JAVASCRIPT_WORDS, "ruby": RUBY_WORDS, "perl": PERL_WORDS}
WORDS |= {"rhai": RHAI_WORDS}

# How a prompt starts for a language that models know. The others start with the form's page, after
# one of the sentences in `TAUGHT`.
KNOWN = {
    "python": "Write in Python 3.12, with nothing but its standard library.",
    "lua": "Write in Lua 5.5, with nothing but its standard library.",
    "luajit": "Write in LuaJIT 2.1, with nothing but its standard library.",
    "javascript": "Write in JavaScript for Node.js 26, with nothing but its built-in modules.",
    "ruby": "Write in Ruby 3.2, with nothing but its standard library.",
    "perl": "Write in Perl 5.38, with nothing but its core modules. Functions take and return "
    "lists and hashes as references.",
}

TAUGHT = dict.fromkeys(FORMS, "Write in Lunite, a scripting language that this page describes:")
TAUGHT["rhai"] = "Write in Rhai 1.28, a scripting language that this page describes:"
TAUGHT["monty"] = (
    "Write in Python, with nothing but its standard library. The program runs in Monty 1.7, "
    "which differs from Python 3.12:"
)

SECONDS = 5
BYTES = 2 * 1024**3

# How each language runs a program, whose name comes last. `-S` leaves out the hooks that a
# distribution adds to Python, which make each error slow.
COMMANDS = {
    "python": [sys.executable, "-I", "-S", "program.py"],
    "lua": [LUA, "program.lua"],
    "luajit": [LUAJIT, "program.lua"],
    "javascript": [NODE, f"--max-old-space-size={BYTES >> 20}", "program.js"],
    "ruby": ["ruby", "program.rb"],
    "perl": ["perl", "program.pl"],
    "monty": [HOSTS / "monty/release/host", "program.py"],
    "rhai": [HOSTS / "rhai/release/host", "program.rhai"],
}
COMMANDS["subset"] = COMMANDS["python"]

# What stands before the result in a program's output, so that nothing else that it prints is taken
# for the result.
MARK = "@result@"

# The largest part of a message that shows a value or an error.
SHOWN = 1500


def read(path):
    return path.read_text(encoding="utf-8")


def page(form):
    """The page that teaches a form of the syntax."""
    if form == "dense":
        return ROOT / "experiments/reference.md"
    return HERE / "reference" / f"{form}.md"


# Where a task has no program of its own for one of these forms, that of the other one serves.
SHARED = {"subset": "python", "luajit": "lua", "monty": "python"}


def source(task, kind, form):
    """The path of a task's `solution`, or of the program that it is to `start` from."""
    path = HERE / task / f"{kind}.{form}"
    if form in SHARED and not path.exists():
        return HERE / task / f"{kind}.{SHARED[form]}"
    return path


def fenced(program):
    return f"```\n{program.rstrip()}\n```"


def prompt(task, form, position="first"):
    """The message for a conversation's first task, or its next: the language, and what to do."""
    words = WORDS[form]
    text = re.sub(r"\{\{(\w+)\}\}", lambda word: words[word[1]], read(HERE / task / "task.md"))
    if position == "next":
        parts = ["# The next task"]
    elif form in KNOWN:
        parts = [KNOWN[form]]
    else:
        parts = [TAUGHT[form], read(page(form)).rstrip(), "# The task"]
    parts.append(text.rstrip())
    start = source(task, "start", form)
    if start.exists():
        parts.append("The program:")
        parts.append(fenced(read(start)))
    parts.append(
        "Answer with the whole program in one code block, and with no explanation. "
        "Leave out tests and examples."
    )
    return "\n\n".join(parts) + "\n"


def answer_of(reply):
    """The program in a reply: its longest code block, or all of it when it has none."""
    blocks = re.findall(r"^ *```[^\n]*\n(.*?)^ *```", reply, re.DOTALL | re.MULTILINE)
    if not blocks and (cut := re.search(r"^ *```[^\n]*\n(.*)", reply, re.DOTALL | re.MULTILINE)):
        blocks = [cut[1]]
    return max(blocks, key=len) if blocks else reply


def execute(command, folder, environment):
    """Run a command, and return its status, what it printed, and its errors."""
    # Node.js reserves far more addresses than it uses, so it has a limit of its own.
    space = [] if command[0] == NODE else [f"--as={BYTES}"]
    try:
        done = subprocess.run(
            ["prlimit", f"--cpu={SECONDS}", *space, "--core=0", *command],
            cwd=folder,
            env={"PATH": "/usr/bin:/bin", "LANG": "C.UTF-8", **environment},
            stdin=subprocess.DEVNULL,
            capture_output=True,
            timeout=2 * SECONDS,
        )
    except subprocess.TimeoutExpired:
        return "slow", "", ""
    if done.returncode in (-24, -9):
        return "slow", "", ""
    output, errors = (text.decode("utf-8", "replace") for text in (done.stdout, done.stderr))
    return done.returncode, output, errors


# Lua writes a list as a table.
BRACES = {"[": "{", "]": "}"}

# How the lines of a check read in the languages that neither Python nor Lua is close to.
REWRITES = {
    "javascript": [
        (r"\b([A-Z]\w*\(\))", r"new \1"),
        (r"^(my_\w+ = )", r"const \1"),
        (r"attempt\(=> (.*)\)", r"try { \1 } catch {}"),
    ],
    "ruby": [
        (r"\b([A-Z]\w*)\(\)", r"\1.new"),
        (r"attempt\(=> (.*)\)", r"begin; \1; rescue; end"),
    ],
    "perl": [
        (r"\b([A-Z]\w*)\(\)", r"\1->new"),
        (r"\b(my_\w+)\.(\w+)", r"\1->\2"),
        (r"\bmy_\w+", r"$\g<0>"),
        (r"^(\$my_\w+ = )", r"my \1"),
        (r"attempt\(=> (.*)\)", r"eval { \1 }"),
        (r"$", ";"),
    ],
    "rhai": [
        (r"^(my_\w+ = )", r"let \1"),
        (r"attempt\(=> (.*)\)", r"try { \1 } catch { }"),
        (r"$", ";"),
    ],
}


def in_form(code, form):
    """A line of a check in the form's syntax: `attempt(=> e)` runs `e` and drops its error."""
    if form in PYTHONS:
        return re.sub(r"attempt\(=> (.*)\)", r"attempt(lambda: \1)", code)
    if form in REWRITES:
        for pattern, text in REWRITES[form]:
            code = re.sub(pattern, text, code)
        return code
    if form in (*LUAS, "today"):
        if form in LUAS:
            code = re.sub(r'"(?:\\.|[^"\\])*"|[\[\]]', lambda m: BRACES.get(m[0], m[0]), code)
        # `[[` starts a long string there.
        code = code.replace("[[", "[ [")
        code = re.sub(r"attempt\(=> (.*)\)", r"pcall(function() return \1 end)", code)
        return re.sub(r"\b(my_\w+)\.(\w+)\(", r"\1:\2(", code)
    function = "\\()" if form == "symbols" else "fn()"
    return re.sub(r"attempt\(=> (.*)\)", rf"pcall({function} \1)", code)


# A value as JSON, in today's syntax: a table gives an object, and a list or a tuple an array.
JSON_OF_TODAY = r"""
function json_(value)
  local parts, kind = [], type(value)
  if kind == "string" then
    return '"' + value:gsub('[%c"\\]', function(c) return f"\\u{c:byte(0):04x}" end) + '"'
  elseif kind == "table" then
    for k, v in pairs(value) do parts:append(json_(tostring(k)) + ":" + json_(v)) end
    return "{" + (","):join(parts) + "}"
  elseif kind == "list" or kind == "tuple" then
    for v in value do parts:append(json_(v)) end
    return "[" + (","):join(parts) + "]"
  end
  return "null" if value is nil else tostring(value)
end
"""


# The same in Lua, where an empty table gives an array.
JSON_OF_LUA = r"""
function json_(value)
  local parts = {}
  if type(value) == "string" then
    return '"' .. value:gsub('[%c"\\]', function(c) return ("\\u%04x"):format(c:byte()) end) .. '"'
  elseif type(value) == "table" and (#value > 0 or next(value) == nil) then
    for _, v in ipairs(value) do table.insert(parts, json_(v)) end
    return "[" .. table.concat(parts, ",") .. "]"
  elseif type(value) == "table" then
    for k, v in pairs(value) do table.insert(parts, json_(tostring(k)) .. ":" .. json_(v)) end
    return "{" .. table.concat(parts, ",") .. "}"
  end
  return value == nil and "null" or tostring(value)
end
"""

# In JavaScript, where a program can count with big integers.
JSON_OF_JAVASCRIPT = r"""
function json_(value) {
  const plain = (_, each) => (typeof each === "bigint" ? Number(each) : each);
  return JSON.stringify(value === undefined ? null : value, plain);
}
"""

# In Ruby, where a symbol isn't a string.
JSON_OF_RUBY = r"""
require "json"
def json_(value)
  case value
  when Hash
    pairs = value.map { |k, v| json_(k.is_a?(Symbol) ? k : k.to_s) + ":" + json_(v) }
    "{" + pairs.join(",") + "}"
  when Array then "[" + value.map { |v| json_(v) }.join(",") + "]"
  when Symbol then JSON.generate(value.inspect)
  else JSON.generate(value)
  end
end
"""

# In Perl, where a number and its text are the same value, so that both give a string.
JSON_OF_PERL = r"""
sub json_ {
  my ($value) = @_;
  return "null" if !defined $value;
  return "[" . join(",", map { json_($_) } @$value) . "]" if ref $value eq "ARRAY";
  my @keys = ref $value eq "HASH" ? keys %$value : ();
  return "{" . join(",", map { json_($_) . ":" . json_($value->{$_}) } @keys) . "}"
    if ref $value eq "HASH";
  my $text = "$value";
  $text =~ s/([^ !#-\[\]-~])/sprintf("\\u%04x", ord $1)/ge;
  return "\"$text\"";
}
"""


# In Rhai, which writes only an object map as JSON.
JSON_OF_RHAI = r"""
fn json_(value) {
    let text = #{v: value}.to_json();
    text.sub_string(5, text.len() - 6)
}
"""


def with_check(program, check, form):
    """The program with the lines after it that make one check, and print what it gives."""
    lines = [in_form(line, form) for line in check.get("before", [])]
    if form in ("ruby", "perl"):
        # What follows such a line is data, and not a part of the program.
        program = re.split(r"^__(?:END|DATA)__$", program, flags=re.MULTILINE)[0]
    if form in PYTHONS:
        lines += [
            "import json as json_",
            f'print("\\n{MARK}" + json_.dumps({call(check, form)}))',
        ]
        helper = "def attempt(f):\n    try:\n        f()\n    except Exception:\n        pass\n"
        lines.insert(0, helper)
    elif form == "javascript":
        lines += [f'console.log("\\n{MARK}" + json_({call(check, form)}));', JSON_OF_JAVASCRIPT]
    elif form == "ruby":
        lines += [JSON_OF_RUBY, f'puts "\\n{MARK}" + json_({call(check, form)})']
    elif form == "perl":
        # A program can end in the package of a class.
        lines.insert(0, "package main;")
        lines += [f"print \"\\n\", '{MARK}', json_({call(check, form)}), \"\\n\";", JSON_OF_PERL]
    elif form == "rhai":
        # A program can end with an expression, and nothing but this can follow one.
        lines.insert(0, ";")
        lines += [f'print("\\n{MARK}" + json_({call(check, form)}));', JSON_OF_RHAI]
    elif form in LUAS:
        # A program that declares its globals can use any other after this line, which LuaJIT lacks.
        lines.insert(0, ("\nglobal *" if form == "lua" else "") + JSON_OF_LUA)
        lines.append(f'print("\\n{MARK}" .. json_({call(check, form)}))')
        # A program can end with a `return`, as a module does, and nothing can follow one.
        program = re.sub(r"\nreturn\b[^\n]*\s*$", "", program)
    elif form == "today":
        lines.append(JSON_OF_TODAY)
        lines.append(f'print("\\n{MARK}" + json_({call(check, form)}))')
    else:
        lines.append(f'print("\\n{MARK}" + json({call(check, form)}))')
    return program.rstrip("\n") + "\n" + "\n".join(lines) + "\n"


def call(check, form):
    if "call" in check:
        code = in_form(check["call"], form)
        if form in ("perl", "rhai"):
            code = code.rstrip(";")
        if form != "perl":
            return code
        # Where Perl expects a list, a call can give any number of values.
        return re.sub(r"(\$my_\w+->)?\b\w+\([^()]*\)", r"scalar(\g<0>)", code)
    name = WORDS[form].get(check["function"], check["function"])
    code = f"{name}({', '.join(literal(value, form) for value in check['args'])})"
    if form in REWRITES:
        return f"scalar({code})" if form == "perl" else code
    return in_form(code, form)


def literal(value, form):
    """A value from JSON in the form's syntax."""
    if isinstance(value, dict):
        key = "[{}] = {}" if form in (*LUAS, "today") else "{}: {}"
        pairs = (key.format(literal(k, form), literal(v, form)) for k, v in value.items())
        return ("#{" if form == "rhai" else "{") + ", ".join(pairs) + "}"
    if isinstance(value, list):
        items = ", ".join(literal(item, form) for item in value)
        return "{" + items + "}" if form in LUAS else "[" + items + "]"
    if form in PYTHONS:
        return repr(value) if value is None or isinstance(value, bool) else json.dumps(value)
    if value is None:
        return "()" if form == "rhai" else "nil"
    # In a string of the dense syntax, `{` starts a field, and in one of Perl or Ruby, these do.
    fields = dict.fromkeys(READERS, r"\{") | {"perl": "[$@]", "ruby": "#"}
    text = json.dumps(value)
    return re.sub(fields[form], r"\\\g<0>", text) if form in fields else text


def wanted(value, form):
    """A result that a check wants, as the form gives it: Lua has `false` for nil in a list, and an
    empty table for an empty list and an empty map."""
    if form not in LUAS:
        return value
    if isinstance(value, dict):
        return {key: wanted(item, form) for key, item in value.items()} or []
    if isinstance(value, list):
        return [wanted(item, form) for item in value]
    return False if value is None else value


def as_wanted(value, want):
    """A result of Perl, whose strings and numbers don't differ, and where many values are true."""
    if isinstance(want, bool):
        return value not in (None, "", "0")
    if isinstance(want, dict) and isinstance(value, dict):
        return {key: as_wanted(item, want.get(key)) for key, item in value.items()}
    if isinstance(want, list) and isinstance(value, list):
        return [as_wanted(*pair) for pair in zip(value, want)] + value[len(want) :]
    if isinstance(want, (int, float)) and re.fullmatch(r"-?\d+(\.\d+)?", str(value)):
        return float(value) if "." in value else int(value)
    return value


def message_of(form, errors):
    """The message of an error in JavaScript, Ruby, Perl, or Rhai, without the calls that led to it,
    and the part of the errors that names its line."""
    lines = errors.strip("\n").split("\n")
    if form == "rhai":
        text = re.split(r"\nin (?:call to function|closure call)\b", errors.strip("\n"))[0]
        where = re.search(r"(?: @ '[^'\n]*')? \(line \d+, position \d+\)$", text)
        return (text[: where.start()], where[0]) if where else (text, "")
    if form == "javascript":
        # Under the line at fault and a mark, before the calls.
        marks = (i + 1 for i, line in enumerate(lines) if re.fullmatch(r"\s*\^+\s*", line))
        text = "\n".join(lines[next(marks, 0) :]).strip("\n")
        return re.split(r"\n    at |\n\(Use `node|\n\nNode\.js v", text)[0], errors
    if form == "ruby":
        first = (line for line in lines if re.match(r"\S+:\d+:(?! warning:)", line))
        return re.sub(r"^\S+:\d+:(in [`'].*?': )? *", "", next(first, lines[0])), errors
    # In Perl, several errors can keep a program from starting, and a line sums them up. An error
    # that ends a program comes after its warnings.
    starts = [i for i, line in enumerate(lines) if not line.startswith((" ", "\t"))] or [0]
    summary = r"compilation (errors|aborted)|has too many errors"
    if re.search(summary, lines[starts[-1]]) and starts[1:]:
        return "\n".join(lines[: starts[-1]]), errors
    message = re.sub(r" at program\.pl line \d+\.$", "", lines[starts[-1]])
    return message, "\n".join(lines[starts[-1] :])


def error_of(form, errors, program):
    """What went wrong, with the line of the program: a message, and the number of the line."""
    lines = [line for line in errors.strip().split("\n") if line]
    count = program.rstrip("\n").count("\n") + 1
    if form in REWRITES:
        message, where = message_of(form, errors)
        numbers = map(int, re.findall(r"(?:program\.(?:js:|rb:|pl line )|\(line )(\d+)", where))
        return message or "no message", next((n for n in numbers if n <= count), None)
    if form in PYTHONS:
        # Monty's host gives every script the name `main.py`.
        place = r'File "[^"]*(?:program|main)\.py", line (\d+)'
        numbers = [int(number) for number in re.findall(place, errors)]
        numbers = [n for n in numbers if n <= count]
        return (lines[-1] if lines else "no message"), (numbers[-1] if numbers else None)
    # Lua's messages start with the path that ran it.
    first = lines[0] if lines else "no message"
    for name in ("lunite", LUA, LUAJIT):
        first = first.removeprefix(f"{name}: ")
    if match := re.match(r"program\.(?:txt|lit|lua):(\d+): (.*)", first):
        number = int(match[1])
        message = match[2]
    else:
        number, message = None, first
    # The translator's hints are for the form, and those of `lunite` are for today's syntax.
    if first.startswith("program.txt") or form == "today":
        for line in lines[1:]:
            if hint := re.match(r"\s*= (hint|note): (.*)", line):
                message += f" ({hint[1]}: {hint[2]})"
    return message, (number if number is not None and number <= count else None)


def run_lunite(code, form, folder, name):
    """Run a program in today's syntax, or translate one and run it with the denser library."""
    if form == "today":
        (folder / f"{name}.lit").write_text(code, encoding="utf-8")
        return execute([LUNITE, "run", f"{name}.lit"], folder, {})
    (folder / f"{name}.txt").write_text(code, encoding="utf-8")
    status, output, errors = execute([TRANSLATOR, READERS[form], f"{name}.txt"], folder, {})
    if status != 0:
        return status, output, errors
    (folder / f"{name}.lit").write_text(output, encoding="utf-8")
    return execute([LUNITE, "run", f"{name}.lit"], folder, {"LUNITE_INIT": f"@{LIBRARY}"})


def alone(program, form):
    """A program as it runs without a check: Rhai's host refuses a script that ends with a value."""
    return program + "\n;\n()\n" if form == "rhai" else program


def run(program, check, form):
    """Run one check, and return its status, its result, and its error."""
    if form == "subset" and (error := refusal(program)):
        return "error", None, error
    with tempfile.TemporaryDirectory() as folder:
        folder = Path(folder)
        code = with_check(program, check, form) if check else alone(program, form)
        if form in COMMANDS:
            command = COMMANDS[form]
            (folder / command[-1]).write_text(code, encoding="utf-8")
            status, output, errors = execute(command, folder, {})
            errors = errors.replace(f"{folder}/", "")
        else:
            status, output, errors = run_lunite(code, form, folder, "program")
    if status == "slow":
        return "slow", None, None
    if status != 0:
        return "error", None, error_of(form, errors, program)
    marked = [line for line in output.split("\n") if line.startswith(MARK)]
    return "result", (json.loads(marked[-1].removeprefix(MARK)) if marked else None), None


def same(a, b):
    """Whether two values from JSON are the same: 2 and 2.0 are, and 1 and true aren't."""
    if isinstance(a, bool) or isinstance(b, bool):
        return a is b
    if isinstance(a, dict) and isinstance(b, dict):
        return a.keys() == b.keys() and all(same(a[key], b[key]) for key in a)
    if isinstance(a, list) and isinstance(b, list):
        return len(a) == len(b) and all(map(same, a, b))
    if isinstance(a, float) or isinstance(b, float):
        return isinstance(a, (int, float)) and isinstance(b, (int, float)) and abs(a - b) < 1e-9
    return type(a) is type(b) and a == b


def shown(value):
    text = value if isinstance(value, str) else json.dumps(value, ensure_ascii=False)
    return text if len(text) <= SHOWN else text[:SHOWN] + " …"


def place(program, number):
    """Where an error happened, in a message: the line of the program, and what it holds."""
    if number is None:
        return ""
    return f" at line {number} of the program, `{program.split(chr(10))[number - 1].strip()}`"


def failure(program, check, form):
    """Why a program fails a check, as the message to send back, or None when it passes."""
    status, result, error = run(program, check, form)
    steps = [in_form(line, form) for line in check.get("before", [])] + [call(check, form)]
    code = "\n".join(steps)
    want = wanted(check.get("want"), form)
    if form == "perl":
        result = as_wanted(result, want)
    if status == "slow":
        got = f"it didn't finish in {SECONDS} seconds"
    elif status == "error":
        message, number = error
        if "error" in check and check["error"] in message:
            return None
        got = f"it stopped with this error{place(program, number)}:\n\n"
        got += fenced(shown(message))
    elif "want" in check and same(result, want):
        return None
    else:
        got = f"it gave:\n\n{fenced(shown(result))}"
    if "error" in check:
        should = f"should raise an error with the text `{check['error']}`"
    else:
        should = f"should give:\n\n{fenced(shown(want))}"
    after = f"This code after it:\n\n{fenced(code)}"
    return f"The program fails a check. {after}\n\n{should}\n\nBut {got}"


def check(task, form, program):
    """The first failure of a program, in the order of the checks, or None when it passes all."""
    checks = json.loads(read(HERE / task / "checks.json"))
    status, _, error = run(program, None, form)
    if status == "error":
        message, number = error
        stops = f"It stops with this error{place(program, number)}:"
        return f"The program doesn't run. {stops}\n\n{fenced(shown(message))}"
    if status == "slow":
        return f"The program doesn't finish in {SECONDS} seconds."
    with ThreadPoolExecutor(4) as pool:
        runs = [pool.submit(failure, program, check, form) for check in checks]
        message = next((message for run in runs if (message := run.result())), None)
        pool.shutdown(cancel_futures=True)
    return message


AGAIN = "Answer with the whole corrected program in one code block, and with no explanation."


def solution_problems(task, form):
    solution, start = source(task, "solution", form), source(task, "start", form)
    if message := check(task, form, read(solution)):
        yield f"The solution of {task} in {form} fails.\n{message}"
    if start.exists() and check(task, form, read(start)) is None:
        yield f"The program that {task} starts from in {form} passes."


def page_problems(form):
    """Run each example of a form's page, and compare what it prints with its comments."""
    examples = r"^```(?:text|lua)\n(.*?)^```"
    for example in re.findall(examples, read(page(form)), re.DOTALL | re.MULTILINE):
        wanted = re.findall(r"--> ?(.*)", example)
        if not wanted:
            continue
        with tempfile.TemporaryDirectory() as folder:
            if form in COMMANDS:
                Path(folder, COMMANDS[form][-1]).write_text(alone(example, form), encoding="utf-8")
                status, output, errors = execute(COMMANDS[form], folder, {})
            else:
                status, output, errors = run_lunite(example, form, Path(folder), "demo")
        printed = [line.rstrip() for line in output.rstrip("\n").replace("\t", "  ").split("\n")]
        if status != 0 or printed != wanted:
            yield f"An example of the page for {form} prints:\n{output}{errors}It says:\n{wanted}"


def verify():
    """Check each solution, each program that a task starts from, and each page's examples."""
    jobs = [(solution_problems, task, form) for task in TASKS for form in FORMS]
    jobs += [(page_problems, form) for form in ("today", *READERS, "rhai")]
    with ThreadPoolExecutor(4) as pool:
        found = list(pool.map(lambda job: list(job[0](*job[1:])), jobs))
    problems = [problem for part in found for problem in part]
    print("\n\n".join(problems) or "every solution and every example passes")
    return len(problems)


def main(arguments):
    match arguments:
        case ["prompt", task, form]:
            print(prompt(task, form), end="")
        case ["prompt", task, form, "next"]:
            print(prompt(task, form, "next"), end="")
        case ["check", task, form, path]:
            message = check(task, form, answer_of(read(Path(path))))
            print("passes" if message is None else f"{message}\n\n{AGAIN}")
            return int(message is not None)
        case ["verify"]:
            return int(verify() > 0)
        case _:
            sys.exit(__doc__)
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
