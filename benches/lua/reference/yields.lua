-- Numbers that pass through two coroutines, and a new coroutine for each of many short jobs.
local function numbers(n)
  return coroutine.wrap(function() for i = 0, n - 1 do coroutine.yield(i) end end)
end
local function squares(source)
  return coroutine.wrap(function() for i in source do coroutine.yield(i * i) end end)
end
local sum = 0
for square in squares(numbers(300000)) do sum = (sum + square) % 1000003 end
for job = 0, 50000 - 1 do
  for part in numbers(3) do sum = (sum + job * part) % 1000003 end
end
print(sum)
