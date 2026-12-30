const REMOVED = Symbol("removed");

class Store {
  layers = [new Map()];

  get(path, layers = this.layers) {
    const layer = layers.findLast((layer) => layer.has(path));
    const value = layer?.get(path);
    return value === undefined || value === REMOVED ? null : value;
  }

  put(path, value) {
    this.layers.at(-1).set(path, value);
  }

  held() {
    const paths = new Set(this.layers.flatMap((layer) => [...layer.keys()]));
    return [...paths].filter((path) => this.get(path) !== null);
  }

  paths(start) {
    const under = (path) => path === start || path.startsWith(start + ".");
    return this.held().filter(under).sort();
  }

  remove(start) {
    for (const path of this.paths(start)) this.put(path, REMOVED);
  }

  copy(start, target) {
    for (const path of this.paths(start)) {
      this.put(target + path.slice(start.length), this.get(path));
    }
  }

  count(value) {
    return this.held().filter((path) => this.get(path) === value).length;
  }

  begin() {
    this.layers.push(new Map());
  }

  end() {
    if (this.layers.length === 1) throw new Error("no transaction");
    return this.layers.pop();
  }

  commit() {
    for (const [path, value] of this.end()) this.put(path, value);
  }

  changes() {
    if (this.layers.length === 1) throw new Error("no transaction");
    const result = [];
    for (const path of [...this.layers.at(-1).keys()].sort()) {
      const before = this.get(path, this.layers.slice(0, -1));
      const after = this.get(path);
      if (before !== after) result.push([path, before, after]);
    }
    return result;
  }
}

function run(text) {
  const store = new Store();
  const results = [];
  for (const line of text.split("\n")) {
    const [command, ...words] = line.split(" ");
    if (command === "set") {
      store.put(words[0], words.slice(1).join(" "));
    } else if (command === "get") {
      results.push(store.get(words[0]));
    } else if (command === "paths") {
      results.push(store.paths(words[0]));
    } else if (command === "count") {
      results.push(store.count(words.join(" ")));
    } else if (command === "changes") {
      results.push(store.changes());
    } else if (command === "remove") {
      store.remove(words[0]);
    } else if (command === "copy") {
      store.copy(words[0], words[1]);
    } else if (command === "begin") {
      store.begin();
    } else if (command === "commit") {
      store.commit();
    } else if (command === "rollback") {
      store.end();
    } else {
      throw new Error(`unknown command: ${command}`);
    }
  }
  return results;
}
