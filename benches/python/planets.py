from math import pi, sqrt
days = 365.24
mass = 4 * pi * pi
class Body:
    def __init__(self, x, y, z, vx, vy, vz, m):
        self.x = x; self.y = y; self.z = z
        self.vx = vx * days; self.vy = vy * days; self.vz = vz * days
        self.m = m * mass
bodies = [
    Body(0, 0, 0, 0, 0, 0, 1),
    Body(4.841431442464721, -1.1603200440274284, -0.10362204447112311, 0.001660076642744037, 0.007699011184197404, -0.0000690460016972063, 0.0009547919384243266),
    Body(8.34336671824458, 4.124798564124305, -0.4035234171143214, -0.002767425107268624, 0.004998528012349172, 0.00002304172975737639, 0.0002858859806661308),
    Body(12.894369562139131, -15.111151401698631, -0.22330757889265573, 0.002964601375647616, 0.0023784717395948095, -0.000029658956854023756, 0.00004366244043351563),
    Body(15.379697114850917, -25.919314609987964, 0.17925877295037118, 0.0026806777249038932, 0.001628241700382423, -0.00009515922545197159, 0.00005151389020466115),
]
px = py = pz = 0.0
for b in bodies: px, py, pz = px + b.vx * b.m, py + b.vy * b.m, pz + b.vz * b.m
sun = bodies[0]
sun.vx, sun.vy, sun.vz = -px / mass, -py / mass, -pz / mass

def step(bodies, dt):
    for i in range(len(bodies)):
        a = bodies[i]
        for j in range(i + 1, len(bodies)):
            b = bodies[j]
            dx, dy, dz = a.x - b.x, a.y - b.y, a.z - b.z
            d2 = dx * dx + dy * dy + dz * dz
            pull = dt / (d2 * sqrt(d2))
            a.vx, a.vy, a.vz = a.vx - dx * b.m * pull, a.vy - dy * b.m * pull, a.vz - dz * b.m * pull
            b.vx, b.vy, b.vz = b.vx + dx * a.m * pull, b.vy + dy * a.m * pull, b.vz + dz * a.m * pull
    for b in bodies: b.x, b.y, b.z = b.x + dt * b.vx, b.y + dt * b.vy, b.z + dt * b.vz

for i in range(30000): step(bodies, 0.01)
print("%.9f %.9f %.9f" % (sun.x, sun.y, sun.z))
