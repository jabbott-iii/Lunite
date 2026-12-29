DAYS = 365.24
MASS = 4 * Math::PI * Math::PI
class Body
  attr_accessor :x, :y, :z, :vx, :vy, :vz, :m
  def initialize(x, y, z, vx, vy, vz, m)
    @x = x; @y = y; @z = z
    @vx = vx * DAYS; @vy = vy * DAYS; @vz = vz * DAYS
    @m = m * MASS
  end
end
bodies = [
  Body.new(0, 0, 0, 0, 0, 0, 1),
  Body.new(4.841431442464721, -1.1603200440274284, -0.10362204447112311, 0.001660076642744037, 0.007699011184197404, -0.0000690460016972063, 0.0009547919384243266),
  Body.new(8.34336671824458, 4.124798564124305, -0.4035234171143214, -0.002767425107268624, 0.004998528012349172, 0.00002304172975737639, 0.0002858859806661308),
  Body.new(12.894369562139131, -15.111151401698631, -0.22330757889265573, 0.002964601375647616, 0.0023784717395948095, -0.000029658956854023756, 0.00004366244043351563),
  Body.new(15.379697114850917, -25.919314609987964, 0.17925877295037118, 0.0026806777249038932, 0.001628241700382423, -0.00009515922545197159, 0.00005151389020466115),
]
px = py = pz = 0.0
bodies.each { |b| px, py, pz = px + b.vx * b.m, py + b.vy * b.m, pz + b.vz * b.m }
sun = bodies[0]
sun.vx, sun.vy, sun.vz = -px / MASS, -py / MASS, -pz / MASS

def step(bodies, dt)
  i = 0
  while i < bodies.size
    a = bodies[i]
    j = i + 1
    while j < bodies.size
      b = bodies[j]
      dx, dy, dz = a.x - b.x, a.y - b.y, a.z - b.z
      d2 = dx * dx + dy * dy + dz * dz
      pull = dt / (d2 * Math.sqrt(d2))
      a.vx, a.vy, a.vz = a.vx - dx * b.m * pull, a.vy - dy * b.m * pull, a.vz - dz * b.m * pull
      b.vx, b.vy, b.vz = b.vx + dx * a.m * pull, b.vy + dy * a.m * pull, b.vz + dz * a.m * pull
      j += 1
    end
    i += 1
  end
  bodies.each { |b| b.x, b.y, b.z = b.x + dt * b.vx, b.y + dt * b.vy, b.z + dt * b.vz }
end

30000.times { step(bodies, 0.01) }
puts format("%.9f %.9f %.9f", sun.x, sun.y, sun.z)
