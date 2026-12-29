def f
  lines = ["t = []"]
  i = 0
  while i < 30000
    lines << "t[#{i}] = ->(a, b) { a * #{i} + b }"
    i += 1
  end
  lines << "t"
  t = eval(lines.join("\n"))
  puts t[29999].call(2, 3)
end
f
