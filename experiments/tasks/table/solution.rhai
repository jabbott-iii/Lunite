fn join(parts, separator) {
    let text = "";
    for (part, i) in parts {
        if i > 0 { text += separator; }
        text += part;
    }
    text
}

fn read_fields(line) {
    let fields = [""];
    let quoted = false;
    let last = ();
    for c in line {
        if c == '"' {
            // The second of two double quotes stands for one.
            if last == '"' && !quoted { fields[-1] += c; }
            quoted = !quoted;
        } else if c == ',' && !quoted {
            fields.push("");
        } else {
            fields[-1] += c;
        }
        last = c;
    }
    fields
}

fn read_rows(text) {
    text.split("\n").filter(|line| line != "").map(read_fields)
}

fn column_widths(rows) {
    let widths = [];
    for i in 0..rows[0].len() {
        widths.push(rows.reduce(|width, row| max(width, row[i].len()), 0));
    }
    widths
}

fn is_digits(text) {
    text != "" && text.to_chars().all(|c| '0' <= c && c <= '9')
}

fn is_number(field) {
    if field.starts_with("-") { field = field.sub_string(1); }
    let parts = field.split(".");
    parts.len() <= 2 && parts.all(is_digits)
}

// A number with two decimals.
fn decimals(number) {
    let cents = (number * 100.0).round().to_int();
    let rest = (abs(cents) % 100).to_string();
    if rest.len() < 2 { rest = "0" + rest; }
    (if cents < 0 { "-" } else { "" }) + abs(cents) / 100 + "." + rest
}

fn repeat(text, n) {
    let result = "";
    result.pad(n, text);
    result
}

fn table(text) {
    table(text, ())
}

fn table(text, total) {
    let rows = read_rows(text);
    let body = rows.extract(1);
    let right = [];
    for i in 0..rows[0].len() {
        right.push(!body.is_empty() && body.all(|row| is_number(row[i])));
    }
    if total != () {
        let at = rows[0].index_of(total);
        let last = rows[0].map(|name| "");
        last[0] = "total";
        last[at] = decimals(body.reduce(|sum, row| sum + parse_float(row[at]), 0.0));
        rows.push(last);
    }
    let widths = column_widths(rows);
    let dashes = join(widths.map(|width| repeat("-", width)), "-+-");
    let lines = [];
    for row in rows {
        for i in 0..row.len() {
            let space = repeat(" ", widths[i] - row[i].len());
            row[i] = if right[i] { space + row[i] } else { row[i] + space };
        }
        let line = join(row, " | ");
        while line.ends_with(" ") { line.pop(); }
        lines.push(line);
    }
    lines.insert(1, dashes);
    if total != () { lines.insert(-1, dashes); }
    join(lines, "\n")
}
