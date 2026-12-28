local function read_job(line)
  local name, minutes, needs = line:match("^(%S+) (%d+):(.*)$")
  local names = {}
  for need in needs:gmatch("%S+") do table.insert(names, need) end
  return {name = name, minutes = tonumber(minutes), needs = names}
end

local function read_jobs(text)
  local jobs = {}
  for line in text:gmatch("[^\n]+") do table.insert(jobs, read_job(line)) end
  return jobs
end

local function is_ready(job, done)
  for _, name in ipairs(job.needs) do
    if not done[name] then return false end
  end
  return true
end

local function next_job(jobs, done)
  for _, job in ipairs(jobs) do
    if not done[job.name] and is_ready(job, done) then return job end
  end
end

function schedule(text)
  local jobs, done, plan, time = read_jobs(text), {}, {}, 0
  while #plan < #jobs do
    local job = next_job(jobs, done)
    table.insert(plan, {job.name, time})
    time = time + job.minutes
    done[job.name] = true
  end
  return plan
end
