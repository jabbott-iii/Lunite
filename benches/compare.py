"""Measure Lunite, Monty, Rhai, and mlua for the website.

Run it from the repository's root:

    python3 benches/compare.py

It prints what it measured as JSON, and writes the rows of the table in site/index.html. Then
`cargo xtask site` draws the page's graphs from them.

Each of the four is a language that Rust programs embed, so each runs inside a small Rust program of
its own, in benches/hosts/. Three of those need crates from crates.io, which Cargo downloads on the
first run. They stay out of Lunite's own workspace (ADR-0113: measure Lunite against Monty, Rhai,
and mlua in packages outside the workspace).

It measures four things:

- What each language adds to a Rust project: how long a build of its program from nothing takes, the
  crates and the lines of code in it, and the size of the program.
- 15 of the programs of benches/lua/, those that benches/ has in each language, and an empty script.
  Each time is that of a whole process, its start included.
- What a program pays for a state and for a call, which each program measures by itself.
- The tokens in the code of the 15 programs, in OpenAI's o200k_base vocabulary.

The languages take turns, so that a hot machine slows them all alike, and each time is the median of
the rounds. A run that other programs disturbed is done again, so the script takes about 25 minutes
on a quiet machine, and longer on one that is busy now and then. This script only compares
languages; `cargo xtask bench` measures what docs/00-overview.md sets budgets for.

It needs Linux, GNU time at /usr/bin/time, and a C compiler, since mlua compiles Lua. Two
environment variables name the rest:

- LUNITE_O200K: the vocabulary, the file o200k_base.tiktoken that OpenAI publishes.
- LUNITE_HOSTS: where the script makes the folder for its builds, which it removes at the end. It
  is target/hosts without it, and needs about 1 GB.
"""

import base64
import glob
import json
import math
import os
import platform
import re
import shutil
import statistics
import subprocess
import sys
import tempfile
import time
import typing

# How often each program runs, how often an empty script does, and how often each language's program
# is built. With 5 rounds of the programs, two runs of this script gave times up to 12% apart.
ROUNDS = 15
STARTS = 31
BUILDS = 3

# A run counts when other programs took at most this much of one processor meanwhile. The script
# gives up after waiting this many seconds in a row for one that counts.
OTHERS = 0.5
PATIENCE = 1800

# Each program, and what the page calls it.
PROGRAMS = {
    "loop": "Add 10,000,000 times",
    "fib": "Recursive fib(30)",
    "closures": "Call 3,000,000 closures",
    "sieve": "Primes below 2,000,000",
    "matrix": "Multiply two 120 × 120 matrices",
    "planets": "Move five planets 30,000 steps",
    "objects": "Make 1,000,000 objects",
    "trees": "Build and walk 20 trees",
    "sort": "Sort 200,000 records",
    "words": "Count 500,000 words",
    "rows": "Write 200,000 CSV rows",
    "logs": "Match 150,000 log lines",
    "files": "Write and read 400,000 lines",
    "errors": "Catch 200,000 errors",
    "compile": "Compile 30,000 functions",
}


class Language(typing.NamedTuple):
    """A language, as a Rust program embeds it."""

    # The folder of that program in benches/hosts/, which has the name of the language's crate.
    host: str
    # The folder of its scripts in benches/, and how their names end.
    scripts: str
    extension: str
    # The account on GitHub whose crates are the language's own.
    account: str
    # The C code that its build compiles, in Cargo's folder of downloaded crates.
    c_code: str = ""
    # What its program is built with in place of Cargo's default features.
    features: tuple = ()


LANGUAGES = {
    "Lunite": Language("lunite", "lua", "lit", "jabbott-iii"),
    "Monty": Language("monty", "monty", "py", "pydantic"),
    "Rhai": Language("rhai", "rhai", "rhai", "rhaiscript"),
    "mlua": Language("mlua", "lua/reference", "lua", "mlua-rs", "lua-src-*/lua-5.5.1/*.[ch]"),
}

