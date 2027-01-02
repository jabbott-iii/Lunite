fn minutes(time) {
    let parts = time.split(":");
    parse_int(parts[0]) * 60 + parse_int(parts[1])
}

fn free_slots(busy, start, stop, length) {
    // `busy` is a copy, so the caller's list stays as it is.
    busy.push([stop, stop]);
    busy.sort(|a, b| minutes(a[0]) - minutes(b[0]));
    let slots = [];
    let free = start;
    for time in busy {
        let begin = min(time[0], stop);
        if minutes(begin) - minutes(free) >= length { slots.push([free, begin]); }
        free = max(free, time[1]);
    }
    slots
}
