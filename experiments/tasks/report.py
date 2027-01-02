"""Print the tables of `results/tables.md` from the runs in `results/`.

    python3 experiments/tasks/report.py > experiments/tasks/results/tables.md

`results/models.json` gives, for each model, the tool that ran it, the price of a million tokens
that it reads, reads from a cache, and writes, and the tokens that the tool adds to each request.
Each line of `results/<model>.jsonl` is one task: in a conversation of its own, or as one of the
eight tasks of a `session`. It holds every program that the model wrote, and why it failed. A line
with an `effort` is from the small test at that effort, and one with `again` repeats a run of
December 27 two days later. Only one table counts each of these two kinds.
"""

import json
import random
import re
from collections import Counter, defaultdict
from itertools import combinations
from pathlib import Path
from statistics import median
from textwrap import fill

RESULTS = Path(__file__).resolve().parent / "results"
FORMS = {
    "python": "Python",
    "subset": "Python subset",
    "lua": "Lua 5.5",
    "today": "Today's syntax",
    "dense": "Dense",
    "compact": "Compact",
    "indented": "Indented",
    "symbols": "Symbols",
}
DENSE_FORMS = ("dense", "compact", "indented", "symbols")
# The languages that the models did the tasks in, with the syntax that Lunite will have.
LANGUAGES = {
    "python": "Python",
    "javascript": "JavaScript",
    "ruby": "Ruby",
    "perl": "Perl",
    "lua": "Lua 5.5",
    "luajit": "LuaJIT",
    "monty": "Monty",
    "rhai": "Rhai",
    "today": "Today's syntax",
    "dense": "Dense",
}
# Those that a Rust program can embed, which the website compares. mlua runs Lua 5.5.
EMBEDDED = {"today": "Lunite today", "monty": "Monty", "rhai": "Rhai", "lua": "mlua (Lua 5.5)"}
TASKS = 8
RESAMPLES = 2000
# With these prices, a session costs the tokens that it reads for the first time and writes.
IN_TOKENS = {"price": (1, 0, 1)}


class Tokens:
    """What some calls of a model read for the first time, read again, wrote, and only thought."""

    def __init__(self, new=0, again=0, shown=0, hidden=0):
        self.new, self.again, self.shown, self.hidden = new, again, shown, hidden

    def __add__(self, other):
        mine, others = vars(self).values(), vars(other).values()
        return Tokens(*(a + b for a, b in zip(mine, others)))

    def price(self, model):
        """In dollars. Each token counts once at the full price, and then at that of a cache."""
        read, cached, written = model["price"]
        out = self.shown + self.hidden
        return (self.new * read + self.again * cached + out * written) / 1e6


def count(calls, added, before=0):
    """The tokens of a conversation's calls, without what the tool adds, and where it ends."""
    total = Tokens()
    for read, cached, written, hidden in calls:
        size = max(0, read + cached - added)
        total += Tokens(max(0, size - before), min(size, before), written - hidden, hidden)
        before = size
    return total, before


def load():
    """The models, their runs of one task each, those at low effort, those that repeat others, and
    the sessions."""
    models = json.loads((RESULTS / "models.json").read_text(encoding="utf-8"))
    runs, low, again, sessions = [], [], [], defaultdict(list)
    for name, model in models.items():
        for line in (RESULTS / f"{name}.jsonl").read_text(encoding="utf-8").splitlines():
            run = json.loads(line) | {"model": name}
            if "session" in run:
                sessions[name, run["form"], run["session"]].append(run)
            else:
                run["tokens"], _ = count(run["calls"], model["added"])
                other = again if "again" in run else low if run.get("effort") == "low" else runs
                other.append(run)
    for (name, *_), parts in sessions.items():
        before = 0
        for run in parts:
            run["tokens"], before = count(run["calls"], models[name]["added"], before)
    return models, runs, low, again, sessions


def section(title, note):
    """A heading, and what a reader has to know to read the table under it."""
    print(f"## {title}\n\n{fill(note, 100)}\n")