# Two of them have another engine, which a project can choose. The page's text says how long the
# programs take on it, and no graph shows it.
ENGINES = {
    "rhai-grain": LANGUAGES["Rhai"]._replace(features=("--features", "grain")),
    "mlua-luajit": LANGUAGES["mlua"]._replace(
        features=("--no-default-features", "--features", "luajit")
    ),
}

# Each figure that the programs in benches/hosts/ measure, and what the page calls it.
FIGURES = {
    "state": "Make a state and free it, µs",
    "memory": "Memory of each state, KB",
    "call": "The program calls a script’s function, ns",
    "callback": "A script calls the program’s function, ns",
}

HOSTS = os.path.abspath(os.environ.get("LUNITE_HOSTS", "target/hosts"))

# A comment in Rust or C, or a string or a character, which may hold what looks like a comment.
COMMENT = re.compile(
    r"(?P<comment>//[^\n]*|/\*.*?\*/)"
    r'|[bc]?r(?P<hashes>#*)".*?"(?P=hashes)|[bc]?"(?:\\.|[^"\\])*"'
    r"|b?'(?:\\.[^'\n]*|[^'\\\n])'",
    re.DOTALL,
)

# The start of a module that only a build of the tests holds.
TESTS = re.compile(
    r"#\[cfg\(test\)\]\s*(?:#\[[^\]]*\]\s*)*(?:pub(?:\([a-z]+\))?\s+)?mod\s+\w+\s*\{"
)

# What o200k_base splits a text into before it looks for tokens, for a text in ASCII.
SUFFIX = r"(?i:'s|'t|'re|'ve|'m|'ll|'d)?"
PIECE = re.compile(
    rf"[^\r\nA-Za-z0-9]?[A-Z]*[a-z]+{SUFFIX}|[^\r\nA-Za-z0-9]?[A-Z]+[a-z]*{SUFFIX}|[0-9]{{1,3}}"
    r"| ?[^\sA-Za-z0-9]+[\r\n/]*|\s*[\r\n]+|\s+(?!\S)|\s+"
)

# The page, and the rows of its table, but for those of the test on AI models, which come last.
PAGE = "site/index.html"
ROWS = re.compile(r'(?<=<table id="numbers">\n).*?(?=<tbody id="agents">)', re.DOTALL)


def others():
    """Return the processor time in seconds that all programs but this one's have taken so far."""
    with open("/proc/stat", encoding="ascii") as file:
        user, nice, system, _, _, irq, softirq, steal = map(int, file.readline().split()[1:9])
    everyone = (user + nice + system + irq + softirq + steal) / os.sysconf("SC_CLK_TCK")
    return everyone - sum(os.times()[:4])


def watched(measure):
    """Call `measure`, and return its result and whether other programs left the machine to it."""
    start, before = time.perf_counter(), others()
    result = measure()
    # Linux counts processor time in steps of 10 ms, so a short run may be charged two of them.
    return result, others() - before <= OTHERS * (time.perf_counter() - start) + 0.02


def undisturbed(measure):
    """Call `measure` until other programs leave the machine to it, and return its result."""
    result, alone = watched(measure)
    for _ in range(PATIENCE):
        if alone:
            return result
        # It waits for a quiet second, and then tries again.
        if watched(lambda: time.sleep(1))[1]:
            result, alone = watched(measure)
    sys.exit("other programs keep this machine busy")


def run(command, folder="."):
    """Run a command to its end in `folder`, and return the time it took and what it printed."""
    start = time.perf_counter()
    ended = subprocess.run(command, cwd=folder, stdout=subprocess.PIPE, text=True, check=True)
    return time.perf_counter() - start, ended.stdout


