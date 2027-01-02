let records = [];
let seed = 42;
for i in 0..200000 {
    seed = seed * 16807 % 2147483647;
    records.push(#{key: seed, id: i});
}
records.sort_by(|a, b| a.key - b.key);
print(`${records[0].id} ${records[100000].id} ${records[-1].id}`);
