fn check(n) {
    if n % 3 == 0 { throw "no"; }
    n
}
let caught = 0;
for i in 0..600000 {
    try { check(i); } catch { caught += 1; }
}
print(caught);