def peak_kib(command, folder):
    """Return a command's peak resident memory in KiB, when it runs in `folder`.

    GNU time starts it, because Linux counts the memory of the process that starts a program
    toward that program's peak, and this script's own is larger than some of the results.
    """
    with tempfile.NamedTemporaryFile("r") as report:
        run(["/usr/bin/time", "-f", "%M", "-o", report.name, *command], folder)
        return int(report.read())


def cargo(command, language, *more):
    """Run a command of Cargo on a language's program, and return the time it took and its text."""
    manifest = f"benches/hosts/{language.host}/Cargo.toml"
    return run(["cargo", command, "--locked", "--quiet", "--manifest-path", manifest, *more])


def build(language, folder):
    """Build a language's program in `folder`, and return the time it took in seconds."""
    chosen = ["--release", "--offline", "--target-dir", folder, *language.features]
    return cargo("build", language, *chosen)[0]


def build_times(folders):
    """Return the time in seconds that a build of each language's program from nothing takes. The
    last of these builds stays in the language's folder of `folders`."""
    seconds = {name: [] for name in LANGUAGES}
    for number in range(BUILDS):
        print(f"build {number + 1} of {BUILDS}", file=sys.stderr)
        for name, language in LANGUAGES.items():

            def from_nothing():
                shutil.rmtree(folders[name], ignore_errors=True)
                return build(language, folders[name])

            seconds[name].append(undisturbed(from_nothing))
    return {name: statistics.median(taken) for name, taken in seconds.items()}


def crates(language):
    """Return the crates that a language adds to a project: each one's name, with its version and
    the address of its repository."""
    shape = ["--prefix", "none", "--edges", "normal,build", "--format", "{p}|{r}"]
    found = {}
    for line in cargo("tree", language, *shape)[1].splitlines():
        crate, repository = line.removesuffix(" (*)").split("|")
        name, version = crate.split()[:2]
        found[name, version] = repository
    return {crate: where for crate, where in found.items() if crate[0] != f"host-{language.host}"}


def lines(path):
    """Return how many lines of a file in Rust or C hold code that isn't a test."""

    def bare(found):
        # A comment goes, and a string keeps its lines but not what they say.
        quote = "" if found["comment"] else '"'
        return quote + f"\n{quote}" * found[0].count("\n")

    with open(path, encoding="utf-8", errors="replace") as file:
        code = COMMENT.sub(bare, file.read())
    while tests := TESTS.search(code):
        end, depth = tests.end(), 1
        while depth and end < len(code):
            depth += {"{": 1, "}": -1}.get(code[end], 0)
            end += 1
        code = code[: tests.start()] + code[end:]
    return sum(1 for line in code.split("\n") if line.strip())


def code_read(language, folder):
    """Return the lines of Rust and C that the build of a language's program in `folder` read, but
    for those of that program and those that the build itself wrote."""
    read = set()
    for record in glob.glob(f"{folder}/release/**/*.d", recursive=True):
        with open(record, encoding="utf-8") as file:
            read.update(path for line in file for path in line.split(": ")[-1].split())
    ours = os.path.abspath("crates") + "/"
    downloaded = {path for path in read if "/registry/src/" in path}
    code = {path for path in downloaded if path.endswith(".rs")}
    code |= {path for path in read if path.endswith(".rs") and path.startswith(ours)}
    if language.c_code:
        home = re.match(r".*/registry/src/[^/]+/", min(downloaded))[0]
        code.update(glob.glob(home + language.c_code))
    return sum(map(lines, code))


def burden(language, folder):
    """Return what a language adds to a Rust project whose build is in `folder`, but for the time
    that the build took."""
    added = crates(language)
    own = f"https://github.com/{language.account}/"
    [version] = [version for crate, version in added if crate == language.host]
    return {
        "version": version.removeprefix("v"),
        "crates": len(added),
        "others": sum(not where.startswith(own) for where in added.values()),
        "lines": code_read(language, folder),
        "size": os.path.getsize(f"{folder}/release/host"),
    }


