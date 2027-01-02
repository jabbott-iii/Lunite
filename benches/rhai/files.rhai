let file = create_file("lines.txt");
for i in 0..400000 { file.write(i * 7 % 1000 + "\n"); }
file.close();
let sum = 0;
let lines = 0;
for line in read_lines("lines.txt") {
    sum += parse_int(line);
    lines += 1;
}
remove_file("lines.txt");
print(`${lines} ${sum}`);
