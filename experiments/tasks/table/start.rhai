fn join(parts, separator) {
    let text = "";
    for (part, i) in parts {
        if i > 0 { text += separator; }
        text += part;
    }
    text
}

fn read_rows(text) {
    text.split("\n").filter(|line| line != "").map(|line| line.split(","))
}

fn column_widths(rows) {
    let widths = [];
    for i in 0..rows[0].len() {
        widths.push(rows.reduce(|width, row| max(width, row[i].len()), 0));
    }
    widths
}

fn table(text) {
    let rows = read_rows(text);
    let widths = column_widths(rows);
    let lines = [];
    for row in rows {
        for i in 0..row.len() { row[i].pad(widths[i], " "); }
        let line = join(row, " | ");
        while line.ends_with(" ") { line.pop(); }
        lines.push(line);
    }
    let dashes = [];
    for width in widths {
        let dash = "";
        dash.pad(width, "-");
        dashes.push(dash);
    }
    lines.insert(1, join(dashes, "-+-"));
    join(lines, "\n")
}