def table(head, rows):
    print("| " + " | ".join(head) + " |")
    print("| :- | " + " | ".join(["-:"] * (len(head) - 1)) + " |")
    for row in rows:
        print("| " + " | ".join(row) + " |")
    print()


def mean(values):
    values = list(values)
    return sum(values) / len(values)


def of(runs, model, form):
    return [run for run in runs if run["model"] == model and run["form"] == form]


def page(runs, model, form):
    """How many tokens a form's page takes, from the first requests of the tasks that both share."""

    def first(form):
        sizes = defaultdict(list)
        for run in of(runs, model, form):
            sizes[run["task"]].append(run["calls"][0][0] + run["calls"][0][1])
        return {task: mean(size) for task, size in sizes.items()}

    here, python = first(form), first("python")
    # The programs that the other tasks start from differ between the forms.
    shared = {"log_report", "free_slots", "stock", "interpreter"} & here.keys() & python.keys()
    return mean(here[task] - python[task] for task in shared) if shared else 0


def costs(runs, model, form, details):
    """The mean price of each task, and how much less each task after a session's first costs."""
    prices = defaultdict(list)
    for run in of(runs, model, form):
        prices[run["task"]].append(run["tokens"].price(details))
    read, cached, _ = details["price"]
    # A session reads the page at the full price only once.
    saved = page(runs, model, form) * (read - cached) / 1e6
    return {task: mean(each) for task, each in prices.items()}, saved


def ratio(here, python, tasks):
    """The price of a session of these tasks in a form, against that in Python, from their costs."""
    price, against = (
        sum(prices[task] for task in tasks) - (len(tasks) - 1) * saved
        for prices, saved in (here, python)
    )
    return price / against


def ratio_range(here, python, tasks):
    """Where the ratio lies in 95% of sessions whose tasks are drawn from these at random."""
    draw = random.Random(1)
    ratios = sorted(
        ratio(here, python, [draw.choice(tasks) for _ in tasks]) for _ in range(RESAMPLES)
    )
    return ratios[int(0.025 * RESAMPLES)], ratios[int(0.975 * RESAMPLES) - 1]


def session_ratio(runs, model, form, details, base="python"):
    """The price of a session of the tasks that a form shares with another one, such as Python,
    against the price in that one, or None without any."""
    here, there = (costs(runs, model, f, details) for f in (form, base))
    tasks = sorted(here[0].keys() & there[0].keys())
    return ratio(here, there, tasks) if tasks else None


def price_tables(models, runs, forms, where=""):
    """The two tables that sum up the price of some forms, whose titles end in `where`."""

    def tokens(name, form):
        these = of(runs, name, form)
        done = sum(run["passed"] for run in these)
        total = sum((run["tokens"] for run in these), Tokens())
        spent = total.new + total.shown + total.hidden
        return f"{spent / max(done, 1):,.0f} ({done} of {len(these)})" if these else "—"

    ratios = {
        details["name"]: [session_ratio(runs, name, form, details) for form in forms]
        for name, details in models.items()
    }
    # Not every model did every form, so each median is that of the models that did.
    ratios["Median"] = [
        median(known) if (known := [each for each in column if each]) else None
        for column in zip(*ratios.values())
    ]
    section(
        f"The price of a session of all eight tasks, against Python{where}",
        "A price of 1.50 is one and a half times that of the same session in Python.",
    )
    rows = [
        [name, *(f"{each:.2f}" if each else "—" for each in row)] for name, row in ratios.items()
    ]
    table(["Model", *forms.values()], rows)
    section(
        f"The tokens for each finished task, and how many were finished{where}",
        "The count holds what a model read for the first time and what it wrote. The page of the "
        "form counts in each task, and a failed task adds its tokens to those of the finished "
        "ones.",
    )
    rows = [
        [details["name"], *(tokens(name, form) for form in forms)]
        for name, details in models.items()
    ]
    table(["Model", *forms.values()], rows)


def tries(run):
    return len(run["tries"])


