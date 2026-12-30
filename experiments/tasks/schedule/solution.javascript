function read_job(line) {
  const [head, needs] = line.split(":");
  const [name, minutes, priority = 0] = head.trim().split(/\s+/);
  return {
    name,
    minutes: Number(minutes),
    priority: Number(priority),
    needs: needs.split(/\s+/).filter(Boolean),
  };
}

function read_jobs(text) {
  return text.split("\n").filter((line) => line !== "").map(read_job);
}

// The jobs from `name` to `goal`, each followed by one that it needs.
function path(needs, name, goal, seen) {
  seen.add(name);
  for (const other of needs.get(name)) {
    if (other === goal) return [name, goal];
    const rest = !seen.has(other) && path(needs, other, goal, seen);
    if (rest) return [name, ...rest];
  }
  return null;
}

function check(jobs) {
  const needs = new Map(jobs.map((job) => [job.name, job.needs]));
  for (const job of jobs) {
    for (const name of job.needs) {
      if (!needs.has(name)) throw new Error(`${job.name} needs ${name}, which is not a job`);
    }
  }
  for (const { name } of jobs) {
    const circle = path(needs, name, name, new Set());
    if (circle) throw new Error(`circle: ${circle.join(" > ")}`);
  }
}

function schedule(text, workers = 1) {
  const jobs = read_jobs(text);
  check(jobs);
  const ends = new Map();
  const plan = [];
  let time = 0;
  while (plan.length < jobs.length) {
    const running = [...ends.values()].filter((end) => end > time);
    const ready = jobs.filter((job) => {
      return !ends.has(job.name) && job.needs.every((name) => ends.get(name) <= time);
    });
    if (ready.length > 0 && running.length < workers) {
      const highest = Math.max(...ready.map((job) => job.priority));
      const { name, minutes } = ready.find((job) => job.priority === highest);
      ends.set(name, time + minutes);
      plan.push([name, time, time + minutes]);
    } else {
      time = Math.min(...running);
    }
  }
  return plan;
}
