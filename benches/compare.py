"""Time the programs in benches/ in Lunite and in other languages, for the website.

Run it from the repository's root, after `cargo build --release -p lunite-cli --locked`:

    python3 benches/compare.py

It prints what it measured as JSON, and writes the rows of the table in site/index.html. Then
`cargo xtask site` draws the page's graphs from them.

It measures three things:

- 15 of the programs of benches/lua/, those that benches/ has in the other languages too, and an
  empty script. Each time is that of a whole process, its start included.
- What a program that embeds a language pays for it. `cargo bench -p lunite --bench embed` times
  Lunite in a Rust program, and the programs in benches/embed/ time other languages in C.
- The tokens in the code of the 15 programs, in OpenAI's o200k_base vocabulary.

The languages take turns, so that a hot machine slows them all alike, and each time is the median of
the rounds. A run that other programs disturbed is done again, so the script takes about ten minutes
on a quiet machine, and longer on one that is busy now and then. This script only compares
languages; `cargo xtask bench` measures what docs/00-overview.md sets budgets for.

It needs Linux, GNU time at /usr/bin/time, a C compiler, python3, ruby, perl, and node on the PATH,
and what a C program needs to embed Python and Perl. Three environment variables name the rest:

- LUNITE_PUC_LUA: PUC-Rio Lua 5.5.1, in the folder where `make` built it, which also holds its
  headers and its library.
- LUNITE_LUAJIT: LuaJIT, in the same way.
- LUNITE_O200K: the vocabulary, the file o200k_base.tiktoken that OpenAI publishes.
"""

import base64
import json
import math
import os
import platform
import re
import statistics
import subprocess
import sys
import tempfile
import time

# How often each program runs, and how often an empty script does. With 5 rounds, two runs of this
# script gave times up to 12% apart.
ROUNDS = 15
STARTS = 31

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

LUNITE = "target/release/lunite"
LUA = os.environ["LUNITE_PUC_LUA"]
LUAJIT = os.environ["LUNITE_LUAJIT"]

# What makes `node` print its name with its version, since the page calls the language JavaScript.
NODE = "`Node.js ${process.versions.node}`"

# For each language: the command, its folder and extension, and the command that prints its version,
# which for Lunite is the commit, since `lunite` prints none.
LANGUAGES = {
    "Lunite": ([LUNITE, "run"], "lua", "lit", ["git", "rev-parse", "--short", "HEAD"]),
    "Lua": ([LUA], "lua/reference", "lua", [LUA, "-v"]),
    "Python": (["python3"], "python", "py", ["python3", "--version"]),
    "Ruby": (["ruby"], "ruby", "rb", ["ruby", "--version"]),
    "Perl": (["perl"], "perl", "pl", ["perl", "-e", "print $^V"]),
    "LuaJIT": ([LUAJIT], "lua/reference", "lua", [LUAJIT, "-v"]),
    "JavaScript": (["node"], "javascript", "js", ["node", "-p", NODE]),
}

# The benchmark of Lunite inside a Rust program.
EMBED = ["cargo", "bench", "-p", "lunite", "--bench", "embed", "--locked", "--quiet"]

# Each figure of `EMBED`, and of the programs in benches/embed/, and what the page calls it.
FIGURES = {
    "state": "Make a state and free it, µs",
    "memory": "Memory of each state, KB",
    "call": "The program calls a script’s function, ns",
    "callback": "A script calls the program’s function, ns",
}

# What o200k_base splits a text into before it looks for tokens, for a text in ASCII.
SUFFIX = r"(?i:'s|'t|'re|'ve|'m|'ll|'d)?"
PIECE = re.compile(
    rf"[^\r\nA-Za-z0-9]?[A-Z]*[a-z]+{SUFFIX}|[^\r\nA-Za-z0-9]?[A-Z]+[a-z]*{SUFFIX}|[0-9]{{1,3}}"
    r"| ?[^\sA-Za-z0-9]+[\r\n/]*|\s*[\r\n]+|\s+(?!\S)|\s+"
)

# The version in what a language prints, or the commit.
VERSION = re.compile(r"(?:Node\.js )?\d+\.\d+[.\d]*|^[0-9a-f]{7,}$", re.MULTILINE)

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


def run(command):
    """Run a command to its end, and return the time it took and the words it printed."""
    start = time.perf_counter()
    ended = subprocess.run(command, capture_output=True, text=True, check=True)
    return time.perf_counter() - start, ended.stdout.split()


def peak_kib(command):
    """Return a command's peak resident memory in KiB.

    GNU time starts it, because Linux counts the memory of the process that starts a program
    toward that program's peak, and this script's own is larger than some of the results.
    """
    with tempfile.NamedTemporaryFile("r") as report:
        timed = ["/usr/bin/time", "-f", "%M", "-o", report.name, *command]
        subprocess.run(timed, stdout=subprocess.DEVNULL, check=True)
        return int(report.read())


