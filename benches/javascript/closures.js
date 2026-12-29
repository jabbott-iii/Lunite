function counter(step) {
  let n = 0;
  return () => { n = n + step; return n; };
}
function f() {
  const one = counter(1), two = counter(2);
  let last = 0;
  for (let i = 0; i < 1500000; i++) last = one() + two();
  console.log(last);
}
f();
