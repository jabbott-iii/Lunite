fn Job(name, minutes, priority, needs) {
    #{name: name, minutes: minutes, priority: priority, needs: needs}
}

// The words of a text, of which there can be none.
fn words_of(text) {
    text.split(" ").filter(|word| word != "")
}

fn read_job(line) {
    let parts = line.split(":");
    let head = words_of(parts[0]);
    Job(head[0], parse_int(head[1]), parse_int(head.get(2) ?? "0"), words_of(parts[1]))
}

fn read_jobs(text) {
    text.split("\n").filter(|line| line != "").map(read_job)
}

// The jobs from `name` to `goal`, each followed by one that it needs, or `()`. `this` holds the
// names of the jobs that were seen.
fn path(needs, name, goal) {
    this.push(name);
    for other in needs[name] {
        if other == goal { return [name, goal]; }
        if !(other in this) {
            let rest = this.path(needs, other, goal);
            if rest != () { return [name] + rest; }
        }
    }
}

fn check(jobs) {
    let needs = #{};
    for job in jobs { needs[job.name] = job.needs; }
    for job in jobs {
        for name in job.needs {
            if !(name in needs) { throw `${job.name} needs ${name}, which is not a job`; }
        }
    }
    for job in jobs {
        let seen = [];
        let circle = seen.path(needs, job.name, job.name);
        if circle != () {
            let text = "circle: " + circle.shift();
            for name in circle { text += " > " + name; }
            throw text;
        }
    }
}

fn schedule(text) {
    schedule(text, 1)
}

fn schedule(text, workers) {
    let jobs = read_jobs(text);
    check(jobs);
    let ends = #{};
    let plan = [];
    let time = 0;
    while plan.len() < jobs.len() {
        let running = ends.values().filter(|end| end > time);
        let chosen = ();
        for job in jobs {
            let is_ready = !(job.name in ends)
                && job.needs.all(|name| name in ends && ends[name] <= time);
            if is_ready && (chosen == () || job.priority > chosen.priority) { chosen = job; }
        }
        if chosen != () && running.len() < workers {
            ends[chosen.name] = time + chosen.minutes;
            plan.push([chosen.name, time, ends[chosen.name]]);
        } else {
            running.sort();
            time = running[0];
        }
    }
    plan
}
