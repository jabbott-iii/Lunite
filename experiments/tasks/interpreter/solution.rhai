const LEVELS = #{"<": 1, ">": 1, "==": 1, "+": 2, "-": 2, "*": 3, "/": 3, "%": 3};

fn kind(c) {
    if '0' <= c && c <= '9' { "number" } else if 'a' <= c && c <= 'z' { "name" } else { c }
}

fn read_tokens(line) {
    let tokens = [];
    let last = ();
    for c in line {
        let now = kind(c);
        if now == last && (now != c || c == '=') {
            tokens[-1] += c;
        } else if c != ' ' {
            tokens.push(c.to_string());
        }
        last = now;
    }
    tokens
}

// A source is read into trees first, by functions whose `this` is the place in it.

fn bad() {
    throw `syntax error in line ${this.line}`;
}

fn peek() {
    this.tokens.get(this.at) ?? ""
}

fn take() {
    let token = this.peek();
    this.at += 1;
    token
}

fn expect(token) {
    if this.take() != token { this.bad(); }
}

fn read_arguments() {
    let trees = [];
    this.expect("(");
    if this.peek() == ")" {
        this.take();
        return trees;
    }
    loop {
        trees.push(this.read_level(1));
        let end = this.take();
        if end == ")" { return trees; }
        if end != "," { this.bad(); }
    }
}

fn read_value() {
    let token = this.take();
    if token == "-" { return ["-", 0, this.read_value()]; }
    if token == "(" {
        let tree = this.read_level(1);
        this.expect(")");
        return tree;
    }
    switch kind(token.get(0)) {
        "number" => parse_int(token),
        "name" => if this.peek() == "(" { ["call", token, this.read_arguments()] } else { token },
        _ => this.bad(),
    }
}

fn read_level(level) {
    let left = this.read_value();
    loop {
        let found = global::LEVELS[this.peek()] ?? 0;
        if found < level { return left; }
        left = [this.take(), left, this.read_level(found + 1)];
    }
}

fn read_block(is_inner) {
    if is_inner {
        this.expect("{");
        this.expect("");
    }
    let block = [];
    while this.line < this.lines.len() {
        this.tokens = read_tokens(this.lines[this.line]);
        this.at = 0;
        this.line += 1;
        let word = this.take();
        switch word {
            "" => (),
            "}" => return if is_inner { block } else { this.bad() },
            "print" | "return" => block.push([word, this.read_level(1)]),
            "while" => block.push([word, this.read_level(1), this.read_block(true)]),
            "if" => {
                let statement = [word, this.read_level(1), this.read_block(true), []];
                if this.peek() == "else" {
                    this.take();
                    statement[3] = this.read_block(true);
                }
                block.push(statement);
            }
            "def" => {
                let name = this.take();
                let names = this.read_arguments();
                if names.some(|name| type_of(name) != "string") { this.bad(); }
                block.push([word, name, names, this.read_block(true)]);
            }
            _ => {
                if kind(word[0]) != "name" { this.bad(); }
                this.expect("=");
                block.push(["=", word, this.read_level(1)]);
            }
        }
        this.expect("");
    }
    if is_inner { throw "missing }"; }
    block
}

fn call_of(name, trees) {
    let function = this.functions[name];
    if function == () { throw `unknown function: ${name}`; }
    let names = function.names;
    if trees.len() != names.len() {
        throw `${name} takes ${names.len()} values, not ${trees.len()}`;
    }
    let frame = #{};
    for (tree, i) in trees { frame[names[i]] = this.value_of(tree); }
    this.frames.push(frame);
    let result = this.execute(function.block);
    this.frames.pop();
    result ?? 0
}

fn value_of(tree) {
    if type_of(tree) == "i64" { return tree; }
    if type_of(tree) == "string" {
        let value = this.frames[-1][tree] ?? this.frames[0][tree];
        if value == () { throw `unknown name: ${tree}`; }
        return value;
    }
    if tree[0] == "call" { return this.call_of(tree[1], tree[2]); }
    let a = this.value_of(tree[1]);
    let b = this.value_of(tree[2]);
    if tree[0] in "/%" && b == 0 { throw "division by zero"; }
    switch tree[0] {
        "<" => if a < b { 1 } else { 0 },
        ">" => if a > b { 1 } else { 0 },
        "==" => if a == b { 1 } else { 0 },
        "+" => a + b,
        "-" => a - b,
        "*" => a * b,
        // Rhai rounds toward zero, and this language down.
        "%" => (a % b + b) % b,
        "/" => (a - (a % b + b) % b) / b,
    }
}

// Runs the statements of a block, and returns the value of a `return` among them, or `()`.
fn execute(block) {
    for statement in block {
        let result = ();
        switch statement[0] {
            "print" => this.printed.push(this.value_of(statement[1])),
            "return" => return this.value_of(statement[1]),
            "=" => this.frames[-1][statement[1]] = this.value_of(statement[2]),
            "def" => this.functions[statement[1]] = #{names: statement[2], block: statement[3]},
            "while" => while result == () && this.value_of(statement[1]) != 0 {
                result = this.execute(statement[2]);
            }
            "if" => {
                let chosen = if this.value_of(statement[1]) != 0 { 2 } else { 3 };
                result = this.execute(statement[chosen]);
            }
        }
        if result != () { return result; }
    }
}

fn run(source) {
    let reader = #{lines: source.split("\n"), line: 0};
    let block = reader.read_block(false);
    let machine = #{functions: #{}, frames: [#{}], printed: []};
    machine.execute(block);
    machine.printed
}
