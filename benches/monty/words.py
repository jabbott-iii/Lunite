def f():
    t = {}
    for i in range(500000):
        k = "k" + str(i % 1000)
        t[k] = t.get(k, 0) + 1
    print(t["k7"])
f()
