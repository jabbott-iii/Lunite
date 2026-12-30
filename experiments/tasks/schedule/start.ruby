Job = Struct.new(:name, :minutes, :needs)

def read_job(line)
  head, needs = line.split(":", 2)
  name, minutes = head.split
  Job.new(name, minutes.to_i, needs.split)
end

def read_jobs(text)
  text.split("\n").reject(&:empty?).map { |line| read_job(line) }
end

def ready?(job, done)
  !done.include?(job.name) && job.needs.all? { |name| done.include?(name) }
end

def schedule(text)
  jobs = read_jobs(text)
  done = []
  plan = []
  time = 0
  while plan.length < jobs.length
    job = jobs.find { |job| ready?(job, done) }
    plan << [job.name, time]
    time += job.minutes
    done << job.name
  end
  plan
end
