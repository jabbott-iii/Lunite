fn matrix(n, seed) {
    let rows = [];
    for i in 0..n {
        let row = [];
        for j in 0..n {
            seed = seed * 16807 % 2147483647;
            row.push(seed % 100);
        }
        rows.push(row);
    }
    rows
}
let n = 120;
let a = matrix(n, 1);
let b = matrix(n, 2);
let trace = 0;
for i in 0..n {
    let row = a[i];
    for j in 0..n {
        let sum = 0;
        for k in 0..n { sum += row[k] * b[k][j]; }
        if i == j { trace += sum; }
    }
}
print(trace);
