local path = os.tmpname()
local file = assert(io.open(path, "w"))
for i = 0, 400000 - 1 do file:write(i * 7 % 1000, "\n") end
file:close()
local sum, lines = 0, 0
for line in io.lines(path) do
  sum = sum + tonumber(line)
  lines = lines + 1
end
os.remove(path)
print(lines, sum)
