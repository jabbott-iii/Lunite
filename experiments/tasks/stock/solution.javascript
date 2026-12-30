class Stock {
  counts = new Map();
  changes = [];

  change(item, n) {
    this.counts.set(item, this.count(item) + n);
  }

  add(item, n) {
    if (n < 1) throw new Error(`bad amount: ${n}`);
    this.change(item, n);
    this.changes.push([item, n]);
  }

  take(item, n) {
    if (n < 1) throw new Error(`bad amount: ${n}`);
    if (this.count(item) < n) throw new Error(`only ${this.count(item)} of ${item} left`);
    this.change(item, -n);
    this.changes.push([item, -n]);
    return this.count(item);
  }

  count(item) {
    return this.counts.get(item) ?? 0;
  }

  undo() {
    if (this.changes.length === 0) return false;
    const [item, n] = this.changes.pop();
    this.change(item, -n);
    return true;
  }

  report() {
    const items = [...this.counts.keys()].filter((item) => this.count(item) > 0).sort();
    return items.map((item) => `${item}: ${this.count(item)}`).join("\n");
  }
}
