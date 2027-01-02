fn join(parts, separator) {
    let text = "";
    for (part, i) in parts {
        if i > 0 { text += separator; }
        text += part;
    }
    text
}

fn paragraphs(text, width) {
    let result = [];
    for paragraph in text.split("\n\n") {
        if paragraph.starts_with("\n") { paragraph = paragraph.sub_string(1); }
        if paragraph == "" { continue; }
        let indent = if paragraph.starts_with("- ") { "  " } else { "" };
        let lines = [];
        let line = "";
        for word in paragraph.split() {
            if line == "" {
                line = word;
            } else if line.len() + 1 + word.len() <= width {
                line += " " + word;
            } else {
                lines.push(line);
                line = indent + word;
            }
        }
        lines.push(line);
        result.push(join(lines, "\n"));
    }
    join(result, "\n\n")
}
