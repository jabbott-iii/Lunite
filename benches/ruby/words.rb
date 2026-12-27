def f
  t = {}
  i = 0
  while i < 500000
    k = "k" + (i % 1000).to_s
    t[k] = (t[k] || 0) + 1
    i += 1
  end
  puts t["k7"]
end
f
