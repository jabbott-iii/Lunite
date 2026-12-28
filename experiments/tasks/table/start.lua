local function split(s, separator)
  local parts = {}
  for part in (s .. separator):gmatch("([^" .. separator .. "]*)" .. separator) do
    table.insert(parts, part)
  end
  return parts
end

local function read_rows(text)
  local rows = {}
  for _, line in ipairs(split(text, "\n")) do
    if line ~= "" then table.insert(rows, split(line, ",")) end
  end
  return rows
end

local function column_widths(rows)
  local widths = {}
  for _, row in ipairs(rows) do
    for i, field in ipairs(row) do widths[i] = math.max(widths[i] or 0, #field) end
  end
  return widths
end

function make_table(text)
  local rows = read_rows(text)
  local widths = column_widths(rows)
  local lines, dashes = {}, {}
  for _, row in ipairs(rows) do
    local cells = {}
    for i, field in ipairs(row) do cells[i] = field .. (" "):rep(widths[i] - #field) end
    table.insert(lines, (table.concat(cells, " | "):match("^(.-)%s*$")))
  end
  for i, width in ipairs(widths) do dashes[i] = ("-"):rep(width) end
  table.insert(lines, 2, table.concat(dashes, "-+-"))
  return table.concat(lines, "\n")
end
