Write a {{type}} `Stock` that counts the items in a store room. `{{new}}` makes an empty one. It has these methods:

- `add(item, n)` adds `n` of `item`.
- `take(item, n)` removes `n` of `item`, and returns how many are left. When there are fewer than `n`, it changes nothing and raises an error with a text such as `only 2 of pen left`.
- `count(item)` returns how many of `item` there are, or 0.
- `undo()` reverses the last `add` or `take` that changed something and that no `undo` has reversed yet. It returns {{true}}, or {{false}} when there is nothing to reverse.
- `report()` returns a string with a line such as `pen: 3` for each item of which there is at least one, in alphabetical order. A line break stands between two lines, and none at the end. An empty stock gives an empty string.

`add` and `take` change nothing and raise an error with a text such as `bad amount: 0` when `n` is below 1.
