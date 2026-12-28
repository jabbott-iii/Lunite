Stock = {}
Stock.__index = Stock
setmetatable(Stock, {
  __call = function() return setmetatable({counts = {}, changes = {}}, Stock) end,
})

local function check(n)
  if n < 1 then error("bad amount: " .. n) end
end

function Stock:add(item, n)
  check(n)
  self.counts[item] = self:count(item) + n
  table.insert(self.changes, {item, n})
end

function Stock:take(item, n)
  check(n)
  local held = self:count(item)
  if held < n then error("only " .. held .. " of " .. item .. " left") end
  self.counts[item] = held - n
  table.insert(self.changes, {item, -n})
  return held - n
end

function Stock:count(item)
  return self.counts[item] or 0
end

function Stock:undo()
  local change = table.remove(self.changes)
  if not change then return false end
  local item, n = table.unpack(change)
  self.counts[item] = self.counts[item] - n
  return true
end

function Stock:report()
  local lines = {}
  for item, n in pairs(self.counts) do
    if n > 0 then table.insert(lines, item .. ": " .. n) end
  end
  table.sort(lines)
  return table.concat(lines, "\n")
end
