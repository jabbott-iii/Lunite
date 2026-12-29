class Tree:
    __slots__ = ("left", "right")
    def __init__(self, left, right): self.left = left; self.right = right
def build(depth):
    if depth == 0: return Tree(None, None)
    return Tree(build(depth - 1), build(depth - 1))
def count(tree):
    if tree.left is None: return 1
    return 1 + count(tree.left) + count(tree.right)
def f():
    total = 0
    for i in range(20): total = total + count(build(14))
    print(total)
f()
