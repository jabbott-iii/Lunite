const fs = require("node:fs"), os = require("node:os"), path = require("node:path");
function f() {
  const folder = fs.mkdtempSync(path.join(os.tmpdir(), "files-"));
  const name = path.join(folder, "lines.txt");
  const rows = [];
  for (let i = 0; i < 400000; i++) rows.push(`${(i * 7) % 1000}\n`);
  fs.writeFileSync(name, rows.join(""));
  let sum = 0, lines = 0;
  for (const line of fs.readFileSync(name, "utf8").split("\n")) {
    if (line === "") continue;
    sum = sum + Number(line);
    lines = lines + 1;
  }
  fs.rmSync(folder, { recursive: true });
  console.log(lines, sum);
}
f();