def words(*command):
    """Return the words that a command prints."""
    return subprocess.run(command, capture_output=True, text=True, check=True).stdout.split()


def hosts(folder):
    """Build the programs in benches/embed/ in `folder`, and return the command that runs each."""

    def lua(program, library):
        home = os.path.dirname(os.path.realpath(program))
        return ["lua.c", f"-I{home}", f"{home}/{library}", "-lm", "-ldl"]

    # `-lperl` needs a link that not every system has, so the linker gets the library's own name.
    perl = words("perl", "-MExtUtils::Embed", "-e", "ccopts; ldopts")
    [library] = words("perl", "-MConfig", "-e", "print $Config{libperl}")
    sources = {
        "Lua": lua(LUA, "liblua.a"),
        "LuaJIT": lua(LUAJIT, "libluajit.a"),
        "Python": [
            "python.c",
            *words("python3-config", "--includes"),
            *words("python3-config", "--embed", "--ldflags"),
        ],
        "Perl": ["perl.c", *(f"-l:{library}" if flag == "-lperl" else flag for flag in perl)],
    }
    built = {}
    for name, (source, *flags) in sources.items():
        built[name] = [os.path.join(folder, name)]
        command = ["cc", "-O2", "-D_GNU_SOURCE", f"benches/embed/{source}", *flags]
        subprocess.run([*command, "-o", *built[name]], check=True)
    return built


def embedded():
    """Return each figure of each language that a program can embed: the median of the rounds."""
    # The builds come first, so that nothing else runs while the programs do.
    subprocess.run([*EMBED, "--no-run"], check=True)
    with tempfile.TemporaryDirectory() as folder:
        commands = {"Lunite": EMBED, **hosts(folder)}
        rounds = {name: [] for name in commands}
        for _ in range(ROUNDS):
            for name, command in commands.items():
                said = undisturbed(lambda: words(*command))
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
        html += row(
            figure,
            name,
            lambda data: number(data["embedded"][figure]) if data["embedded"] else "—",
        )
    html += row(
        "tokens",
        f"Tokens in the code of all {count} programs",
        lambda data: f"{data['tokens']:,}" if data["tokens"] else "—",
    )
    return html + "</tbody>\n"


def main():
    versions = {}
    for name, (_, _, _, version) in LANGUAGES.items():
        said = subprocess.run(version, capture_output=True, text=True, check=True)
        versions[name] = VERSION.search(said.stdout or said.stderr)[0]

    commands, answers = {}, {}
    for name, (command, folder, extension, _) in LANGUAGES.items():
        for program in PROGRAMS:
            commands[name, program] = [*command, f"benches/{folder}/{program}.{extension}"]

    figures = embedded()
    times = {key: [] for key in commands}
    for number in range(ROUNDS):
        print(f"round {number + 1} of {ROUNDS}", file=sys.stderr)
        for (name, program), command in commands.items():
            taken, answer = undisturbed(lambda: run(command))
            times[name, program].append(taken)
            if answers.setdefault(program, answer) != answer:
                sys.exit(f"{name} gives another answer for {program}: {answer}")

    starts = {name: [] for name in LANGUAGES}
    with tempfile.TemporaryDirectory() as folder:
        empty = {}
        for name, (command, _, extension, _) in LANGUAGES.items():
            path = os.path.join(folder, f"empty.{extension}")
            open(path, "w").close()
            empty[name] = [*command, path]
        for _ in range(STARTS):
            taken = undisturbed(lambda: [run(command)[0] for command in empty.values()])
            for name, seconds in zip(empty, taken):
                starts[name].append(seconds)
        idle = {name: peak_kib(command) for name, command in empty.items()}

    result = {
        "date": time.strftime("%Y-%m-%d"),
        "system": f"{platform.system()} {platform.machine()}",
        "rounds": ROUNDS,
        "languages": {},
    }
    for name in LANGUAGES:
        result["languages"][name] = {
            "version": versions[name],
            "start_ms": round(statistics.median(starts[name]) * 1000, 2),
            "start_kib": idle[name],
            "ms": {p: round(statistics.median(times[name, p]) * 1000, 1) for p in PROGRAMS},
            "fastest_ms": {p: round(min(times[name, p]) * 1000, 1) for p in PROGRAMS},
            "peak_kib": {p: peak_kib(commands[name, p]) for p in PROGRAMS},
            "embedded": figures.get(name),
            # LuaJIT runs Lua's programs.
            "tokens": None if name == "LuaJIT" else tokens(commands[name, p][-1] for p in PROGRAMS),
        }
    print(json.dumps(result, indent=2))
    with open(PAGE, encoding="utf-8") as file:
        page = file.read()
    page = ROWS.sub(lambda _: table(result["languages"]), page)
    with open(PAGE, "w", encoding="utf-8") as file:
        file.write(page)


if __name__ == "__main__":
    main()
