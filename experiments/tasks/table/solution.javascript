function read_fields(line) {
  const fields = `,${line}`.matchAll(/,(?:"((?:[^"]|"")*)"|([^,]*))/g);
  return Array.from(fields, ([, quoted, plain]) => quoted?.replaceAll('""', '"') ?? plain);
}

function read_rows(text) {
  return text.split("\n").filter((line) => line !== "").map(read_fields);
}

function column_widths(rows) {
  return rows[0].map((_, i) => Math.max(...rows.map((row) => row[i].length)));
}

function is_number(field) {
  return /^-?\d+(\.\d+)?$/.test(field);
}

function table(text, total) {
  const rows = read_rows(text);
  const [header, ...rest] = rows;
  const right = header.map((_, i) => rest.length > 0 && rest.every((row) => is_number(row[i])));
  if (total !== undefined) {
    const at = header.indexOf(total);
    const last = header.map(() => "");
    last[0] = "total";
    last[at] = rest.reduce((sum, row) => sum + Number(row[at]), 0).toFixed(2);
    rows.push(last);
  }
  const widths = column_widths(rows);
  const dashes = widths.map((width) => "-".repeat(width)).join("-+-");
  const lines = rows.map((row) => {
    const cells = row.map((field, i) => {
      return right[i] ? field.padStart(widths[i]) : field.padEnd(widths[i]);
    });
    return cells.join(" | ").trimEnd();
  });
  lines.splice(1, 0, dashes);
  if (total !== undefined) lines.splice(-1, 0, dashes);
  return lines.join("\n");
}
