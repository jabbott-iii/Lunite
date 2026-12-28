local function read_job(line)
  local name, minutes, priority, needs = line:match("^(%S+)%s+(%d+)%s*([+-]?%d*)%s*:(.*)$")
  local names = {}
  for need in needs:gmatch("%S+") do table.insert(names, need) end
  return {
    name = name, minutes = tonumber(minutes), priority = tonumber(priority) or 0, needs = names,
  }
end

local function read_jobs(text)
  local jobs = {}
  for line in text:gmatch("[^\n]+") do table.insert(jobs, read_job(line)) end
  return jobs
end

-- The jobs from `name` to `goal`, each followed by one that it needs, or nil.
local function path(needs, name, goal, seen)
  seen[name] = true
  for _, other in ipairs(needs[name]) do
    if other == goal then return {name, goal} end
    local rest = not seen[other] and path(needs, other, goal, seen)
    if rest then
      table.insert(rest, 1, name)
      return rest
    end
  end
end

local function check(jobs)
  local needs = {}
  for _, job in ipairs(jobs) do needs[job.name] = job.needs end
  for _, job in ipairs(jobs) do
    for _, name in ipairs(job.needs) do
      if not needs[name] then error(job.name .. " needs " .. name .. ", which is not a job") end
    end
  end
  for _, job in ipairs(jobs) do
    local circle = path(needs, job.name, job.name, {})
    if circle then error("circle: " .. table.concat(circle, " > ")) end
  end
end

local function is_ready(job, done)
  for _, name in ipairs(job.needs) do
    if not done[name] then return false end
  end
  return true
end

local function next_job(jobs, started, done)
  local best
  for _, job in ipairs(jobs) do
    local ready = not started[job.name] and is_ready(job, done)
    if ready and (not best or job.priority > best.priority) then best = job end
  end
  return best
end

function schedule(text, workers)
  local jobs, ends, plan, time = read_jobs(text), {}, {}, 0
  check(jobs)
  while #plan < #jobs do
    local done, running, soonest = {}, 0, math.huge
    for name, stop in pairs(ends) do
      if stop <= time then
        done[name] = true
      else
        running, soonest = running + 1, math.min(soonest, stop)
      end
    end
    local job = running < (workers or 1) and next_job(jobs, ends, done)
    if job then
      ends[job.name] = time + job.minutes
      table.insert(plan, {job.name, time, ends[job.name]})
    else
      time = soonest
    end
  end
  return plan
end
