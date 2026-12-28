local function minutes(time)
  return tonumber(time:sub(1, 2)) * 60 + tonumber(time:sub(4))
end

function free_slots(busy, start, stop, length)
  local times = table.move(busy, 1, #busy, 1, {})
  table.sort(times, function(a, b) return a[1] < b[1] end)
  table.insert(times, {stop, stop})
  local slots, free = {}, start
  for _, time in ipairs(times) do
    local from = time[1] < stop and time[1] or stop
    if minutes(from) - minutes(free) >= length then table.insert(slots, {free, from}) end
    if time[2] > free then free = time[2] end
  end
  return slots
end
