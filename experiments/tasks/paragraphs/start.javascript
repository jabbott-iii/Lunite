function paragraphs(text, width) {
  const result = [];
  for (const paragraph of text.split("\n\n")) {
    const indent = paragraph.startsWith("-") ? "  " : "";
    const lines = [];
    let line = "";
    for (const word of paragraph.split(/\s+/).filter(Boolean)) {
      if (line === "") {
        line = word;
      } else if (line.length + word.length <= width) {
        line += " " + word;
      } else {
        lines.push(line);
        line = indent + word;
      }
    }
    lines.push(line);
    result.push(lines.join("\n"));
  }
  return result.join("\n\n");
}
