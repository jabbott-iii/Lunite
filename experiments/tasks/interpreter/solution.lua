local LEVELS = {
  {
    ["<"] = function(a, b) return a < b and 1 or 0 end,
    [">"] = function(a, b) return a > b and 1 or 0 end,
    ["=="] = function(a, b) return a == b and 1 or 0 end,
  },
  {
    ["+"] = function(a, b) return a + b end,
    ["-"] = function(a, b) return a - b end,
  },
  {
    ["*"] = function(a, b) return a * b end,
    ["/"] = function(a, b) return a // b end,
    ["%"] = function(a, b) return a % b end,
  },
}

function run(source)
  local lines, functions, printed, frames = {}, {}, {}, {{}}
  for line in (source .. "\n"):gmatch("([^\n]*)\n") do
    table.insert(lines, (line:match("^%s*(.-)%s*$")))
  end

  local call, execute

  local function bad(line)
    error("syntax error in line " .. line)
  end

  local function evaluate(text, line)
    local tokens, at, position = {}, 1, 1
    while position <= #text do
      local token = text:match("^%d+", position) or text:match("^%l+", position)
        or text:match("^==", position) or text:sub(position, position)
      if token:match("%S") then table.insert(tokens, token) end
      position = position + #token
    end

    local level

    local function take()
      at = at + 1
      return tokens[at - 1] or ""
    end

    local function arguments()
      local values = {}
      take()
      if tokens[at] == ")" then
        take()
        return values
      end
      while true do
        table.insert(values, level(1))
        local token = take()
        if token == ")" then return values end
        if token ~= "," then bad(line) end
      end
    end

    local function value()
      local token = take()
      if token == "-" then return -value() end
      if token == "(" then
        local result = level(1)
        if take() ~= ")" then bad(line) end
        return result
      end
      if token:match("^%d") then return tonumber(token) end
      if not token:match("^%l") then bad(line) end
      if tokens[at] == "(" then return call(token, arguments()) end
      return frames[#frames][token] or frames[1][token] or error("unknown name: " .. token)
    end

    function level(n)
      if n > #LEVELS then return value() end
      local left = level(n + 1)
      while LEVELS[n][tokens[at]] do
        local sign = take()
        local right = level(n + 1)
        if (sign == "/" or sign == "%") and right == 0 then error("division by zero") end
        left = LEVELS[n][sign](left, right)
      end
      return left
    end

    local result = level(1)
    if at <= #tokens then bad(line) end
    return result
  end

  function call(name, values)
    local known = functions[name]
    if not known then error("unknown function: " .. name) end
    if #values ~= #known.parameters then
      error(name .. " takes " .. #known.parameters .. " values, not " .. #values)
    end
    local frame = {}
    for i, parameter in ipairs(known.parameters) do frame[parameter] = values[i] end
    table.insert(frames, frame)
    local result = execute(known.start, known.stop)
    table.remove(frames)
    return result or 0
  end

  local function block_end(at)
    local depth = 0
    while at <= #lines do
      if lines[at]:sub(1, 1) == "}" then
        if depth == 0 then return at end
        depth = depth - 1
      end
      if lines[at]:sub(-1) == "{" then depth = depth + 1 end
      at = at + 1
    end
    error("missing }")
  end

  -- Runs the lines before `stop`, and returns the value of a `return` among them, or nil.
  function execute(at, stop)
    while at < stop do
      local line, result = lines[at], nil
      local word, rest = line:match("^(%l+)%f[%W](.*)$")
      local block = line:match("^%l+%f[%W](.*){$")
      local name, parameters = line:match("^def%s+(%l+)%s*%(([%l,%s]*)%)%s*{$")
      local given = line:match("^%l+%s*=([^=].*)$")
      if block and (word == "while" or word == "if") then
        local last = block_end(at + 1)
        if word == "while" then
          while not result and evaluate(block, at) ~= 0 do result = execute(at + 1, last) end
        else
          local chosen = evaluate(block, at) ~= 0
          if chosen then result = execute(at + 1, last) end
          if lines[last]:match("^}%s*else%s*{$") then
            local start = last + 1
            last = block_end(start)
            if not chosen then result = execute(start, last) end
          end
        end
        if lines[last] ~= "}" then bad(last) end
        at = last
      elseif name then
        local last, names = block_end(at + 1), {}
        for parameter in parameters:gmatch("%l+") do table.insert(names, parameter) end
        functions[name] = {parameters = names, start = at + 1, stop = last}
        at = last
      elseif word == "print" then
        table.insert(printed, evaluate(rest, at))
      elseif word == "return" then
        return evaluate(rest, at)
      elseif given then
        frames[#frames][word] = evaluate(given, at)
      elseif line ~= "" then
        bad(at)
      end
      if result then return result end
      at = at + 1
    end
  end

  execute(1, #lines + 1)
  return printed
end
