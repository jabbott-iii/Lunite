local function read_fields(line)
  line = line .. ","
  local fields, at = {}, 1
  while at <= #line do
    local field
    if line:sub(at, at) == '"' then
      local parts, part = {}, nil
      repeat
        part, at = line:match('^"([^"]*)"()', at)
        table.insert(parts, part)
      until line:sub(at, at) ~= '"'
      field, at = table.concat(parts, '"'), at + 1
    else
      field, at = line:match("^([^,]*),()", at)
    end
    table.insert(fields, field)
  end
  return fields
end

local function read_rows(text)
  local rows = {}
  for line in text:gmatch("[^\n]+") do table.insert(rows, read_fields(line)) end
  return rows
end

local function column_widths(rows)
  local widths = {}
  for _, row in ipairs(rows) do
    for i, field in ipairs(row) do widths[i] = math.max(widths[i] or 0, #field) end
  end
  return widths
end

local function is_number(field)
  return field:match("^%-?%d+$") or field:match("^%-?%d+%.%d+$")
end

function make_table(text, total)
  local rows = read_rows(text)
  local right = {}
  for i in ipairs(rows[1]) do right[i] = #rows > 1 end
  for n = 2, #rows do
    for i, field in ipairs(rows[n]) do right[i] = right[i] and is_number(field) end
  end
  if total then
    local sum, last = 0, {"total"}
    for i, name in ipairs(rows[1]) do
      last[i] = last[i] or ""
      if name == total then
        for n = 2, #rows do sum = sum + tonumber(rows[n][i]) end
        last[i] = ("%.2f"):format(sum)
      end
    end
    table.insert(rows, last)
  end
  local widths = column_widths(rows)
  local lines, dashes = {}, {}
  for _, row in ipairs(rows) do
    local cells = {}
    for i, field in ipairs(row) do
      local space = (" "):rep(widths[i] - #field)
      cells[i] = right[i] and space .. field or field .. space
    end
    table.insert(lines, (table.concat(cells, " | "):match("^(.-)%s*$")))
  end
  for i, width in ipairs(widths) do dashes[i] = ("-"):rep(width) end
  local line = table.concat(dashes, "-+-")
  table.insert(lines, 2, line)
  if total then table.insert(lines, #lines, line) end
  return table.concat(lines, "\n")
end
