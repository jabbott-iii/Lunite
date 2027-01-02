# Python in Monty

Monty runs Python's syntax with a part of its standard library. It has no `yield`, no `del` (use `pop`), and no decorators on methods, such as `@property`.

A class holds only methods and lines such as `name = value`. It can inherit only from a class of the program, so raise a built-in exception such as `ValueError`, with one string at most. There is no `super()`, and nothing calls `__lt__`, `__len__`, or `__bool__`: sort with `key=`.

A method of a built-in value can be called, but not passed: write `key=lambda k: d[k]`, not `key=d.get` or `key=str.lower`. A generator expression gives a list, as do `zip`, `enumerate`, `reversed`, and `re.finditer`: write `next(iter(...), None)`. `object()`, `callable`, `vars`, and `input` don't exist.

The modules are `base64`, `bisect`, `collections` (`Counter`, `defaultdict`, `deque`, and `namedtuple`), `copy`, `csv`, `dataclasses`, `datetime`, `decimal`, `functools`, `hashlib`, `itertools`, `json`, `math`, `random`, `re`, `statistics`, `sys`, `time`, `typing`, and a few for files and text, but not `enum`, `heapq`, `io`, `operator`, or `string`. `re` has no `VERBOSE` and no function as a replacement, and after an empty match, it goes on one character further, so it can miss a match.
