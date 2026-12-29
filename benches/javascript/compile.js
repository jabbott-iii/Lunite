function f() {
  const lines = ["const t = [];"];
  for (let i = 0; i < 30000; i++) {
    lines.push(`t[${i}] = (a, b) => a * ${i} + b;`);
  }
  lines.push("return t;");
  const t = new Function(lines.join("\n"))();
  console.log(t[29999](2, 3));
}
f();
