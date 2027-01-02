let n = 2000000;
let s = [];
for i in 0..n { s.push(true); }
let c = 0;
for i in 2..n {
    if s[i] {
        c += 1;
        for j in range(i * i, n, i) { s[j] = false; }
    }
}
print(c);
