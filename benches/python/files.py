import os, tempfile
def f():
    handle, path = tempfile.mkstemp()
    with open(handle, "w") as file:
        for i in range(400000): file.write(f"{i * 7 % 1000}\n")
    total, lines = 0, 0
    with open(path) as file:
        for line in file:
            total = total + int(line)
            lines = lines + 1
    os.remove(path)
    print(lines, total)
f()
