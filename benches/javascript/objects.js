class P {
  constructor(x, y) { this.x = x; this.y = y; }
  add(o) { return new P(this.x + o.x, this.y + o.y); }
}
function f() {
  let a = new P(0, 0); const d = new P(1, 2);
  for (let i = 0; i < 1000000; i++) a = a.add(d);
  console.log(a.x, a.y);
}
f();