def right(runs, form, most):
    """The share of a form's runs that are right within so many tries: the mean of the models', by
    task, so that each model and each task counts as much as another."""
    by_task = defaultdict(lambda: defaultdict(list))
    for run in runs:
        if run["form"] == form:
            by_task[run["task"]][run["model"]].append(run["passed"] and tries(run) <= most)
    return {task: mean(map(mean, models.values())) for task, models in by_task.items()}


def share_range(shares):
    """Where the mean lies in 95% of tests whose tasks are drawn from these at random."""
    draw = random.Random(1)
    tasks = sorted(shares)
    means = sorted(mean(shares[draw.choice(tasks)] for _ in tasks) for _ in range(RESAMPLES))
    return means[int(0.025 * RESAMPLES)], means[int(0.975 * RESAMPLES) - 1]


def accuracy_table(models, runs):
    """How often the models were right in each language, how sure that is, and what it cost."""
    rows = []
    for form, title in LANGUAGES.items():
        row = [title]
        for most in (1, 5):
            shares = right(runs, form, most)
            low, high = share_range(shares)
            row += [f"{100 * mean(shares.values()):.0f}%", f"{100 * low:.0f}–{100 * high:.0f}%"]
        for base in ("python", "today"):
            ratios = (session_ratio(runs, name, form, each, base) for name, each in models.items())
            row.append(f"{median(ratios):.2f}")
        rows.append([*row, str(sum(run["form"] == form for run in runs))])
    head = ["Language", "On the first try", "Range", "Within five tries", "Range"]
    table([*head, "Price of a session", "Price against today's Lunite", "Runs"], rows)


def count_table(keys, runs, key, most):
    """How many runs of each model or task were right within so many tries, in each language."""
    rows = []
    for name, title in keys.items():
        row = [title]
        for form in LANGUAGES:
            these = [run for run in runs if run[key] == name and run["form"] == form]
            done = sum(run["passed"] and tries(run) <= most for run in these)
            row.append(f"{done} of {len(these)}")
        rows.append(row)
    table([key.capitalize(), *LANGUAGES.values()], rows)


def gap(runs, form, other, most):
    """How much more or less often the models were right in one language than in another within so
    many tries, and the range of that."""
    here, there = (right(runs, each, most) for each in (form, other))
    gaps = {task: here[task] - there[task] for task in here}
    low, high = share_range(gaps)
    middle = 100 * mean(gaps.values())
    return [f"{middle:+.0f} points", f"{100 * low:+.0f} to {100 * high:+.0f}"]


def gap_table(runs):
    """How much more or less often the models were right in Lunite than in each other language."""
    rows = [
        [title, *gap(runs, "today", form, 1), *gap(runs, "today", form, 5)]
        for form, title in LANGUAGES.items()
        if form != "today"
    ]
    head = ["Lunite today, against", "On the first try", "Range", "Within five tries", "Range"]
    table(head, rows)


def pair_table(runs):
    """Whether chance can explain how often the models were right in each of the languages that a
    Rust program can embed, against each other one."""
    rows = [
        [title, against, *gap(runs, form, other, 1), *gap(runs, form, other, 5)]
        for (form, title), (other, against) in combinations(EMBEDDED.items(), 2)
    ]
    head = ["Language", "Against", "On the first try", "Range", "Within five tries", "Range"]
    table(head, rows)


def order_table(runs):
    """How sure the order of the languages is: each one against the next, on the first try."""
    order = sorted(LANGUAGES, key=lambda form: -mean(right(runs, form, 1).values()))
    rows = [
        [LANGUAGES[form], LANGUAGES[after], *gap(runs, form, after, 1)]
        for form, after in zip(order, order[1:])
    ]
    table(["Language", "Against the next one", "On the first try", "Range"], rows)


def again_table(runs, again):
    """Whether the runs of December 27 say the same as those that repeated them."""
    rows = []
    for form, title in LANGUAGES.items():
        repeated = [run for run in again if run["form"] == form]
        if not repeated:
            continue
        names = {run["model"] for run in repeated}
        before = [run for run in runs if run["form"] == form and run["model"] in names]
        row = [title]
        for most in (1, 5):
            for these in (before, repeated):
                row.append(f"{100 * mean(right(these, form, most).values()):.0f}%")
        rows.append([*row, f"{len(before)} and {len(repeated)}"])
    head = ["Language", "First try, December 27", "December 29"]
    table([*head, "Within five, December 27", "December 29", "Runs"], rows)


