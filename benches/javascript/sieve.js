function f() {
  const n = 2000000;
  const s = [];
  for (let i = 0; i < n; i++) s.push(true);
  let c = 0;
  for (let i = 2; i < n; i++) {
    if (s[i]) {
      c = c + 1;
      for (let j = i * i; j < n; j += i) s[j] = false;
    }
  }
  console.log(c);
}
f();
