function f() {
  const records = [];
  let seed = 42;
  for (let i = 0; i < 200000; i++) {
    seed = (seed * 16807) % 2147483647;
    records.push({ key: seed, id: i });
  }
  records.sort((a, b) => a.key - b.key);
  console.log(records[0].id, records[100000].id, records.at(-1).id);
}
f();
