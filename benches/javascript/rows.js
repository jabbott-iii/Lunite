function f() {
  const names = ["Ada", "Grace", "Alan", "Edsger", "Barbara"];
  const rows = [];
  for (let i = 0; i < 200000; i++) {
    rows.push(`${i},${names[i % 5]},${(i / 8).toFixed(2)},${i % 3 === 0 ? "yes" : "no"}`);
  }
  const text = rows.join("\n");
  console.log(text.length, text.slice(-20).toUpperCase());
}
f();
