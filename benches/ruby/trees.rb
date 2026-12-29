class Tree
  attr_reader :left, :right
  def initialize(left, right) = (@left = left; @right = right)
end
def build(depth)
  return Tree.new(nil, nil) if depth == 0
  Tree.new(build(depth - 1), build(depth - 1))
end
def count(tree)
  return 1 if tree.left.nil?
  1 + count(tree.left) + count(tree.right)
end
def f
  total = 0
  20.times { total = total + count(build(14)) }
  puts total
end
f
