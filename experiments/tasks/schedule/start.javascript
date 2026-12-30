function read_job(line) {
  const [head, needs] = line.split(":");
  const [name, minutes] = head.trim().split(/\s+/);
  return { name, minutes: Number(minutes), needs: needs.split(/\s+/).filter(Boolean) };
}

function read_jobs(text) {
  return text.split("\n").filter((line) => line !== "").map(read_job);
}

function is_ready(job, done) {
  return !done.has(job.name) && job.needs.every((name) => done.has(name));
}

function schedule(text) {
  const jobs = read_jobs(text);
  const done = new Set();
  const plan = [];
  let time = 0;
  while (plan.length < jobs.length) {
    const job = jobs.find((job) => is_ready(job, done));
    plan.push([job.name, time]);
    time += job.minutes;
    done.add(job.name);
  }
  return plan;
}
