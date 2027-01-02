let text = "let t = [];\n";
for i in 0..30000 { text += `t.push(|a, b| a * ${i} + b);` + "\n"; }
let t = load(text + "t");
print(t[29999].call(2, 3));