def finished_table(models, runs):
    """What each model spent on each finished task in each form."""
    head = ["Model and form", "Finished", "On the first try", "Read", "Read again", "Shown"]
    rows = []
    for name, details in models.items():
        for form, title in FORMS.items():
            if not (these := of(runs, name, form)):
                continue
            done = [run for run in these if run["passed"]]
            total = sum((run["tokens"] for run in these), Tokens())
            each = [
                f"{value / len(done):,.0f}" if done else "—"
                for value in (total.new, total.again, total.shown, total.hidden)
            ]
            price = f"${1000 * total.price(details) / len(done):,.2f}" if done else "—"
            first = sum(tries(run) == 1 for run in done)
            label = f"{details['name']}: {title}"
            rows.append([label, f"{len(done)} of {len(these)}", str(first), *each, price])
    table([*head, "Hidden", "1,000 tasks"], rows)


def first_answers(models, runs):
    """The runs as if each first answer had passed, with the tokens of that answer alone."""
    # An agent makes several requests for one answer, so its first request isn't one.
    return [
        run | {"tokens": count(run["calls"][:1], models[run["model"]]["added"])[0]}
        for run in runs
        if len(run["calls"]) == tries(run)
    ]


def ratio_table(models, runs, sessions):
    """What a session of the eight tasks costs in each form, against Python."""
    first = first_answers(models, runs)
    rows = []
    for name, details in models.items():
        for form, title in FORMS.items():
            here, python = (costs(runs, name, f, details) for f in (form, "python"))
            tasks = sorted(here[0].keys() & python[0].keys())
            if form == "python" or not tasks:
                continue
            low, high = ratio_range(here, python, tasks)
            cheaper = sum(ratio(here, python, [task]) < 1 for task in tasks)
            each_time = ratio((here[0], 0), (python[0], 0), tasks)
            alone = session_ratio(first, name, form, details)
            counted = session_ratio(runs, name, form, details | IN_TOKENS)
            real = real_ratio(sessions, name, form, details)
            rows.append(
                [
                    f"{details['name']}: {title}",
                    f"{ratio(here, python, tasks):.2f}",
                    f"{low:.2f}–{high:.2f}",
                    f"{cheaper} of {len(tasks)}",
                    f"{each_time:.2f}",
                    f"{alone:.2f}" if alone else "—",
                    f"{counted:.2f}",
                    f"{real:.2f}" if real else "—",
                ]
            )
    head = ["Model and form", "Price", "Range", "Tasks cheaper", "Page read in each task"]
    table([*head, "First answers alone", "In tokens", "In real sessions"], rows)


def parts_table(models, runs):
    """What each part of a session adds to its price, as a share of the price in Python."""

    def parts(name, form, details, tasks):
        """The price of what a session reads, shows, and only thinks."""
        read, cached, written = details["price"]
        total = [0, 0, 0]
        for task in tasks:
            tokens = [run["tokens"] for run in of(runs, name, form) if run["task"] == task]
            total[0] += mean(each.new * read + each.again * cached for each in tokens)
            total[1] += mean(each.shown * written for each in tokens)
            total[2] += mean(each.hidden * written for each in tokens)
        total[0] -= (len(tasks) - 1) * page(runs, name, form) * (read - cached)
        return total

    rows = []
    for name, details in models.items():
        for form, title in FORMS.items():
            here, python = ({run["task"] for run in of(runs, name, f)} for f in (form, "python"))
            tasks = sorted(here & python)
            if form == "python" or not tasks:
                continue
            before = parts(name, "python", details, tasks)
            after = parts(name, form, details, tasks)
            shares = [100 * (b - a) / sum(before) for a, b in zip(before, after)]
            row = [f"{share:+.0f}%" for share in (*shares, sum(shares))]
            rows.append([f"{details['name']}: {title}", *row])
    table(["Model and form", "Read", "Shown", "Hidden", "In all"], rows)


