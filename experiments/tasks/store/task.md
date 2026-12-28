The program below keeps values under paths such as `user.name`, and has transactions, which can stand in each other. The paths under `user` are all those that start with `user.`. `run(text)` carries out the commands in `text`, one on each line, and returns a list with the results of the `get`, `paths`, `count`, and `changes` commands among them:

- `set path value` gives a path its value, which is the rest of the line.
- `get path` gives the value of a path, or {{nil}} when it has none.
- `remove path` removes the value of a path, and those of the paths under it.
- `copy path other` gives `other` the value of `path`, and does the same for each path under `path`, so `copy a b` gives `b.x` the value of `a.x`.
- `paths path` gives a list of the path itself and those under it that have a value, in alphabetical order.
- `count value` gives the number of paths that have this value.
- `begin` starts a transaction, inside the current one if there is one.
- `commit` ends the innermost transaction, and its changes become part of the one around it, if there is one.
- `rollback` ends the innermost transaction, and its changes are gone.
- `changes` gives a list `[path, before, after]` for each path whose value now differs from the one it had when the innermost transaction began, in alphabetical order. {{nil}} stands for no value.

`commit`, `rollback`, and `changes` raise an error with the text `no transaction` when there is none. Any other command raises one with a text such as `unknown command: delete`.

The program gets some texts wrong. Correct it.
