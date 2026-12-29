"""Time the programs in benches/ in Lunite and in other languages, for the website.

Run it from the repository's root, after `cargo build --release -p lunite-cli --locked`:

    python3 benches/compare.py

It prints what it measured as JSON, and writes the rows of the table in site/index.html, which the
page's charts read, and the figures of `cargo bench -p lunite --bench embed`, which times Lunite
inside a Rust program. `cargo xtask site` then brings site/llms-full.txt up to date.

It needs Linux, GNU time at /usr/bin/time, and python3, ruby, perl, and node on the PATH. It takes
PUC-Rio Lua 5.5.1 from LUNITE_PUC_LUA, and LuaJIT from LUNITE_LUAJIT, or as `lua` and `luajit` on
the PATH.

Each time is that of a whole process, its start included. The languages take turns, so that a hot
machine slows them all alike, and each figure is the median of the rounds. A run that other programs
disturbed is done again, so the script takes about three minutes on a quiet machine, and longer on
one that is busy now and then. `cargo xtask bench` (M5.1) will check Lunite against its budgets;
this script only compares languages.
"""

import json
import os
import platform
import re
import statistics
import subprocess
import sys
import tempfile
import time

ROUNDS = 5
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
LUA = os.environ.get("LUNITE_PUC_LUA", "lua")
LUAJIT = os.environ.get("LUNITE_LUAJIT", "luajit")

# For each language: the command, its folder and extension, and the command that prints its version,
# which for Lunite is the commit, since `lunite` prints none.
LANGUAGES = {
    "Lunite": ([LUNITE, "run"], "lua", "lit", ["git", "rev-parse", "--short", "HEAD"]),
    "Lua": ([LUA], "lua/reference", "lua", [LUA, "-v"]),
    "Python": (["python3"], "python", "py", ["python3", "--version"]),
    "Ruby": (["ruby"], "ruby", "rb", ["ruby", "--version"]),
    "Perl": (["perl"], "perl", "pl", ["perl", "-e", "print $^V"]),
    "LuaJIT": ([LUAJIT], "lua/reference", "lua", [LUAJIT, "-v"]),
    "Node.js": (["node"], "javascript", "js", ["node", "--version"]),
}

# The benchmark of Lunite inside a Rust program.
EMBED = ["cargo", "bench", "-p", "lunite", "--bench", "embed", "--locked", "--quiet"]

# The version in what a language prints, or the commit.
VERSION = re.compile(r"\d+\.\d+[.\d]*|^[0-9a-f]{7,}$", re.MULTILINE)

# The page, the rows of its table, and each figure of `EMBED`, which its element names.
PAGE = "site/index.html"
ROWS = re.compile(r'(?<=<table id="numbers">\n).*?(?=</table>)', re.DOTALL)
FIGURE = re.compile(r'(?<=data-figure=")(\w+)">[^<]*')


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


def table(languages):
    """Return the table in HTML: a row for each figure, with a column for each language.

    `data-row` tells the page's charts what a row holds.
    """

    def row(kind, name, value):
        cells = "".join(f"<td>{value(data)}</td>" for data in languages.values())
        return f'<tr data-row="{kind}"><th scope="row">{name}</th>{cells}</tr>\n'

    def megabytes(kib):
        return f"{kib * 1024 / 1e6:.1f}"

    count = len(PROGRAMS)
    names = "".join(f'<th scope="col">{name}</th>' for name in languages)
    html = f'<thead><tr><th scope="col">Figure</th>{names}</tr></thead>\n<tbody>\n'
    html += row("version", "Version", lambda data: data["version"])
    html += row("start", "Start an empty script, ms", lambda data: f"{data['start_ms']:.2f}")
    html += row("rest", "Memory of an empty script, MB", lambda data: megabytes(data["start_kib"]))
    html += row(
        "work",
        f"Peak memory, mean of all {count} programs, MB",
        lambda data: megabytes(statistics.geometric_mean(data["peak_kib"].values())),
    )
    html += row(
        "all",
        f"Time, mean of all {count} programs, ms",
        lambda data: f"{statistics.geometric_mean(data['ms'].values()):,.1f}",
    )
    for program, name in PROGRAMS.items():
        html += row("program", f"{name}, ms", lambda data: f"{data['ms'][program]:,.1f}")
    return html + "</tbody>\n"


def main():
    versions = {}
    for name, (_, _, _, version) in LANGUAGES.items():
        said = subprocess.run(version, capture_output=True, text=True, check=True)
        versions[name] = VERSION.search(said.stdout or said.stderr)[0]

    # It compiles first, so that nothing else runs while the programs do.
    subprocess.run([*EMBED, "--no-run"], check=True)
    commands, answers = {}, {}
    for name, (command, folder, extension, _) in LANGUAGES.items():
        for program in PROGRAMS:
            commands[name, program] = [*command, f"benches/{folder}/{program}.{extension}"]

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

    embed = undisturbed(lambda: subprocess.run(EMBED, capture_output=True, text=True, check=True))
    embedded = dict(line.split(" ", 1) for line in embed.stdout.splitlines())

    result = {
        "date": time.strftime("%Y-%m-%d"),
        "system": f"{platform.system()} {platform.machine()}",
        "rounds": ROUNDS,
        "embedded": embedded,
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
        }
    print(json.dumps(result, indent=2))
    with open(PAGE, encoding="utf-8") as file:
        page = file.read()
    page = ROWS.sub(lambda _: table(result["languages"]), page)
    page = FIGURE.sub(lambda figure: f'{figure[1]}">{embedded[figure[1]]}', page)
    with open(PAGE, "w", encoding="utf-8") as file:
        file.write(page)


if __name__ == "__main__":
    main()
