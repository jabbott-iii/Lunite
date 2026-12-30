LEVELS = [
  {
    "<" => ->(a, b) { a < b ? 1 : 0 },
    ">" => ->(a, b) { a > b ? 1 : 0 },
    "==" => ->(a, b) { a == b ? 1 : 0 },
  },
  { "+" => :+.to_proc, "-" => :-.to_proc },
  { "*" => :*.to_proc, "/" => :/.to_proc, "%" => :%.to_proc },
]

def run(source)
  lines = source.split("\n").map(&:strip)
  functions, printed, frames = {}, [], [{}]
  call = execute = nil

  bad = ->(line) { raise "syntax error in line #{line + 1}" }

  evaluate = lambda do |text, line|
    tokens = text.scan(/\d+|[a-z]+|==|\S/)
    level = nil

    arguments = lambda do
      values = []
      tokens.shift
      if tokens.first == ")"
        tokens.shift
        return values
      end
      loop do
        values << level.(0)
        token = tokens.shift
        return values if token == ")"
        bad.(line) if token != ","
      end
    end

    value = lambda do
      token = tokens.shift
      case token
      when "-"
        -value.()
      when "("
        result = level.(0)
        bad.(line) if tokens.shift != ")"
        result
      when /\A\d/
        token.to_i
      when /\A[a-z]/
        return call.(token, arguments.()) if tokens.first == "("
        names = [frames.last, frames.first].find { |names| names.key?(token) }
        raise "unknown name: #{token}" unless names
        names[token]
      else
        bad.(line)
      end
    end

    level = lambda do |n|
      return value.() if n == LEVELS.length
      left = level.(n + 1)
      while LEVELS[n].key?(tokens.first)
        sign = tokens.shift
        right = level.(n + 1)
        raise "division by zero" if "/%".include?(sign) && right == 0
        left = LEVELS[n][sign].(left, right)
      end
      left
    end

    result = level.(0)
    bad.(line) if tokens.any?
    result
  end

  call = lambda do |name, values|
    raise "unknown function: #{name}" unless functions.key?(name)
    parameters, start, stop = functions[name]
    if values.length != parameters.length
      raise "#{name} takes #{parameters.length} values, not #{values.length}"
    end
    frames << parameters.zip(values).to_h
    result = execute.(start, stop)
    frames.pop
    result || 0
  end

  block_end = lambda do |at|
    depth = 0
    while at < lines.length
      if lines[at].start_with?("}")
        return at if depth == 0
        depth -= 1
      end
      depth += 1 if lines[at].end_with?("{")
      at += 1
    end
    raise "missing }"
  end

  # Runs the lines before `stop`, and returns the value of a `return` among them, or nil.
  execute = lambda do |at, stop|
    while at < stop
      line = lines[at]
      result = nil
      case line
      when /\A(while|if)\b(.*)\{\z/
        word, condition = $1, $2
        last = block_end.(at + 1)
        if word == "while"
          result = execute.(at + 1, last) while result.nil? && evaluate.(condition, at) != 0
        else
          chosen = evaluate.(condition, at) != 0
          result = execute.(at + 1, last) if chosen
          if lines[last].match?(/\A\}\s*else\s*\{\z/)
            start = last + 1
            last = block_end.(start)
            result = execute.(start, last) unless chosen
          end
        end
        bad.(last) if lines[last] != "}"
        at = last
      when /\Adef\s+([a-z]+)\s*\(([a-z,\s]*)\)\s*\{\z/
        name, parameters = $1, $2
        last = block_end.(at + 1)
        functions[name] = [parameters.scan(/[a-z]+/), at + 1, last]
        at = last
      when /\Aprint\b(.*)/
        printed << evaluate.($1, at)
      when /\Areturn\b(.*)/
        return evaluate.($1, at)
      when /\A([a-z]+)\s*=(?!=)(.*)/
        name, text = $1, $2
        frames.last[name] = evaluate.(text, at)
      else
        bad.(at) if line != ""
      end
      return result if result
      at += 1
    end
  end

  execute.(0, lines.length)
  printed
end
