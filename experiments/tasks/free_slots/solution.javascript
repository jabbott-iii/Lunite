function minutes(time) {
  const [hours, rest] = time.split(":").map(Number);
  return hours * 60 + rest;
}

function free_slots(busy, start, stop, length) {
  const slots = [];
  let free = start;
  for (let [begin, end] of [...busy].sort().concat([[stop, stop]])) {
    if (begin > stop) begin = stop;
    if (minutes(begin) - minutes(free) >= length) slots.push([free, begin]);
    if (end > free) free = end;
  }
  return slots;
}
