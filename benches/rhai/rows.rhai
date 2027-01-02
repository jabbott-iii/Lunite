fn eighths(n) {
    let cents = n * 25 / 2;
    if n % 2 == 1 && cents % 2 == 1 { cents += 1; }
    let rest = cents % 100;
    `${cents / 100}.${if rest < 10 { "0" } else { "" }}${rest}`
}
let names = ["Ada", "Grace", "Alan", "Edsger", "Barbara"];
let text = "";
for i in 0..200000 {
    if i > 0 { text += "\n"; }
    text += `${i},${names[i % 5]},${eighths(i)},${if i % 3 == 0 { "yes" } else { "no" }}`;
}
print(`${text.len} ${text.sub_string(-20).to_upper()}`);
