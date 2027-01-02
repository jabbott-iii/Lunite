let paths = ["/", "/about", "/orders", "/orders/7", "/login"];
let size = #{};
let slow = 0;
for i in 0..150000 {
    let line = `10.0.0.${i % 250} GET ${paths[i % 5]} ${if i % 50 == 0 { 500 } else { 200 }} ${i % 9000} ${i % 700}ms`;
    let fields = line.split();
    let path = fields[2];
    if fields[3] == "200" { size[path] = (size[path] ?? 0) + parse_int(fields[4]); }
    fields[5].truncate(fields[5].len - 2);
    if parse_int(fields[5]) > 600 { slow += 1; }
}
print(`${size["/orders"]} ${size["/login"]} ${slow}`);
