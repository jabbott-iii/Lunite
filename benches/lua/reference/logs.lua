local paths = {"/", "/about", "/orders", "/orders/7", "/login"}
local bytes, slow = {}, 0
for i = 0, 150000 - 1 do
  local line = string.format("10.0.0.%d GET %s %d %d %dms", i % 250, paths[i % 5 + 1], i % 50 == 0 and 500 or 200, i % 9000, i % 700)
  local path, status, size, time = line:match("^%S+ %a+ (%S+) (%d+) (%d+) (%d+)ms$")
  if status == "200" then bytes[path] = (bytes[path] or 0) + tonumber(size) end
  if tonumber(time) > 600 then slow = slow + 1 end
end
print(bytes["/orders"], bytes["/login"], slow)
