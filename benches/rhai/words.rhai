let t = #{};
for i in 0..500000 {
    let k = "k" + (i % 1000);
    t[k] = (t[k] ?? 0) + 1;
}
print(t["k7"]);
