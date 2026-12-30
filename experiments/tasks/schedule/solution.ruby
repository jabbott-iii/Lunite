Job = Struct.new(:name, :minutes, :priority, :needs)

def read_job(line)
  head, needs = line.split(":", 2)
  name, minutes, priority = head.split
  Job.new(name, minutes.to_i, priority.to_i, needs.split)
end

def read_jobs(text)
  text.split("\n").reject(&:empty?).map { |line| read_job(line) }
end

# The jobs from `name` to `goal`, each followed by one that it needs.
def path(needs, name, goal, seen)
  seen << name
  needs[name].each do |other|
    return [name, goal] if other == goal
    next if seen.include?(other)
    rest = path(needs, other, goal, seen)
    return [name, *rest] if rest
  end
  nil
end

def check(jobs)
  needs = jobs.to_h { |job| [job.name, job.needs] }
  jobs.each do |job|
    job.needs.each do |name|
      raise "#{job.name} needs #{name}, which is not a job" unless needs.key?(name)
    end
  end
  needs.each_key do |name|
    circle = path(needs, name, name, [])
    raise "circle: #{circle.join(" > ")}" if circle
  end
end

def schedule(text, workers = 1)
  jobs = read_jobs(text)
  check(jobs)
  ends = {}
  plan = []
  time = 0
  while plan.length < jobs.length
    done = ends.keys.select { |name| ends[name] <= time }
    ready = jobs.select { |job| !ends.key?(job.name) && (job.needs - done).empty? }
    if ready.any? && ends.length - done.length < workers
      job = ready.find { |job| job.priority == ready.map(&:priority).max }
      ends[job.name] = time + job.minutes
      plan << [job.name, time, ends[job.name]]
    else
      time = ends.values.select { |stop| stop > time }.min
    end
  end
  plan
end
