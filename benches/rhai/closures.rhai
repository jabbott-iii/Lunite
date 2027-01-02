fn counter(step) {
    let n = 0;
    || { n += step; n }
}
let one = counter(1);
let two = counter(2);
let last = 0;
for i in 0..1500000 { last = one.call() + two.call(); }
print(last);
