def f
  n = 2000000
  s = []
  i = 0
  while i < n
    s << true
    i += 1
  end
  c = 0
  i = 2
  while i < n
    if s[i]
      c = c + 1
      j = i * i
      while j < n
        s[j] = false
        j += i
      end
    end
    i += 1
  end
  puts c
end
f