def real_ratio(sessions, model, form, details):
    """The price of the sessions in a form against those in Python, or None without any."""

    def prices(form):
        return [
            sum((run["tokens"] for run in parts), Tokens()).price(details)
            for (name, its_form, _), parts in sessions.items()
            if (name, its_form) == (model, form)
        ]

    here, python = prices(form), prices("python")
    return mean(here) / mean(python) if here and python else None


def session_table(models, sessions):
    """What the real sessions of eight tasks took."""
    rows = []
    for name, details in models.items():
        for form, title in FORMS.items():
            these = [parts for key, parts in sessions.items() if key[:2] == (name, form)]
            if not these:
                continue
            total = [sum((run["tokens"] for run in parts), Tokens()) for parts in these]
            done = sum(run["passed"] for parts in these for run in parts)
            rows.append(
                [
                    f"{details['name']}: {title}",
                    str(len(these)),
                    f"{done} of {TASKS * len(these)}",
                    f"{mean(tries(run) for parts in these for run in parts):.2f}",
                    f"{mean(tokens.shown for tokens in total):,.0f}",
                    f"{mean(tokens.hidden for tokens in total):,.0f}",
                    f"${mean(tokens.price(details) for tokens in total):.4f}",
                ]
            )
    head = ["Model and form", "Sessions", "Finished", "Tries", "Shown", "Hidden", "Price"]
    table(head, rows)


def effort_table(models, runs, low):
    """What the dense form costs against Python when a model is told to think less."""
    rows = []
    for name, details in models.items():
        if not of(low, name, "dense"):
            continue
        ratios = [session_ratio(each, name, "dense", details) for each in (runs, low)]
        row = [details["name"], *(f"{value:.2f}" if value else "—" for value in ratios)]
        for form in ("python", "dense"):
            for each in (runs, low):
                hidden = [run["tokens"].hidden for run in of(each, name, form)]
                row.append(f"{mean(hidden):,.0f}" if hidden else "—")
        for form in ("python", "dense"):
            these = of(low, name, form)
            row.append(f"{sum(run['passed'] for run in these)} of {len(these)}")
        rows.append(row)
    head = ["Model", "Medium", "Low", "Hidden: Python", "at low", "Hidden: Dense", "at low"]
    table([*head, "Finished at low: Python", "Dense"], rows)


def size_table(models, runs):
    """How long the first answers are, in the model's own tokens, against those in Python."""
    names = [name for name in models if of(runs, name, "python")]
    first = defaultdict(list)
    for run in first_answers(models, runs):
        first[run["model"], run["form"], run["task"]].append(run["tokens"].shown)
    tasks = sorted({task for _, _, task in first})
    rows = []
    for form, title in FORMS.items():
        row = [title]
        for name in names:
            here, python = (
                [first.get((name, f, task)) for task in tasks] for f in (form, "python")
            )
            if all(here) and all(python):
                total, against = (sum(map(mean, sizes)) for sizes in (here, python))
                row.append(f"{total:,.0f} ({total / against:.2f})")
            else:
                row.append("—")
        rows.append(row)
    table(["Form", *(models[name]["name"] for name in names)], rows)


def page_table(models, runs):
    """How long the page that teaches each form is, in each model's own tokens."""

    def length(name, form):
        return f"{page(runs, name, form):,.0f}" if of(runs, name, form) else "—"

    rows = [
        [title, *(length(name, form) for name in models)]
        for form, title in FORMS.items()
        if form not in ("python", "lua")
    ]
    table(["Form", *(details["name"] for details in models.values())], rows)


def task_table(models, runs):
    """How long each task's first answer in Python is, in each model's own tokens."""
    names = [name for name in models if of(runs, name, "python")]
    sizes = defaultdict(list)
    for run in runs:
        if run["form"] == "python" and len(run["calls"]) == tries(run):
            sizes[run["task"], run["model"]].append(run["calls"][0][2] - run["calls"][0][3])
    rows = [
        [f"`{task}`"]
        + [f"{mean(sizes[task, name]):,.0f}" if sizes[task, name] else "—" for name in names]
        for task in sorted({task for task, _ in sizes})
    ]
    table(["Task", *(models[name]["name"] for name in names)], rows)


