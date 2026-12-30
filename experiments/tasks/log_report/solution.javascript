const LINE = /^\d{4}-\d\d-\d\d \d\d:\d\d:\d\d ([A-Z]+) (.+)$/;

function log_report(text, top) {
  const levels = {}, messages = new Map();
  let invalid = 0;
  for (const line of text.split("\n")) {
    if (line === "") continue;
    const match = LINE.exec(line);
    if (match) {
      const [, level, message] = match;
      levels[level] = (levels[level] ?? 0) + 1;
      messages.set(message, (messages.get(message) ?? 0) + 1);
    } else {
      invalid += 1;
    }
  }
  const ranked = [...messages].sort((a, b) => b[1] - a[1] || (a[0] < b[0] ? -1 : 1));
  return { levels, top: ranked.slice(0, top), invalid };
}
