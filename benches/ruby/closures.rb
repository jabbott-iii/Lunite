def counter(step)
  n = 0
  -> { n = n + step }
end
def f
  one, two = counter(1), counter(2)
  last = 0
  i = 0
  while i < 1500000
    last = one.call + two.call
    i += 1
  end
  puts last
end
f
