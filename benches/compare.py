"""Time the programs in benches/ in Lunite and in other languages, for the site's charts.

Run it from the repository's root, after `cargo build --release -p lunite-cli --locked`, with
nothing else busy on the machine:

    python3 benches/compare.py > site/benchmarks.js

It needs Linux, GNU time at /usr/bin/time, and python3, ruby, perl, and node on the PATH. It takes
PUC-Rio Lua 5.5.1 from LUNITE_PUC_LUA, and LuaJIT from LUNITE_LUAJIT, or as `lua` and `luajit` on
the PATH.

Each time is that of a whole process, its start included. The languages take turns, so that a busy
or hot machine slows them all alike, and each figure is the median of the rounds. `cargo xtask
bench` (M5.1) will check Lunite against its budgets; this script only compares languages.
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
PROGRAMS = ["loop", "fib", "sieve", "words", "objects"]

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


# The version in what a language prints, or the commit.
VERSION = re.compile(r"\d+\.\d+[.\d]*|^[0-9a-f]{7,}$", re.MULTILINE)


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


def main():
    versions = {}
    for name, (_, _, _, version) in LANGUAGES.items():
        said = subprocess.run(version, capture_output=True, text=True, check=True)
        versions[name] = VERSION.search(said.stdout or said.stderr)[0]

    commands, answers = {}, {}
    for name, (command, folder, extension, _) in LANGUAGES.items():
        for program in PROGRAMS:
            commands[name, program] = [*command, f"benches/{folder}/{program}.{extension}"]

    times = {key: [] for key in commands}
    for _ in range(ROUNDS):
        for (name, program), command in commands.items():
            taken, answer = run(command)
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
            for name, command in empty.items():
                starts[name].append(run(command)[0])
        idle = {name: peak_kib(command) for name, command in empty.items()}

    result = {
        "date": time.strftime("%Y-%m-%d"),
        "system": f"{platform.system()} {platform.machine()}",
        "rounds": ROUNDS,
        "load": [round(load, 2) for load in os.getloadavg()],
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
    print("// benches/compare.py writes this file.")
    print(f"const BENCHMARKS = {json.dumps(result, indent=2)};")


if __name__ == "__main__":
    main()