def embedded(hosts):
    """Return what each language's program measures by itself: the median of the rounds."""
    rounds = {name: [] for name in hosts}
    for _ in range(ROUNDS):
        for name, host in hosts.items():
            said = undisturbed(lambda: run([host, "--embed"])[1]).split()
            rounds[name].append(dict(zip(said[::2], map(float, said[1::2]))))
    return {
        name: {figure: statistics.median(said[figure] for said in ran) for figure in FIGURES}
        for name, ran in rounds.items()
    }


def tokens(paths):
    """Return the number of tokens in the files at `paths`, by byte pair encoding."""
    with open(os.environ["LUNITE_O200K"], "rb") as file:
        ranks = {base64.b64decode(token): int(rank) for token, rank in map(bytes.split, file)}
    count = 0
    for path in paths:
        with open(path, encoding="ascii") as file:
            pieces = PIECE.findall(file.read())
        for piece in pieces:
            parts = [bytes([byte]) for byte in piece.encode()]
            while True:
                pairs = [a + b for a, b in zip(parts, parts[1:])]
                best = min(pairs, key=lambda pair: ranks.get(pair, math.inf), default=None)
                if best not in ranks:
                    break
                at = pairs.index(best)
                parts[at : at + 2] = [best]
            count += len(parts)
    return count


def program_times(commands, folder):
    """Return the times in seconds of each command, which runs in `folder`. Each key of `commands`
    is a language's name and a program's, and the languages must agree on the program's answer."""
    times, answers = {key: [] for key in commands}, {}
    for number in range(ROUNDS):
        print(f"round {number + 1} of {ROUNDS}", file=sys.stderr)
        for (name, program), command in commands.items():
            taken, answer = undisturbed(lambda: run(command, folder))
            times[name, program].append(taken)
            if answers.setdefault(program, answer.split()) != answer.split():
                sys.exit(f"{name} gives another answer for {program}: {answer}")
    return times


def start_times(commands, folder):
    """Return the median time in seconds of each language's command, which runs an empty script."""
    starts = {name: [] for name in commands}
    for _ in range(STARTS):
        taken = undisturbed(lambda: [run(command, folder)[0] for command in commands.values()])
        for name, seconds in zip(commands, taken):
            starts[name].append(seconds)
    return {name: statistics.median(seconds) for name, seconds in starts.items()}


def table(languages):
    """Return the table in HTML: a row for each figure, with a column for each language.

    `data-row` names the row. The page's graph of that name shows it, under the row's own title.
    """

    def row(key, name, value):
        cells = "".join(f"<td>{value(data)}</td>" for data in languages.values())
        return f'<tr data-row="{key}"><th scope="row">{name}</th>{cells}</tr>\n'

    def number(value, places=2):
        # Three digits that count, and at most `places` after the point.
        digits = 2 - math.floor(math.log10(value))
        return f"{value:,.{min(max(digits, 0), places)}f}"

    def megabytes(kib):
        return number(kib * 1024 / 1e6)

    count = len(PROGRAMS)
    names = "".join(f'<th scope="col">{name}</th>' for name in languages)
    html = f'<thead><tr><th scope="col">Figure</th>{names}</tr></thead>\n<tbody>\n'
    html += row("version", "Version", lambda data: data["version"])
    html += row("crates", "Crates in the build", lambda data: f"{data['crates']:,}")
    html += row("others", "Crates from other projects", lambda data: f"{data['others']:,}")
    html += row("lines", "Lines of code in those crates", lambda data: f"{data['lines']:,}")
    html += row("build", "Build it all from nothing, s", lambda data: number(data["build_s"], 1))
    html += row("size", "Size of the program, MB", lambda data: number(data["size"] / 1e6))
    html += row("start", "Start an empty script, ms", lambda data: number(data["start_ms"]))
    html += row(
        "all",
        f"Average time of all {count} programs, ms",
        lambda data: number(statistics.geometric_mean(data["ms"].values())),
    )
    html += row("rest", "Memory of an empty script, MB", lambda data: megabytes(data["start_kib"]))
    html += row(
        "work",
        f"Average peak memory of all {count} programs, MB",
        lambda data: megabytes(statistics.geometric_mean(data["peak_kib"].values())),
    )
    for program, name in PROGRAMS.items():
        html += row(program, f"{name}, ms", lambda data: number(data["ms"][program], 1))
    for figure, name in FIGURES.items():
        html += row(figure, name, lambda data: number(data["embedded"][figure]))
    html += row(
        "tokens",
        f"Tokens in the code of all {count} programs",
        lambda data: f"{data['tokens']:,}",
    )
    return html + "</tbody>\n"


