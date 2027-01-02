class P:
    def __init__(self, x, y): self.x = x; self.y = y
    def add(self, o): return P(self.x + o.x, self.y + o.y)
def f():
    a = P(0, 0); d = P(1, 2)
    for i in range(1000000): a = a.add(d)
    print(a.x, a.y)
f()
