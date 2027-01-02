const REMOVED = false;

fn Store() {
    #{layers: [#{}]}
}

fn join(parts, separator) {
    let text = "";
    for (part, i) in parts {
        if i > 0 { text += separator; }
        text += part;
    }
    text
}

fn read(path) {
    let layers = this.layers;
    layers.reverse();
    for layer in layers {
        if path in layer {
            return if layer[path] == global::REMOVED { () } else { layer[path] };
        }
    }
}

fn put(path, value) {
    this.layers[-1][path] = value;
}

fn paths(start) {
    let found = #{};
    for layer in this.layers {
        for path in layer.keys() {
            if path.starts_with(start) { found[path] = true; }
        }
    }
    found.keys()
}

fn remove_all(start) {
    for path in this.paths(start) { this.put(path, global::REMOVED); }
}

fn copy(start, target) {
    for path in this.paths(start) {
        this.put(target + path.sub_string(start.len()), this.read(path));
    }
}

fn count(value) {
    let total = 0;
    for layer in this.layers {
        for held in layer.values() {
            if held == value { total += 1; }
        }
    }
    total
}

fn begin() {
    this.layers.push(#{});
}

fn end() {
    if this.layers.len() == 1 { throw "no transaction"; }
    this.layers.pop()
}

fn commit() {
    let changed = this.end();
    for path in changed.keys() {
        if changed[path] == global::REMOVED {
            this.layers[-1].remove(path);
        } else {
            this.put(path, changed[path]);
        }
    }
}

fn changes() {
    if this.layers.len() == 1 { throw "no transaction"; }
    let result = [];
    for path in this.layers[-1].keys() {
        let before = this.layers[-2][path];
        let after = this.read(path);
        if before != after { result.push([path, before, after]); }
    }
    result
}

fn run(text) {
    let store = Store();
    let results = [];
    for line in text.split("\n") {
        let words = line.split(" ");
        let command = words.shift();
        switch command {
            "set" => store.put(words[0], join(words.extract(1), " ")),
            "get" => results.push(store.read(words[0])),
            "paths" => results.push(store.paths(words[0])),
            "count" => results.push(store.count(join(words, " "))),
            "changes" => results.push(store.changes()),
            "remove" => store.remove_all(words[0]),
            "copy" => store.copy(words[0], words[1]),
            "begin" => store.begin(),
            "commit" => store.commit(),
            "rollback" => store.end(),
            _ => throw `unknown command: ${command}`,
        }
    }
    results
}
