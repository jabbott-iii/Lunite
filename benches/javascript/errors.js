function check(n) {
  if (n % 3 === 0) throw new Error("no");
  return n;
}
function f() {
  let caught = 0;
  for (let i = 0; i < 600000; i++) {
    try { check(i); } catch { caught = caught + 1; }
  }
  console.log(caught);
}
f();
