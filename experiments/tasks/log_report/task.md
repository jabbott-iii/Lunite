Write a function `log_report(text, top)` that sums up a log.

A valid line of `text` has four parts, with one space between them: a date such as `2026-12-27`, a time such as `10:32:05`, a level made of one or more capital letters, and a message of at least one character. Any other line is invalid, except an empty one, which doesn't count at all.

Return a {{map}} with these keys:

- `"levels"`: a {{map}} from each level to the number of valid lines with it.
- `"top"`: the `top` most frequent messages, as a list of lists `[message, count]`. The most frequent comes first, and messages with the same count are in alphabetical order.
- `"invalid"`: the number of invalid lines.
