def f():
    n = 2000000
    s = [None] * 0
    for i in range(n): s.append(True)
    c = 0
    for i in range(2, n):
        if s[i]:
            c = c + 1
            for j in range(i * i, n, i): s[j] = False
    print(c)
f()
