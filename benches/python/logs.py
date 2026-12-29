import re
def f():
    paths = ["/", "/about", "/orders", "/orders/7", "/login"]
    fields = re.compile(r"^\S+ [A-Za-z]+ (\S+) (\d+) (\d+) (\d+)ms$")
    size, slow = {}, 0
    for i in range(150000):
        line = f"10.0.0.{i % 250} GET {paths[i % 5]} {500 if i % 50 == 0 else 200} {i % 9000} {i % 700}ms"
        path, status, bytes_, time = fields.match(line).groups()
        if status == "200": size[path] = size.get(path, 0) + int(bytes_)
        if int(time) > 600: slow = slow + 1
    print(size["/orders"], size["/login"], slow)
f()