def milliseconds(times, name):
    """Return the median time in milliseconds of each program in a language."""
    return {p: round(statistics.median(times[name, p]) * 1000, 1) for p in PROGRAMS}


def script(language, program):
    """Return the path of a program's script in a language."""
    return os.path.abspath(f"benches/{language.scripts}/{program}.{language.extension}")


def measure(builds, folder):
    """Return what this script measures of each language, and the times of the other engines.

    It builds their programs in `builds`, and runs them in `folder`. That one is in the system's
    folder for temporary files, where two of the languages write theirs, so all four write to the
    same disk.
    """
    folders = {name: os.path.join(builds, name) for name in {**LANGUAGES, **ENGINES}}
    seconds = build_times(folders)
    for name, language in ENGINES.items():
        build(language, folders[name])
    hosts = {name: f"{built}/release/host" for name, built in folders.items()}
    commands = {
        (name, program): [hosts[name], script(language, program)]
        for name, language in {**LANGUAGES, **ENGINES}.items()
        for program in PROGRAMS
    }

    figures = embedded({name: hosts[name] for name in LANGUAGES})
    times = program_times(commands, folder)
    empty = os.path.join(folder, "empty")
    open(empty, "w").close()
    idle = {name: [hosts[name], empty] for name in LANGUAGES}
    starts = start_times(idle, folder)
    languages = {
        name: {
            **burden(language, folders[name]),
            "build_s": round(seconds[name], 1),
            "start_ms": round(starts[name] * 1000, 2),
            "start_kib": peak_kib(idle[name], folder),
            "ms": milliseconds(times, name),
            "fastest_ms": {p: round(min(times[name, p]) * 1000, 1) for p in PROGRAMS},
            "peak_kib": {p: peak_kib(commands[name, p], folder) for p in PROGRAMS},
            "embedded": figures[name],
        }
        for name, language in LANGUAGES.items()
    }
    return languages, {name: milliseconds(times, name) for name in ENGINES}


def main():
    # These two come first, since they end the script at once when something it needs is missing.
    counts = {
        name: tokens(script(language, program) for program in PROGRAMS)
        for name, language in LANGUAGES.items()
    }
    for language in LANGUAGES.values():
        cargo("fetch", language)

    os.makedirs(HOSTS, exist_ok=True)
    with tempfile.TemporaryDirectory(dir=HOSTS) as builds, tempfile.TemporaryDirectory() as folder:
        languages, engines = measure(builds, folder)
    for name, count in counts.items():
        languages[name]["tokens"] = count
    # A version of Lunite's own says less than the commit, until it has releases that people use.
    languages["Lunite"]["version"] = run(["git", "rev-parse", "--short", "HEAD"])[1].strip()
    result = {
        "date": time.strftime("%Y-%m-%d"),
        "system": f"{platform.system()} {platform.machine()}",
        "rounds": ROUNDS,
        "languages": languages,
        "engines": engines,
    }
    print(json.dumps(result, indent=2))
    with open(PAGE, encoding="utf-8") as file:
        page = file.read()
    page = ROWS.sub(lambda _: table(languages), page)
    with open(PAGE, "w", encoding="utf-8") as file:
        file.write(page)


if __name__ == "__main__":
    main()
