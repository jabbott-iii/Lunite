# The test of the dense syntax on AI models

This folder holds the test of the [roadmap](../../docs/roadmap.md)'s M17.3. It asks whether an AI
model finishes a task for less in the dense syntax of [`dense.md`](../../docs/specs/dense.md) than
in Python. Seven models did eight tasks in both on December 27, 2026. They also did them in the
syntax that Lunite has today, in Lua 5.5, and in a Python without the parts that Lunite would lack.
Five of them did them in three variants of the dense syntax too.

- **Python beat the dense syntax, for every model.** A session of the eight tasks costs 1.45 to 2.60
  times as much in the dense syntax as in Python. The lowest price of a variant, for any model, is
  1.20 times Python's. No model did a single one of the eight tasks for less in any of these four
  forms.
- **Shorter programs hardly lowered the price.** The dense syntax makes this folder's solutions 32%
  shorter than today's syntax does. Yet a session in it costs 0.70 to 1.10 times as much as one in
  today's, with a median of 1.04. A model thinks longer before it writes a language that it has
  never seen, and the smaller models also need more tries.
- **Python without the parts that Lunite would lack comes closest.** It costs 0.87 to 1.29 times as
  much as Python, with a median of 1.09. When a model did all eight tasks in one conversation, it
  cost 0.94 to 1.24 times as much.

On the same day, the project's owner chose to go on with the dense syntax all the same. ADR-0106 in
the [decision log](../../docs/decisions.md) records the choice, and what else it could have been.

## What each model cost

This table gives the price of a session of all eight tasks, against the same session in Python. A
price of 1.50 is one and a half times Python's.

| Model | Python | Python subset | Lua 5.5 | Today's syntax | Dense | Compact | Indented | Symbols |
| :- | -: | -: | -: | -: | -: | -: | -: | -: |
| Claude Opus 5.6 | 1.00 | 1.06 | 1.30 | 1.49 | 1.65 | 1.67 | 1.74 | 1.78 |
| Claude Haiku 5.5 | 1.00 | 1.27 | 1.73 | 2.44 | 2.60 | 2.90 | 2.62 | 2.79 |
| GPT-6.2 Sol | 1.00 | 1.09 | 1.73 | 1.31 | 1.45 | 1.20 | 1.20 | 1.63 |
| GPT-6 Luna | 1.00 | 1.29 | 2.04 | 2.90 | 2.03 | 1.84 | 2.15 | 2.14 |
| Gemini 4 Hydrogen | 1.00 | 1.00 | 1.32 | 1.55 | 1.50 | 1.49 | 1.49 | 1.56 |
| Kimi K3.1 Pro | 1.00 | 1.15 | 1.90 | 2.10 | 2.19 | — | — | — |
| MAI Code 2 | 1.00 | 0.87 | 2.17 | 2.06 | 1.77 | — | — | — |
| Median | 1.00 | 1.09 | 1.73 | 2.06 | 1.77 | 1.67 | 1.74 | 1.78 |

Kimi and MAI Code 2 didn't do the three variants, so the last three medians are those of five
models. The median of those five in the dense syntax is 1.65. A session's price holds what its
failed tasks cost, so read it beside the next table.

That table gives the tokens for each finished task, and how many tasks were finished. A token is a
piece of text that a model reads or writes as one unit. The count holds what the model read for the
first time, with the form's page once for each task, and what it wrote, with its hidden reasoning.
A failed task adds its tokens to those of the finished ones.

