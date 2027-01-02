const PI = 4.0 * atan(1.0);
let days = 365.24;
let mass = 4.0 * PI * PI;
fn body(x, y, z, vx, vy, vz, m, days, mass) {
    #{x: x, y: y, z: z, vx: vx * days, vy: vy * days, vz: vz * days, m: m * mass}
}
let bodies = [
    body(0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 1.0, days, mass),
    body(4.841431442464721, -1.1603200440274284, -0.10362204447112311, 0.001660076642744037, 0.007699011184197404, -0.0000690460016972063, 0.0009547919384243266, days, mass),
    body(8.34336671824458, 4.124798564124305, -0.4035234171143214, -0.002767425107268624, 0.004998528012349172, 0.00002304172975737639, 0.0002858859806661308, days, mass),
    body(12.894369562139131, -15.111151401698631, -0.22330757889265573, 0.002964601375647616, 0.0023784717395948095, -0.000029658956854023756, 0.00004366244043351563, days, mass),
    body(15.379697114850917, -25.919314609987964, 0.17925877295037118, 0.0026806777249038932, 0.001628241700382423, -0.00009515922545197159, 0.00005151389020466115, days, mass),
];
let px = 0.0;
let py = 0.0;
let pz = 0.0;
for b in bodies {
    px += b.vx * b.m;
    py += b.vy * b.m;
    pz += b.vz * b.m;
}
bodies[0].vx = -px / mass;
bodies[0].vy = -py / mass;
bodies[0].vz = -pz / mass;

fn step(dt) {
    let n = this.len;
    for i in 0..n {
        for j in i + 1..n {
            let dx = this[i].x - this[j].x;
            let dy = this[i].y - this[j].y;
            let dz = this[i].z - this[j].z;
            let d2 = dx * dx + dy * dy + dz * dz;
            let pull = dt / (d2 * sqrt(d2));
            let am = this[i].m * pull;
            let bm = this[j].m * pull;
            this[i].vx -= dx * bm;
            this[i].vy -= dy * bm;
            this[i].vz -= dz * bm;
            this[j].vx += dx * am;
            this[j].vy += dy * am;
            this[j].vz += dz * am;
        }
    }
    for i in 0..n {
        this[i].x += dt * this[i].vx;
        this[i].y += dt * this[i].vy;
        this[i].z += dt * this[i].vz;
    }
}

for i in 0..30000 { bodies.step(0.01); }
let sun = bodies[0];
print(`${round(sun.x * 1e9) / 1e9} ${round(sun.y * 1e9) / 1e9} ${round(sun.z * 1e9) / 1e9}`);
