local function matrix(n, seed)
  local rows = {}
  for i = 1, n do
    local row = {}
    for j = 1, n do
      seed = seed * 16807 % 2147483647
      row[j] = seed % 100
    end
    rows[i] = row
  end
  return rows
end
local n = 120
local a, b = matrix(n, 1), matrix(n, 2)
local trace = 0
for i = 1, n do
  local row = a[i]
  for j = 1, n do
    local sum = 0
    for k = 1, n do sum = sum + row[k] * b[k][j] end
    if i == j then trace = trace + sum end
  end
end
print(trace)