| Model | Python | Python subset | Lua 5.5 | Today's syntax | Dense | Compact | Indented | Symbols |
| :- | -: | -: | -: | -: | -: | -: | -: | -: |
| Claude Opus 5.6 | 2,291 (16 of 16) | 2,493 (16 of 16) | 2,933 (16 of 16) | 5,094 (16 of 16) | 5,301 (16 of 16) | 5,691 (16 of 16) | 5,494 (16 of 16) | 5,681 (16 of 16) |
| Claude Haiku 5.5 | 6,983 (24 of 24) | 10,871 (24 of 24) | 16,274 (23 of 24) | 19,351 (24 of 24) | 22,921 (24 of 24) | 26,240 (24 of 24) | 25,579 (23 of 24) | 24,800 (24 of 24) |
| GPT-6.2 Sol | 1,380 (16 of 16) | 1,533 (16 of 16) | 2,537 (16 of 16) | 3,141 (16 of 16) | 3,445 (16 of 16) | 2,957 (16 of 16) | 3,032 (16 of 16) | 3,944 (16 of 16) |
| GPT-6 Luna | 2,716 (24 of 24) | 3,879 (22 of 24) | 6,451 (20 of 24) | 16,831 (13 of 24) | 9,675 (17 of 24) | 10,161 (15 of 24) | 14,430 (12 of 24) | 10,885 (16 of 24) |
| Gemini 4 Hydrogen | 9,608 (16 of 16) | 9,670 (16 of 16) | 12,792 (16 of 16) | 16,389 (16 of 16) | 15,755 (16 of 16) | 15,700 (16 of 16) | 15,746 (16 of 16) | 16,361 (16 of 16) |
| Kimi K3.1 Pro | 3,112 (16 of 16) | 3,568 (16 of 16) | 6,464 (16 of 16) | 8,198 (16 of 16) | 8,543 (16 of 16) | — | — | — |
| MAI Code 2 | 2,853 (16 of 16) | 2,458 (16 of 16) | 6,592 (16 of 16) | 7,208 (16 of 16) | 6,428 (16 of 16) | — | — | — |

[`results/tables.md`](results/tables.md) gives the rest: the prices with the page read once for each
task, how sure each price is, and the tokens that each model read, wrote, and only thought.

## Where the difference comes from

[`results/tables.md`](results/tables.md) splits each price into what a model read, what it showed,
and what it only thought.

- **Most of the difference is thought.** Hidden reasoning is more than half of it for five of the
  seven models. In the dense syntax, Opus spent less on what it showed than in Python, but it
  thought 2.5 times as long: 1,968 tokens for each task, against 788.
- **The smaller models also fail more.** Luna failed 73 of its 90 tries in the dense syntax, against
  16 of 40 in Python, and Haiku 13 of 37, against 1 of 25. The five larger models failed 17 of 97,
  against 4 of 84.
- **A better page wouldn't be enough.** If every first answer had passed, the dense syntax would
  still have cost 1.14 to 1.65 times as much as Python. That leaves out Gemini, whose requests can't
  be split by answer.
- **The models' own programs were hardly shorter.** This folder's dense solutions take 8% fewer
  tokens than its Python ones. The models' first answers, again without Gemini's, took from 10%
  fewer to 22% more.
- **Shorter programs can't save much.** What a model shows is 17% to 80% of a session's price in
  Python. Suppose that a model thought and failed no more in the dense syntax than in Python.
  Programs 8% shorter would then save 1% to 6% of the price.
- **The difference stays in other conditions.** At low effort, the dense syntax cost Opus 1.76,
  Haiku 2.77, and Sol 1.28 times as much as Python. In whole sessions, it cost Opus 1.52, Haiku
  2.09, Sol 1.54, and Luna 1.99 times as much. The page then stays in the conversation, and so do
  the answers to the earlier tasks.

## What went wrong in the dense forms

Luna and Haiku made 366 of the 396 failed tries in the four dense forms, so this table mostly shows
what those two write from habit:

| What went wrong | Failed tries |
| :- | -: |
| A type used like a class of Python, with `__init__` or a field that its first line doesn't name | 56 |
| A `{` meant as text in a string, where it starts a field | 49 |
| A function with too many parameters, as for `sort`, which takes one that gives a value's key | 28 |
| `max`, `min`, or `sum` called as a function, where they were methods of a list | 20 |
| `f"…"`, where every string can hold fields without the `f` | 17 |
| `re`, a module that isn't there | 12 |
| Another error | 107 |
| A wrong result, or no end within 5 s | 107 |

In 17 of their 192 first answers, the two wrote the whole program in Python. All 17 were for
`interpreter`, the longest task. Outside those, no first answer named an argument, or held `f"…"`,
`None`, or `import`.

## How the test worked

### The tasks

Each task has a hidden check, which runs the program and compares what it returns. A program passes
when it gives the value, or the error, that each entry of the task's `checks.json` asks for.

| Task | Kind | What it asks for | Checks | Tokens in Python |
| :- | :- | :- | -: | -: |
| `log_report` | Write | The counts of a log's levels, its most frequent messages, and its invalid lines | 7 | 162 |
| `free_slots` | Write | The times of a day at which a meeting fits | 9 | 104 |
| `stock` | Write | A type that counts items, with errors and `undo` | 10 | 261 |
| `interpreter` | Write | An interpreter for a small language with functions | 23 | 1,084 |
| `table` | Change | Quoted fields, numbers aligned to the right, and a row of sums, in a text table | 11 | 367 |
| `schedule` | Change | Several workers, priorities, and two errors, in a plan of jobs | 13 | 463 |
| `paragraphs` | Fix | A program that breaks paragraphs into lines, and gets some wrong | 13 | 135 |
| `store` | Fix | A store of values with nested transactions, which gives some wrong results | 14 | 576 |

