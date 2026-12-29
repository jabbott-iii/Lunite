const DAYS = 365.24;
const MASS = 4 * Math.PI * Math.PI;
class Body {
  constructor(x, y, z, vx, vy, vz, m) {
    this.x = x; this.y = y; this.z = z;
    this.vx = vx * DAYS; this.vy = vy * DAYS; this.vz = vz * DAYS;
    this.m = m * MASS;
  }
}
const bodies = [
  new Body(0, 0, 0, 0, 0, 0, 1),
  new Body(4.841431442464721, -1.1603200440274284, -0.10362204447112311, 0.001660076642744037, 0.007699011184197404, -0.0000690460016972063, 0.0009547919384243266),
  new Body(8.34336671824458, 4.124798564124305, -0.4035234171143214, -0.002767425107268624, 0.004998528012349172, 0.00002304172975737639, 0.0002858859806661308),
  new Body(12.894369562139131, -15.111151401698631, -0.22330757889265573, 0.002964601375647616, 0.0023784717395948095, -0.000029658956854023756, 0.00004366244043351563),
  new Body(15.379697114850917, -25.919314609987964, 0.17925877295037118, 0.0026806777249038932, 0.001628241700382423, -0.00009515922545197159, 0.00005151389020466115),
];
let px = 0, py = 0, pz = 0;
for (const b of bodies) { px += b.vx * b.m; py += b.vy * b.m; pz += b.vz * b.m; }
const sun = bodies[0];
sun.vx = -px / MASS; sun.vy = -py / MASS; sun.vz = -pz / MASS;

function step(dt) {
  for (let i = 0; i < bodies.length; i++) {
    const a = bodies[i];
    for (let j = i + 1; j < bodies.length; j++) {
      const b = bodies[j];
      const dx = a.x - b.x, dy = a.y - b.y, dz = a.z - b.z;
      const d2 = dx * dx + dy * dy + dz * dz;
      const pull = dt / (d2 * Math.sqrt(d2));
      a.vx -= dx * b.m * pull; a.vy -= dy * b.m * pull; a.vz -= dz * b.m * pull;
      b.vx += dx * a.m * pull; b.vy += dy * a.m * pull; b.vz += dz * a.m * pull;
    }
  }
  for (const b of bodies) { b.x += dt * b.vx; b.y += dt * b.vy; b.z += dt * b.vz; }
}

for (let i = 0; i < 30000; i++) step(0.01);
console.log(sun.x.toFixed(9), sun.y.toFixed(9), sun.z.toFixed(9));
