const LEVELS = [
  {
    "<": (a, b) => Number(a < b),
    ">": (a, b) => Number(a > b),
    "==": (a, b) => Number(a === b),
  },
  { "+": (a, b) => a + b, "-": (a, b) => a - b },
  {
    "*": (a, b) => a * b,
    "/": (a, b) => Math.floor(a / b),
    "%": (a, b) => a - b * Math.floor(a / b),
  },
];

function run(source) {
  const lines = source.split("\n").map((line) => line.trim());
  const functions = new Map();
  const printed = [];
  const frames = [new Map()];

  function bad(line) {
    throw new Error(`syntax error in line ${line + 1}`);
  }

  function evaluate(text, line) {
    const tokens = text.match(/\d+|[a-z]+|==|\S/g) ?? [];

    function args() {
      const values = [];
      tokens.shift();
      if (tokens[0] === ")") {
        tokens.shift();
        return values;
      }
      while (true) {
        values.push(level(0));
        const token = tokens.shift();
        if (token === ")") return values;
        if (token !== ",") bad(line);
      }
    }

    function value() {
      const token = tokens.shift() ?? "";
      if (token === "-") return -value();
      if (token === "(") {
        const result = level(0);
        if (tokens.shift() !== ")") bad(line);
        return result;
      }
      if (/^\d/.test(token)) return Number(token);
      if (!/^[a-z]/.test(token)) bad(line);
      if (tokens[0] === "(") return call(token, args());
      for (const names of [frames.at(-1), frames[0]]) {
        if (names.has(token)) return names.get(token);
      }
      throw new Error(`unknown name: ${token}`);
    }

    function level(n) {
      if (n === LEVELS.length) return value();
      let left = level(n + 1);
      while (Object.hasOwn(LEVELS[n], tokens[0])) {
        const sign = tokens.shift();
        const right = level(n + 1);
        if ("/%".includes(sign) && right === 0) throw new Error("division by zero");
        left = LEVELS[n][sign](left, right);
      }
      return left;
    }

    const result = level(0);
    if (tokens.length > 0) bad(line);
    return result;
  }

  function call(name, values) {
    if (!functions.has(name)) throw new Error(`unknown function: ${name}`);
    const { parameters, start, stop } = functions.get(name);
    if (values.length !== parameters.length) {
      throw new Error(`${name} takes ${parameters.length} values, not ${values.length}`);
    }
    frames.push(new Map(parameters.map((parameter, i) => [parameter, values[i]])));
    const result = execute(start, stop);
    frames.pop();
    return result ?? 0;
  }

  function block_end(at) {
    let depth = 0;
    for (; at < lines.length; at++) {
      if (lines[at].startsWith("}")) {
        if (depth === 0) return at;
        depth -= 1;
      }
      if (lines[at].endsWith("{")) depth += 1;
    }
    throw new Error("missing }");
  }

  // Runs the lines before `stop`, and returns the value of a `return` among them, if any.
  function execute(at, stop) {
    for (; at < stop; at++) {
      const line = lines[at];
      let result, match;
      if ((match = /^(while|if)\b(.*)\{$/.exec(line))) {
        const [, word, condition] = match;
        let end = block_end(at + 1);
        if (word === "while") {
          while (result === undefined && evaluate(condition, at)) result = execute(at + 1, end);
        } else {
          const chosen = evaluate(condition, at);
          if (chosen) result = execute(at + 1, end);
          if (/^\}\s*else\s*\{$/.test(lines[end])) {
            const start = end + 1;
            end = block_end(start);
            if (!chosen) result = execute(start, end);
          }
        }
        if (lines[end] !== "}") bad(end);
        at = end;
      } else if ((match = /^def\s+([a-z]+)\s*\(([a-z,\s]*)\)\s*\{$/.exec(line))) {
        const [, name, names] = match;
        const parameters = names.match(/[a-z]+/g) ?? [];
        const stop = block_end(at + 1);
        functions.set(name, { parameters, start: at + 1, stop });
        at = stop;
      } else if ((match = /^print\b(.*)/.exec(line))) {
        printed.push(evaluate(match[1], at));
      } else if ((match = /^return\b(.*)/.exec(line))) {
        return evaluate(match[1], at);
      } else if ((match = /^([a-z]+)\s*=(?!=)(.*)/.exec(line))) {
        frames.at(-1).set(match[1], evaluate(match[2], at));
      } else if (line !== "") {
        bad(at);
      }
      if (result !== undefined) return result;
    }
  }

  execute(0, lines.length);
  return printed;
}
