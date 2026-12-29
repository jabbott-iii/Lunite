local lines = {"local t = {}"}
for i = 0, 30000 - 1 do
  lines[#lines + 1] = "t[" .. i .. "] = function(a, b) return a * " .. i .. " + b end"
end
lines[#lines + 1] = "return t"
local t = load(table.concat(lines, "\n"))()
print(t[29999](2, 3))
