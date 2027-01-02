def f():
    records, seed = [], 42
    for i in range(200000):
        seed = seed * 16807 % 2147483647
        records.append({"key": seed, "id": i})
    records.sort(key=lambda r: r["key"])
    print(records[0]["id"], records[100000]["id"], records[-1]["id"])
f()
