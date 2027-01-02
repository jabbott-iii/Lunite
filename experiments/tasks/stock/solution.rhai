fn Stock() {
    #{counts: #{}, changes: []}
}

fn check_amount(n) {
    if n < 1 { throw `bad amount: ${n}`; }
}

fn change(item, n) {
    this.counts[item] = this.count(item) + n;
}

fn add(item, n) {
    check_amount(n);
    this.change(item, n);
    this.changes.push([item, n]);
}

fn take(item, n) {
    check_amount(n);
    if this.count(item) < n { throw `only ${this.count(item)} of ${item} left`; }
    this.change(item, -n);
    this.changes.push([item, -n]);
    this.count(item)
}

fn count(item) {
    this.counts[item] ?? 0
}

fn undo() {
    if this.changes.is_empty() { return false; }
    let last = this.changes.pop();
    this.change(last[0], -last[1]);
    true
}

fn report() {
    let text = "";
    for item in this.counts.keys() {
        if this.count(item) > 0 {
            if text != "" { text += "\n"; }
            text += `${item}: ${this.count(item)}`;
        }
    }
    text
}
