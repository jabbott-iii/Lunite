local records, seed = {}, 42
for i = 0, 200000 - 1 do
  seed = seed * 16807 % 2147483647
  records[#records + 1] = {key = seed, id = i}
end
table.sort(records, function(a, b) return a.key < b.key end)
print(records[1].id, records[100001].id, records[#records].id)
