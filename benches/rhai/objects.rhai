fn point(x, y) { #{x: x, y: y} }
fn add(o) { point(this.x + o.x, this.y + o.y) }
let a = point(0, 0);
let d = point(1, 2);
for i in 0..1000000 { a = a.add(d); }
print(`${a.x} ${a.y}`);
