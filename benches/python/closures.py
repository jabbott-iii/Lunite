def counter(step):
    n = 0
    def add():
        nonlocal n
        n = n + step
        return n
    return add
def f():
    one, two = counter(1), counter(2)
    last = 0
    for i in range(1500000): last = one() + two()
    print(last)
f()
