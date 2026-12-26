# The six programs behind the dense syntax's token counts

ADR-0094 replaces the syntax with a dense one made of constructs that models know. It counts the
tokens of six small programs; a token is a piece of text that a model reads or writes as one unit.
This folder holds the programs for two tasks of the [roadmap](../../docs/roadmap.md): M17.1 checks
the grammar against them, and M17.2 runs them.

| Folder | What it holds |
| :- | :- |
| `today/` | Each program in the syntax that Lunite has now. All six run with `lunite run`. |
| `dense/` | The proposed syntax, with today's library and two functions that it doesn't have: `str`, for `tostring`, and the list method `enum` |
| `dense-library/` | The proposed syntax, with a library that does more in each call |
| `python/` | The same programs in Python 3 |

- The dense forms end in `.txt`, because a `.lit` file holds today's syntax and nothing parses the
  dense one yet.
- `lunite run` and Python print the same values in different ways. Lunite puts a tab between two
  values where Python puts a space, and it writes `nil` for `None` and `false` for `False`. In
  `order_summary`, Lunite's error message also starts with the script's name and line.
- No check of the project runs these files, so building and testing Lunite needs no Python.

## Mistakes found in the dense forms

The files are as they were when their tokens were counted. M17.1 corrects them with the grammar.

- Both copies of `path_search.txt` leave out the check that an index isn't negative. A negative
  index counts from the end of a list, so the search would cross from one edge of the grid to the
  other.
  The missing check makes their token counts slightly too low.
- `dense-library/cache.txt` needs a map that keeps the order in which its keys were added, and whose
  length is the number of its keys. Today's tables do neither.
- Both copies of `path_search.txt` assign to `cell`, the variable of the `for` loop around it, which
  Lunite refuses today.
- In `dense-library/cache.txt`, `get` ends with an assignment, so it returns no value unless the
  grammar makes an assignment a result.

## Where the counts are

The [decision log](../../docs/decisions.md) gives the counts under ADR-0094. The counts of the other
forms come from these files, with indentation added or taken out, with optional spaces taken out, or
with other marks in place of the keywords or the braces.