The last column counts this folder's solution in tokens of `o200k_base`, a vocabulary that OpenAI
publishes. The models' own answers are longer, and `results/tables.md` gives their length.

### The forms

| Form | What the model writes | What it reads first | Tokens in this folder's solutions |
| :- | :- | :- | -: |
| Python | Python 3.12 with its standard library | One line | 3,152 |
| Python subset | Python 3.12 without what [`subset.py`](subset.py) refuses | [One paragraph](reference/subset.md) | 3,201 |
| Lua 5.5 | Lua 5.5 with its standard library | One line | 4,638 |
| Today's syntax | Lua's statements with Python's operators, and today's library | [`reference/today.md`](reference/today.md) | 4,295 |
| Dense | The syntax of `dense.md`, and its library | [`experiments/reference.md`](../reference.md) | 2,901 |
| Compact | The same, with no optional spaces and no indentation | [`reference/compact.md`](reference/compact.md) | 2,570 |
| Indented | The same, with indentation in place of braces | [`reference/indented.md`](reference/indented.md) | 2,970 |
| Symbols | The same, with symbols for its most common words | [`reference/symbols.md`](reference/symbols.md) | 2,893 |

- CPython 3.12.3 ran the programs in Python. `subset.py` refused, with an error that names it, each
  part that the subset lacks.
- PUC-Rio's Lua 5.5.1 ran those in Lua.
- A release build of `lunite` from commit `c382f2c` ran the others, once
  [`experiments/dense/`](../dense/README.md) had translated those in a dense form to today's syntax.
- The last column holds the sum over the eight tasks, in tokens of `o200k_base`. In the same
  vocabulary, the pages of the last five forms are about equally long: 1,444 to 1,600 tokens.
- Two tasks differ a little between the forms. `table` is a library in Lua and in today's Lunite, so
  the function has the name `make_table` there. A list in Lua can't hold `nil`, so `store` asks for
  `false` there.

### The models

| Model | Tool | Effort | Read | From a cache | Written | Added by the tool |
| :- | :- | :- | -: | -: | -: | -: |
| Claude Opus 5.6 | `claude` | medium | $4.00 | $0.20 | $20.00 | 633 |
| Claude Haiku 5.5 | `claude` | medium | $0.10 | $0.01 | $0.50 | 658 |
| GPT-6.2 Sol | `codex` | medium | $2.00 | $0.10 | $10.00 | 2,564 |
| GPT-6 Luna | `codex` | medium | $0.10 | $0.01 | $0.50 | 2,422 |
| Gemini 4 Hydrogen | `agy` | medium | $1.50 | $0.075 | $7.50 | 13,037 |
| Kimi K3.1 Pro | `copilot` | high | $2.00 | $0.20 | $10.00 | 2,107 |
| MAI Code 2 | `copilot` | medium | $0.50 | $0.025 | $2.50 | 3,421 |

