local function check(n)
  if n % 3 == 0 then error("no") end
  return n
end
local caught = 0
for i = 0, 600000 - 1 do
  if not pcall(check, i) then caught = caught + 1 end
end
print(caught)
