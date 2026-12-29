def matrix(n, seed)
  Array.new(n) do
    Array.new(n) do
      seed = seed * 16807 % 2147483647
      seed % 100
    end
  end
end
def f
  n = 120
  a, b = matrix(n, 1), matrix(n, 2)
  trace = 0
  i = 0
  while i < n
    row = a[i]
    j = 0
    while j < n
      sum = 0
      k = 0
      while k < n
        sum = sum + row[k] * b[k][j]
        k += 1
      end
      trace = trace + sum if i == j
      j += 1
    end
    i += 1
  end
  puts trace
end
f
