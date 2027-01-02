def check(n):
    if n % 3 == 0: raise ValueError("no")
    return n
def f():
    caught = 0
    for i in range(600000):
        try: check(i)
        except ValueError: caught = caught + 1
    print(caught)
f()
