def f():
    names = ["Ada", "Grace", "Alan", "Edsger", "Barbara"]
    rows = []
    for i in range(200000):
        rows.append(f"{i},{names[i % 5]},{i / 8:.2f},{'yes' if i % 3 == 0 else 'no'}")
    text = "\n".join(rows)
    print(len(text), text[-20:].upper())
f()
