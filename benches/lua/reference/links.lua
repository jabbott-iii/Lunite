-- A tree whose nodes know their parents. Each step builds one part of it again. The nodes of the
-- part that it replaces refer to each other, so only a loop collection can free them.
local function build(parent, depth)
  local node = {parent = parent, depth = depth}
  if depth > 0 then
    node.left, node.right = build(node, depth - 1), build(node, depth - 1)
  end
  return node
end
local root = build(nil, 11)
local climbed = 0
for step = 0, 4000 - 1 do
  local node = root
  for level = 0, 5 - 1 do node = step >> level & 1 == 0 and node.left or node.right end
  node.left = build(node, 5)
  node = node.left
  while node.depth > 0 do node = node.right end
  while node.parent ~= nil do node, climbed = node.parent, climbed + 1 end
end
print(climbed)
