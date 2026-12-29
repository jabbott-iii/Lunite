function matrix(n, seed) {
  const rows = [];
  for (let i = 0; i < n; i++) {
    const row = [];
    for (let j = 0; j < n; j++) {
      seed = (seed * 16807) % 2147483647;
      row.push(seed % 100);
    }
    rows.push(row);
  }
  return rows;
}
function f() {
  const n = 120;
  const a = matrix(n, 1), b = matrix(n, 2);
  let trace = 0;
  for (let i = 0; i < n; i++) {
    const row = a[i];
    for (let j = 0; j < n; j++) {
      let sum = 0;
      for (let k = 0; k < n; k++) sum = sum + row[k] * b[k][j];
      if (i === j) trace = trace + sum;
    }
  }
  console.log(trace);
}
f();