def tries_table(models, runs):
    """How many of the tries failed."""
    rows = []
    for name, details in models.items():
        row = [details["name"]]
        for form in FORMS:
            each = [attempt for run in of(runs, name, form) for attempt in run["tries"]]
            failed = sum(attempt["failure"] is not None for attempt in each)
            row.append(f"{failed} of {len(each)}" if each else "—")
        rows.append(row)
    table(["Model", *FORMS.values()], rows)


# What a failed try did wrong, by the error that ended the program. The first one that fits wins.
MISTAKES = [
    ("A `{` in a string, which starts a field", r"starts a field|a field in a string"),
    (
        "A type used like a class of Python",
        r"a [A-Z]\w* has no field|cannot have the metamethod|is a method, so it|'fn' expected near",
    ),
    ("A function with too many parameters, as for `sort`", r"bad argument count to 'fn'"),
    ("`max`, `min`, or `sum` called as a function", r"variable '(max|min|sum)' not declared"),
    ('`f"…"`', r"needs no `f` before it"),
    ("A module that isn't there", r"unexpected 're' |module '\S+' not found|there is no module"),
    (
        "Another name, field, or method that isn't there",
        r"not declared|NameError|AttributeError|has no (method|field)|attempt to call a nil value",
    ),
    ("Other wrong arguments", r"bad argument|TypeError: \S+\(\) (takes|got|missing)"),
]
SYNTAX = "Other syntax that the language lacks"
OTHER = "Another error"
WRONG = "A wrong result"
SLOW = "No end within 5 s"


def mistake(failure):
    """The kind of mistake behind a failure, from the message that the model got."""
    if "with this error" in failure:
        message = failure.rstrip().rsplit("```", 2)[1]
        if name := next((name for name, sign in MISTAKES if re.search(sign, message)), None):
            return name
        # What else keeps a program from starting is its syntax.
        return SYNTAX if failure.startswith("The program doesn't run") else OTHER
    return SLOW if re.search(r"(didn't|doesn't) finish in", failure) else WRONG


def mistake_table(runs):
    """What the failed tries did wrong, in each form, with the dense ones as one group."""
    groups = {title: (form,) for form, title in FORMS.items() if form not in DENSE_FORMS}
    groups["Dense forms"] = DENSE_FORMS
    found = {
        group: Counter(
            mistake(attempt["failure"])
            for run in runs
            if run["form"] in forms
            for attempt in run["tries"]
            if attempt["failure"]
        )
        for group, forms in groups.items()
    }
    names = [name for name, _ in MISTAKES] + [SYNTAX, OTHER, WRONG, SLOW]
    rows = [[name, *(str(found[group][name]) for group in groups)] for name in names]
    totals = [
        str(sum(tries(run) for run in runs if run["form"] in forms)) for forms in groups.values()
    ]
    table(["What was wrong", *groups], [*rows, ["All tries, passed ones included", *totals]])


SKIPPED = re.compile(r"\s+|--[^\n]*")
TOKEN = re.compile(r"[A-Za-z_]\w*|\d[\w.]*|=>|==|!=|<=|>=|\.\.\.?|\?\?|\S")
STRING = '""'


def tokens_of(code, form, start=0, ends="", found=None):
    """The tokens of a program in a dense form, each string as one, with those of its fields."""
    found = [] if found is None else found
    depth, i = 0, start
    while i < len(code):
        if match := SKIPPED.match(code, i):
            i = match.end()
        elif code[i] == '"' or (code[i] == "'" and form != "symbols"):
            i = after_string(code, form, i, found)
        elif code[i] == ends and depth == 0:
            return found, i + 1
        else:
            token = TOKEN.match(code, i)[0]
            depth += (token in "([{") - (token in ")]}")
            found.append(token)
            i += len(token)
    return found, i


