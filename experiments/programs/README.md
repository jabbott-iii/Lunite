# The six programs behind the dense syntax's token counts

ADR-0094 replaces the syntax with a dense one made of constructs that models know. It counts the
tokens of six small programs; a token is a piece of text that a model reads or writes as one unit.
This folder holds the programs for the [roadmap](../../docs/roadmap.md)'s M17.1, which checked the
grammar against them, and M17.2, whose [translator](../dense/README.md) runs them.

| Folder | What it holds |
| :- | :- |
| `today/` | Each program in the syntax that Lunite has now. All six run with `lunite run`. |
| `dense/` | The dense syntax, with today's library and two functions that it doesn't have: `str`, for `tostring`, and the list method `enum` |
| `dense-library/` | The dense syntax, with a library that does more in each call |
| `python/` | The same programs in Python 3 |

- The dense forms follow the grammar in [`docs/specs/dense.md`](../../docs/specs/dense.md), and call
  only functions that today's library has or that the document designs.
- They end in `.txt`, because a `.lit` file holds today's syntax and no crate parses the dense one
  yet.
- `lunite run` and Python print the same values in different ways. Lunite puts a tab between two
  values where Python puts a space, and it writes `nil` for `None` and `false` for `False`. In
  `order_summary`, Lunite's error message also starts with the script's name and line.
- The tests of [`experiments/dense/`](../dense/README.md) run the Lunite and the dense forms, and
  compare what they print. No check of the project runs the Python ones, so building and testing
  Lunite needs no Python.

## Mistakes corrected in the dense forms

ADR-0094 counted the dense forms before anything had parsed them. M17.1 found these mistakes and
corrected them on 2026-12-26:

- Both copies of `path_search.txt` left out the check that a position isn't negative. A negative
  position counts from the end of a list, so the search would have crossed from one edge of the grid
  to the other. They also stopped with an error below the last row.
- In `dense-library/cache.txt`, `get` ended with an assignment, which has no value, so it returned
  `nil`. It now ends with the value.
- `dense-library/order_summary.txt` used `try` without a `catch`, which the grammar refuses.
- `dense-library/json_encoder.txt` printed the keys in the order they were added. Its other versions
  sort them, so it now asks for sorted keys.
- `dense-library/word_count.txt` called `words`, which the design leaves out. It now finds the words
  with the pattern that `today/` uses.
- `dense/json_encoder.txt` looked for the type `"table"`, which the dense syntax calls `"map"`.

Two of the first findings became part of the design instead. A map keeps the order in which its keys
were added, and `#` gives its number of keys, as `dense-library/cache.txt` needs. A `for` loop's
variable can be assigned, as both copies of `path_search.txt` do.

On 2026-12-27, after the [test on AI models](../tasks/README.md), ADR-0106 kept the dense syntax and
made `sum`, `min`, and `max` functions in place of methods. So `dense-library/order_summary.txt` now
calls `sum(items, …)`, which takes one token more, and `dense-library/game_loop.txt` calls `max` in
place of `math.max`, which takes one fewer.

## The counts

These are the counts of the files as they are now, with OpenAI's `o200k_base` vocabulary. The
changes made both dense forms longer, by 16 and 38 tokens.

| Version | Tokens | With no optional spaces | In ADR-0094 |
| :- | -: | -: | -: |
| `today/` | 1,538 | | 1,538 |
| `dense/` | 1,085 | 949 | 1,069 |
| `dense-library/` | 847 | 737 | 809 |
| `python/` | 1,060 | | 1,060 |

M17.2 also wrote the programs of `dense-library/` in the two variants that change the grammar, in
`experiments/dense/tests/programs/`, where they still call `sum` as a method. Neither saves a token
on these six: indentation takes 855, and symbols take 851.

The [decision log](../../docs/decisions.md) gives the counts of other forms under ADR-0094. They
come from the files as they were then, with indentation added or taken out, with optional spaces
taken out, or with other marks in place of the keywords or the braces.
