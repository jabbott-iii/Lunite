fn build(depth) {
    if depth == 0 { return #{}; }
    #{left: build(depth - 1), right: build(depth - 1)}
}
fn count() {
    if this.left == () { return 1; }
    1 + this.left.count() + this.right.count()
}
let total = 0;
for i in 0..20 {
    let tree = build(14);
    total += tree.count();
}
print(total);