def after_string(code, form, i, found):
    """Add the string at `i` to the tokens, and return the position after it."""
    quote = '"""' if code.startswith('"""', i) else code[i]
    raw = i > 0 and code[i - 1] == "r" and found[-1:] == ["r"]
    found.append(STRING)
    i += len(quote)
    while i < len(code) and not code.startswith(quote, i):
        if code[i] == "\\" and not raw:
            i += 2
        elif code[i] == "{" and not raw:
            found.append(";")
            _, i = tokens_of(code, form, i + 1, "}", found)
            found.append(";")
        else:
            i += 1
    return i + len(quote)


def names_an_argument(tokens):
    """Whether a call names an argument, as in `f(x, n = 2)`."""
    calls = []
    for i, token in enumerate(tokens):
        if token in "([{":
            called = token == "(" and i > 0 and re.fullmatch(r"[A-Za-z_]\w*|[)\]]", tokens[i - 1])
            declared = {"fn", "\\", "type", "def"} & set(tokens[max(0, i - 2) : i])
            calls.append(bool(called) and not declared)
        elif token in ")]}" and calls:
            calls.pop()
        elif token == "=" and calls and calls[-1] and tokens[i - 2] in "(,":
            return True
    return False


# What models write from habit in the dense forms, in the tokens of a program with a space between.
HABITS = [
    ('`f"…"`', r' f ""'),
    ("`def`", r" def \w+ \("),
    ("Named arguments", names_an_argument),
    ("`{a, b}` as a map", r" (=|return|\[|=>|\?\?) \{ \w+ (, \w+ )+\} (?!=|in )"),
    ("`len(x)`", r"(?<! \.)(?<! fn) len \("),
    ("`max(…)`, `min(…)`, or `sum(…)`", r"(?<! \.)(?<! fn) (max|min|sum) \("),
    ("`None`, `True`, or `False`", r" (None|True|False) "),
    ("`import`", r" import \w"),
    ('`"-" * n`', r' "" \* [\w(#]'),
    ("`self.x`, which is allowed", r" self \. "),
]


def habit_table(models, runs):
    """How many first answers in the dense forms hold each habit."""
    first = defaultdict(list)
    for run in runs:
        if run["form"] in DENSE_FORMS:
            tokens, _ = tokens_of(run["tries"][0]["program"], run["form"])
            first[run["model"]].append(tokens)
    rows = []
    for habit, sign in HABITS:
        row = [habit]
        for name in models:
            holds = sign if callable(sign) else lambda t: re.search(sign, f" {' '.join(t)} ")
            row.append(str(sum(bool(holds(tokens)) for tokens in first[name])))
        rows.append(row)
    rows.append(["Answers", *(str(len(first[name])) for name in models)])
    table(["Habit", *(details["name"] for details in models.values())], rows)


def failure_table(runs):
    """How the first tries failed in each language."""

    def kind(run):
        failure = run["tries"][0]["failure"]
        if failure is None:
            return "Right"
        if "with this error" not in failure:
            return SLOW if mistake(failure) == SLOW else WRONG
        starts = not failure.startswith("The program doesn't run")
        return "An error in a check" if starts else "The program doesn't start"

    found = {form: Counter(kind(run) for run in runs if run["form"] == form) for form in LANGUAGES}
    names = ["Right", "The program doesn't start", "An error in a check", WRONG, SLOW]
    rows = [[name, *(str(found[form][name]) for form in LANGUAGES)] for name in names]
    table(["First try", *LANGUAGES.values()], rows)


