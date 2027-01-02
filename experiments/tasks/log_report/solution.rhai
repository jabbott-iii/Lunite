// Whether a text has a digit where the pattern has a `9`, and the pattern's own character elsewhere.
fn is_like(text, pattern) {
    if text.len() != pattern.len() { return false; }
    for (c, i) in pattern {
        let fits = if c == '9' { '0' <= text[i] && text[i] <= '9' } else { text[i] == c };
        if !fits { return false; }
    }
    true
}

fn is_level(text) {
    text != "" && text.to_chars().all(|c| 'A' <= c && c <= 'Z')
}

fn log_report(text, top) {
    let levels = #{};
    let messages = #{};
    let invalid = 0;
    for line in text.split("\n") {
        if line == "" { continue; }
        let parts = line.split(" ", 4);
        if parts.len() == 4 && is_like(parts[0], "9999-99-99") && is_like(parts[1], "99:99:99")
            && is_level(parts[2]) && parts[3] != "" {
            levels[parts[2]] = (levels[parts[2]] ?? 0) + 1;
            messages[parts[3]] = (messages[parts[3]] ?? 0) + 1;
        } else {
            invalid += 1;
        }
    }
    // The keys come in alphabetical order, which the sort keeps for messages with the same count.
    let ranked = messages.keys();
    ranked.sort(|a, b| messages[b] - messages[a]);
    let best = ranked.extract(0, top).map(|message| [message, messages[message]]);
    #{levels: levels, top: best, invalid: invalid}
}
