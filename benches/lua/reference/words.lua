local t = {}
for i = 0, 500000 - 1 do local k = "k" .. tostring(i % 1000) t[k] = (t[k] or 0) + 1 end
print(t["k7"])
