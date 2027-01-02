def matrix(n, seed):
    rows = []
    for i in range(n):
        row = []
        for j in range(n):
            seed = seed * 16807 % 2147483647
            row.append(seed % 100)
        rows.append(row)
    return rows
def f():
    n = 120
    a, b = matrix(n, 1), matrix(n, 2)
    trace = 0
    for i in range(n):
        row = a[i]
        for j in range(n):
            total = 0
            for k in range(n): total = total + row[k] * b[k][j]
            if i == j: trace = trace + total
    print(trace)
f()
