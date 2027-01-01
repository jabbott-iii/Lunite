# Questions about Lunite

What Lunite is, how it compares with Lua and Python, and what you can do with it now.

## What is Lunite?

Lunite is a small scripting language that runs inside Rust programs, made for AI coding agents to
write. It is a virtual machine written in safe Rust, with no third-party code. The program that
embeds it, called the host, decides what each script may reach and how much it may use. Lunite is
in development, before its first release.

## What is Lunite for?

It is for Rust programs that run code an AI agent writes. The program gives the agent's script a
few functions to call, sets limits on its memory and its work, and gets back a result or an error
that says what to fix. The language is judged by what an agent spends to finish a task: the tokens
to learn the language, write the code, and retry.

## How is Lunite different from Lua?

Lunite grew out of Lua 5.5, and keeps its statements, tables, metatables, coroutines, and most of
its libraries. But positions count from 0, a range stops before its end, and operators and truth
work as in Python. Assigning to a name makes a local variable, not a global one. Lists, tuples,
sets, and f-strings are built in. Most Lua scripts need changes to run, and [the
primer](../primer/) lists what differs.

## How is Lunite different from Python?

Lunite is made to be embedded in another program. An embedded script starts with no files and no
shell, and with limits on its memory and its work. Its operators, ranges, collections, and
f-strings follow Python, but `end` closes each block, and indentation means nothing. There is no
`class`, and no `import`: a script calls `require` instead. [The
primer](../primer/#if-you-know-python) shows each difference.

## How do I embed Lunite in a Rust program?

1. Add it with `cargo add lunite --git https://github.com/jabbott-iii/Lunite`. It needs Rust 1.100
   or later.
2. Make a state, the world that a script runs in, with `Lua::new(Options::default())`.
3. Run a script with `lua.load(source).exec()`, or get its result with `eval()`.

[The front page](../#examples) shows a program that runs web apps written in Lunite. The crates on
crates.io only reserve their names, so take Lunite from its repository.

## Can Lunite run code that I don't trust?

Not yet. An embedded script gets no files and no shell until its host grants them, and it has limits
on its memory, its instructions, and its source. But the limits don't cover all use of the stack
(the memory of calls in progress) yet, and the security review is still to come.

## How fast is Lunite?

It starts quickly, and then runs more slowly than Lua. An empty script takes about 1 ms, against
8.5 ms in Python and 18.2 ms in Node.js. Over 15 small programs, Lunite takes about 2.4 times as
long as Lua 5.5, and 1.3 times as long as Python 3.12. It is furthest behind Lua at compiling code,
at reading and writing files line by line, and at making objects. It is closest where built-in
functions do the work, such as sorting. These times come from a laptop with an Intel Core i7-11800H,
in January 2027. [The benchmarks](../#benchmarks) compare Lunite with six other languages, in a
graph for each measurement. A just-in-time (JIT) compiler is planned after the first release.

## Does Lunite code take fewer tokens than Python?

Not yet. Code that mostly computes is as short as in Python: [15 small programs](../#agents) take
2,042 tokens in Lunite and 2,050 in Python, counted with OpenAI's `o200k_base` vocabulary. But eight
tasks for agents take 4,295 tokens in Lunite and 3,152 in Python, whose library does more of the
work. In the denser syntax and library that will replace today's before the first release, those
tasks take 2,901.

Shorter code didn't make the tasks cheaper. In December 2026, seven AI models did them in the denser
syntax and in Python, and [each one cost less in
Python](https://github.com/jabbott-iii/Lunite/tree/main/experiments/tasks), which it knows. The
project's owner chose to go on with the denser syntax all the same. The test will run again on the
finished `lunite` command.

## How accurately do AI agents write Lunite?

Less accurately than the languages they know. In December 2026, seven AI models did [eight coding
tasks](https://github.com/jabbott-iii/Lunite/tree/main/experiments/tasks) in Lunite, which was new
to them, and in six other languages. Before each task in Lunite, they read one page about it. Their
first answer was right in 73% of the runs in Lunite, 76% in Lua 5.5, 89% in Python, and 94% in
JavaScript. A model that saw what was wrong could try again, up to five answers in all. That
finished 93% of the runs in Lunite, and 97% to 100% in the other languages.

It depends on the model. Claude Opus 5.6, Claude Haiku 5.5, GPT-6.2 Sol, and Gemini 4 Hydrogen were
right at once in 69 of 72 runs in Lunite, against 71 of 72 in Python. The other three were right in
21 of 56, against 41 of 56. [The graphs](../#accuracy) compare all seven languages.

## How does an AI agent learn Lunite?

From the `lunite` command, without a network. `lunite primer` prints the language on one page, and
`lunite explain P0026` says what the error with that code means and how to fix it. `lunite test`
runs each script directly in a project's `tests/` folder, and shows what a script printed only when
it failed. With `--format json`, `lunite run` and `lunite test` report each error as JSON. On this
site, [llms.txt](../llms.txt) lists the documents, and [llms-full.txt](../llms-full.txt) holds the
text of every page.

There is also [a skill](https://github.com/jabbott-iii/Lunite/tree/main/skills/lunite), a folder of
instructions that a coding agent reads when it works on Lunite. In Claude Code, run
`/plugin marketplace add jabbott-iii/Lunite`, then `/plugin install lunite@lunite`. For another
agent that reads Agent Skills, copy the folder to where that agent looks for skills.

## Does Lunite have a garbage collector?

Yes, and the program decides when it runs, not a timer. Lunite counts the references to each value,
and frees a value as soon as nothing refers to it. A second collector frees values that refer to
each other in a loop, at points that the script's own work decides. So with the same input and
seed, a script frees the same values at the same points.

## Which platforms does Lunite run on?

The `lunite` command runs on Linux, Windows, and macOS. The tests also run on Android, iOS, and the
web, where Lunite is compiled to WebAssembly. The web apps on [the front page](../#examples) run
that way, in your browser.

## Is Lunite ready to use?

To try it out, yes: run scripts, type at a prompt, or embed it in an experiment. For code that you
want to keep, scripts that you don't trust, or work where speed matters, not yet. [The front
page](../#status) lists what works and what isn't built.

## What does Lunite cost?

Nothing. It is open source under the MIT License, and [its source is on
GitHub](https://github.com/jabbott-iii/Lunite).
