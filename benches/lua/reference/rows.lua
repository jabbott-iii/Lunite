local names = {"Ada", "Grace", "Alan", "Edsger", "Barbara"}
local rows = {}
for i = 0, 200000 - 1 do
  rows[#rows + 1] = string.format("%d,%s,%.2f,%s", i, names[i % 5 + 1], i / 8, i % 3 == 0 and "yes" or "no")
end
local text = table.concat(rows, "\n")
print(#text, text:sub(-20):upper())
