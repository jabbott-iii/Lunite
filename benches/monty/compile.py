def f():
    lines = ["t = []"]
    for i in range(30000):
        lines.append(f"t.append(lambda a, b: a * {i} + b)")
    scope = {}
    exec("\n".join(lines), scope)
    print(scope["t"][29999](2, 3))
f()
