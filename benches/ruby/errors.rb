def check(n)
  raise "no" if n % 3 == 0
  n
end
def f
  caught = 0
  i = 0
  while i < 600000
    begin
      check(i)
    rescue RuntimeError
      caught = caught + 1
    end
    i += 1
  end
  puts caught
end
f
