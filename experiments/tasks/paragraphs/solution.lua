local function split(s, separator)
  local parts, position = {}, 1
  while true do
    local first, last = s:find(separator, position, true)
    if not first then
      table.insert(parts, s:sub(position))
      return parts
    end
    table.insert(parts, s:sub(position, first - 1))
    position = last + 1
  end
end

function paragraphs(text, width)
  local result = {}
  for _, paragraph in ipairs(split(text, "\n\n")) do
    local block = paragraph:match("^\n*(.-)\n*$")
    if block ~= "" then
      local indent = block:sub(1, 2) == "- " and "  " or ""
      local lines, line = {}, ""
      for word in block:gmatch("%S+") do
        if line == "" then
          line = word
        elseif #line + 1 + #word <= width then
          line = line .. " " .. word
        else
          table.insert(lines, line)
          line = indent .. word
        end
      end
      table.insert(lines, line)
      table.insert(result, table.concat(lines, "\n"))
    end
  end
  return table.concat(result, "\n\n")
end
