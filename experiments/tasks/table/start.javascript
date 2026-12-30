function read_rows(text) {
  return text.split("\n").filter((line) => line !== "").map((line) => line.split(","));
}

function column_widths(rows) {
  return rows[0].map((_, i) => Math.max(...rows.map((row) => row[i].length)));
}

function table(text) {
  const rows = read_rows(text);
  const widths = column_widths(rows);
  const lines = rows.map((row) => {
    const cells = row.map((field, i) => field.padEnd(widths[i]));
    return cells.join(" | ").trimEnd();
  });
  lines.splice(1, 0, widths.map((width) => "-".repeat(width)).join("-+-"));
  return lines.join("\n");
}
