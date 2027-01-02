fn Job(name, minutes, needs) {
    #{name: name, minutes: minutes, needs: needs}
}

// The words of a text, of which there can be none.
fn words_of(text) {
    text.split(" ").filter(|word| word != "")
}

fn read_job(line) {
    let parts = line.split(":");
    let head = words_of(parts[0]);
    Job(head[0], parse_int(head[1]), words_of(parts[1]))
}

fn read_jobs(text) {
    text.split("\n").filter(|line| line != "").map(read_job)
}

fn is_ready(job, done) {
    !(job.name in done) && job.needs.all(|name| name in done)
}

fn schedule(text) {
    let jobs = read_jobs(text);
    let done = [];
    let plan = [];
    let time = 0;
    while plan.len() < jobs.len() {
        let job = jobs.find(|job| is_ready(job, done));
        plan.push([job.name, time]);
        time += job.minutes;
        done.push(job.name);
    }
    plan
}