- The prices are for a million tokens, from the pages of
  [Anthropic](https://platform.claude.com/docs/en/about-claude/pricing),
  [OpenAI](https://developers.openai.com/api/docs/pricing),
  [Google](https://ai.google.dev/gemini-api/docs/pricing), and, for the last two,
  [GitHub](https://docs.github.com/en/copilot/reference/copilot-billing/models-and-pricing), read on
  December 27, 2026. Those of MAI Code 2 double on May 17, 2027. The runs themselves went through
  subscriptions.
- The effort says how much a model thinks before it answers. Kimi has no medium one.
- The last column is the number of tokens that the tool puts before each message, such as its own
  instructions. The counts leave them out, because they have nothing to do with the language.

### A run

1. The model gets one message: the page of the form, the task, the program to change if there is
   one, and a request for the whole program in one code block. `tasks.py prompt` writes it.
2. `tasks.py check` runs the answer against the hidden checks, and stops at the first that fails.
3. When one fails, the model gets the code of that check, the value that it should give, and what it
   gave, or the error with the line of its program. It then answers again, at most five times in
   all.

Haiku and Luna did each task three times in each form, and the others twice. Three things differ
from that:

- **Whole sessions.** The Claude and GPT models also did all eight tasks in one conversation, in
  every form but the three variants. The page was in its first message only.
- **Low effort.** Opus, Haiku, and Sol did each task twice more in Python and in the dense syntax,
  told to think less.
- **Fewer forms.** Kimi and MAI Code 2 skipped the three variants of the dense syntax.

The models had no tools, so that nothing but the language differs between two runs. Gemini is the
exception, because its maker allows scripts to use its tool only as it is. It worked as an agent: it
wrote the program to a file, and ran the check itself, at most five times. A check of the program
that it was given, before any change, isn't counted as a try.

At the end, every saved program ran through the checks again, and each one passed or failed as it
had before. The first four errors of programs in Lua name a line without quoting it, because the
check didn't quote lines of Lua yet.

Since then, the translator also takes `max`, `min`, and `sum` as functions, which ADR-0106 made them.
With it, 10 of the programs that failed in the dense forms pass. This page and its tables count them
as the test did.

### The count

- **A token counts once at the full price,** when the model first reads it, and at the price of a
  cache in each later request of the conversation. What the cache did in a run is left out, because
  that depends on luck. So is what Anthropic and OpenAI charge for filling it.
- **Hidden reasoning counts as written,** as the makers charge it.
- **A session reads the page once.** The price of one is that of its eight tasks, less what reading
  the page seven more times would have cost beyond the price of a cache.
- **The range** in `results/tables.md` comes from 2,000 sessions of eight tasks, drawn at random
  from the eight with repeats. 95% of their prices lie in it. It shows how much a result depends on
  which tasks these are.

## What the test doesn't show

- **Every task is one file.** The longest answer in Python has 386 lines. In a large project, an
  agent reads more code than it writes, which favors a shorter syntax more than these tasks do.
- **No model had seen the dense syntax before.** One that is trained on it could think less and make
  fewer mistakes. The test says what today's models do.
- **CPython ran the subset.** Lunite would have to give the same results from every built-in
  function and method that a program uses, and today it has few of them.
- **Today's syntax ran with today's library,** which has no function to split a string, for example.
  With the library of `dense.md`, its programs would be shorter.
- **Each task ran only two or three times** for each model and form, and there are only eight. Every
  range in `results/tables.md` is at least 10% of its price wide, so a difference of 10% between two
  forms means little. The main result is larger: for every model, the whole range of the dense
  syntax and of each variant lies above Python's price.

## Run it again

The check needs Linux, Python 3.12, and, for the answers in Lua, PUC-Rio's Lua 5.5.

1. Build both programs, and check the solutions in this folder. Set `LUNITE_PUC_LUA` to the path of
   Lua 5.5 if `lua` on your `PATH` is another version. The last command prints
   `every solution and every example passes`.

   ```bash
   cargo build --release -p lunite-cli --locked
   ```

   ```bash
   cargo build --release --manifest-path experiments/dense/Cargo.toml --locked
   ```

   ```bash
   python3 experiments/tasks/tasks.py verify
   ```

2. Write a prompt, and give it to a model.

   ```bash
   python3 experiments/tasks/tasks.py prompt log_report dense > target/prompt.txt
   ```

3. Save the answer in a file, and check it. A failure prints the next message for the model.

   ```bash
   python3 experiments/tasks/tasks.py check log_report dense target/answer.txt
   ```

An answer is a program that a model wrote, and the check limits only its time and memory. Run it
where it can reach neither the network nor your files, as this test did.

`report.py` counts the tokens, prices, and mistakes of the saved runs, and writes the tables:

```bash
python3 experiments/tasks/report.py > experiments/tasks/results/tables.md
```

## The files

| Path | What it holds |
| :- | :- |
| `<task>/task.md` | The text of a task. `{{map}}` and such words become those of the form |
| `<task>/checks.json` | Its hidden checks |
| `<task>/start.*` | The program to change, in each form |
| `<task>/solution.*` | A program that passes, in each form |
| `reference/` | The page of each form but the dense one |
| `tasks.py` | Writes the prompts, and checks the answers |
| `subset.py` | Finds what the Python subset lacks in a program |
| `results/<model>.jsonl` | Every run, one on each line: its price in dollars, every program, why it failed, and the tokens of each request, as new, from a cache, written, and hidden |
| `results/models.json` | The names, prices, and added tokens of the models |
| `results/tables.md` | What `report.py` prints: every table |
| `report.py` | Counts the tokens, prices, and mistakes of the runs |
