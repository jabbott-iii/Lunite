class P
  attr_reader :x, :y
  def initialize(x, y) = (@x = x; @y = y)
  def add(o) = P.new(@x + o.x, @y + o.y)
end
def f
  a = P.new(0, 0); d = P.new(1, 2)
  i = 0
  while i < 1000000
    a = a.add(d)
    i += 1
  end
  puts "#{a.x} #{a.y}"
end
f
