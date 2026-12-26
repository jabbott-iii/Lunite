local n = 2000000
local s = {}
for i = 0, n - 1 do s[i] = true end
local c = 0
for i = 2, n - 1 do
  if s[i] then c = c + 1 for j = i * i, n - 1, i do s[j] = false end end
end
print(c)
