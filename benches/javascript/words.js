function f() {
  const t = new Map();
  for (let i = 0; i < 500000; i++) {
    const k = "k" + String(i % 1000);
    t.set(k, (t.get(k) || 0) + 1);
  }
  console.log(t.get("k7"));
}
f();
