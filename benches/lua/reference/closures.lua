local function counter(step)
  local n = 0
  return function() n = n + step return n end
end
local one, two = counter(1), counter(2)
local last = 0
for i = 0, 1500000 - 1 do last = one() + two() end
print(last)
