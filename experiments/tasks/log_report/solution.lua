function log_report(text, top)
  local levels, counts, messages, invalid = {}, {}, {}, 0
  for line in (text .. "\n"):gmatch("([^\n]*)\n") do
    local level, message = line:match("^%d%d%d%d%-%d%d%-%d%d %d%d:%d%d:%d%d (%u+) (.+)$")
    if level then
      levels[level] = (levels[level] or 0) + 1
      if not counts[message] then table.insert(messages, message) end
      counts[message] = (counts[message] or 0) + 1
    elseif line ~= "" then
      invalid = invalid + 1
    end
  end
  table.sort(messages, function(a, b)
    if counts[a] ~= counts[b] then return counts[a] > counts[b] end
    return a < b
  end)
  local ranked = {}
  for i = 1, math.min(top, #messages) do ranked[i] = {messages[i], counts[messages[i]]} end
  return {levels = levels, top = ranked, invalid = invalid}
end
