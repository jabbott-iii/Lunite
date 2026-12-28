local REMOVED = {}

Store = {}
Store.__index = Store
setmetatable(Store, {__call = function() return setmetatable({layers = {{}}}, Store) end})

function Store:get(path, count)
  for i = count or #self.layers, 1, -1 do
    local value = self.layers[i][path]
    if value == REMOVED then return nil end
    if value then return value end
  end
end

function Store:put(path, value)
  self.layers[#self.layers][path] = value
end

function Store:paths(start)
  local found, paths = {}, {}
  for _, layer in ipairs(self.layers) do
    for path in pairs(layer) do
      local inside = path == start or path:sub(1, #start + 1) == start .. "."
      if inside and not found[path] and self:get(path) then
        found[path] = true
        table.insert(paths, path)
      end
    end
  end
  table.sort(paths)
  return paths
end

function Store:remove(start)
  for _, path in ipairs(self:paths(start)) do self:put(path, REMOVED) end
end

function Store:copy(start, target)
  for _, path in ipairs(self:paths(start)) do
    self:put(target .. path:sub(#start + 1), self:get(path))
  end
end

function Store:count(value)
  local found, total = {}, 0
  for _, layer in ipairs(self.layers) do
    for path in pairs(layer) do
      if not found[path] and self:get(path) == value then
        found[path] = true
        total = total + 1
      end
    end
  end
  return total
end

function Store:begin()
  table.insert(self.layers, {})
end

function Store:finish()
  if #self.layers == 1 then error("no transaction") end
  return table.remove(self.layers)
end

function Store:commit()
  for path, value in pairs(self:finish()) do self:put(path, value) end
end

function Store:changes()
  if #self.layers == 1 then error("no transaction") end
  local paths, result = {}, {}
  for path in pairs(self.layers[#self.layers]) do table.insert(paths, path) end
  table.sort(paths)
  for _, path in ipairs(paths) do
    local before, after = self:get(path, #self.layers - 1), self:get(path)
    if before ~= after then table.insert(result, {path, before or false, after or false}) end
  end
  return result
end

function run(text)
  local store, results = Store(), {}
  for line in (text .. "\n"):gmatch("([^\n]*)\n") do
    local command, words = line:match("^(%S*) ?(.*)$")
    local first, rest = words:match("^(%S*) ?(.*)$")
    if command == "set" then
      store:put(first, rest)
    elseif command == "get" then
      table.insert(results, store:get(first) or false)
    elseif command == "paths" then
      table.insert(results, store:paths(first))
    elseif command == "count" then
      table.insert(results, store:count(words))
    elseif command == "changes" then
      table.insert(results, store:changes())
    elseif command == "remove" then
      store:remove(first)
    elseif command == "copy" then
      store:copy(first, rest)
    elseif command == "begin" then
      store:begin()
    elseif command == "commit" then
      store:commit()
    elseif command == "rollback" then
      store:finish()
    else
      error("unknown command: " .. command)
    end
  end
  return results
end