def language_tables(models, runs, again):
    """The tables of how often the models were right, which the website's benchmarks show."""
    section(
        "How often the models were right in each language",
        "The share of answers that passed every hidden check of their task: the first answer, and "
        "one of at most five. It is the mean of the seven models, each of which counts as much as "
        "another. The range holds 95% of 2,000 tests of eight tasks, drawn at random from the "
        "eight with repeats. The prices are those of a session of all eight tasks, against Python "
        "and against today's syntax of Lunite, each the median of the models. mlua runs Lua 5.5, "
        "so that row stands for it too.",
    )
    accuracy_table(models, runs)
    section(
        "How often they were right in Lunite, against each other language",
        "How many more or fewer answers were right in today's syntax, in points of a percentage, "
        "with a range drawn in the same way. A range that holds 0 means that the test can't tell "
        "the two apart.",
    )
    gap_table(runs)
    section(
        "The four languages for a Rust program, pair by pair",
        "How many more or fewer answers were right in the first language of a pair than in the "
        "other, in points of a percentage, with a range drawn in the same way.",
    )
    pair_table(runs)
    section(
        "How sure the order of the languages is",
        "Each language against the one that comes after it, when the one that was most often right "
        "on the first try comes first. The range is drawn in the same way.",
    )
    order_table(runs)
    names = {name: details["name"] for name, details in models.items()}
    tasks = {task: f"`{task}`" for task in dict.fromkeys(run["task"] for run in runs)}
    section("Right on the first try, by model", "How many runs had a right first answer.")
    count_table(names, runs, "model", 1)
    section("Right within five tries, by model", "How many runs ended with a right answer.")
    count_table(names, runs, "model", 5)
    section("Right on the first try, by task", "The same runs, by task.")
    count_table(tasks, runs, "task", 1)
    section("How the first tries failed", "What stopped the first answer, in each language.")
    failure_table(runs)
    section(
        "The same runs on two days",
        "The models did Python, Lua, and both syntaxes of Lunite on December 27, 2026, Monty and "
        "Rhai on January 1, 2027, and the other languages on December 29, 2026. That day, they "
        "also did some of the first ones again. The columns compare the models that did a language "
        "on both days.",
    )
    again_table(runs, again)
    price_tables(models, runs, LANGUAGES, ", in each language")


def main():
    models, runs, low, again, sessions = load()
    print("# The tables of the test\n")
    print("`report.py` wrote these tables from the runs in this folder.")
    print("[The test's page](../README.md) describes the tasks, forms, models, and counts.\n")
    price_tables(models, runs, FORMS)
    section(
        "What each finished task took",
        "The four counts of tokens are for each finished task: what a model read for the first "
        "time, read again in a later request, showed, and only thought. The last column is the "
        "price of 1,000 finished tasks, with the page read in each.",
    )
    finished_table(models, runs)
    section(
        "How sure the prices are",
        "The range holds 95% of 2,000 sessions drawn at random from the eight tasks. The next "
        "column counts the tasks that cost less than in Python, with the page read in each. The "
        "others give the price in four more ways: with the page read in each task, with the first "
        "answers alone, counted in tokens, and in real sessions of all eight tasks.",
    )
    ratio_table(models, runs, sessions)
    section(
        "Where the difference comes from",
        "How much more or less a session costs for what a model read, showed, and only thought, "
        "as a share of its price in Python.",
    )
    parts_table(models, runs)
    if sessions:
        section(
            "Real sessions of eight tasks",
            "The means of the sessions in which a model did all eight tasks in one conversation. "
            "The tries are for each task.",
        )
        session_table(models, sessions)
    if low:
        section(
            "The dense form against Python, at two efforts",
            "The first two columns give the price of a session against Python at each effort. The "
            "next four give the hidden tokens for each task.",
        )
        effort_table(models, runs, low)
    section(
        "The length of the first answers",
        "The tokens of the first answers to all eight tasks together, as each model counts them. "
        "The length against Python is in parentheses. Gemini's requests can't be split by answer.",
    )
    size_table(models, runs)
    section(
        "The length of each page",
        "The tokens that the page of a form adds to a request in Python, as each model counts "
        "them.",
    )
    page_table(models, runs)
    section(
        "The size of each task",
        "The mean tokens of the first answers in Python, as each model counts them.",
    )
    task_table(models, runs)
    section("How many tries failed", "A model had at most five tries for each task.")
    tries_table(models, runs)
    section(
        "What the failed tries did wrong",
        "Each failed try counts once, under the error that stopped it.",
    )
    mistake_table(runs)
    section(
        "Habits in the first answers in the dense forms",
        "How many first answers hold a form that models know from other languages. The dense "
        "syntax refuses each one but the last.",
    )
    habit_table(models, runs)
    language_tables(models, runs, again)


if __name__ == "__main__":
    main()
