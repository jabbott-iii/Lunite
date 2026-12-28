This program plans jobs that depend on each other. Each line of its text gives a job's name, how many minutes it takes, at least 1, and after a colon, the jobs that must be done before it. `schedule("bake 30: mix\nmix 5:\nwash 10: mix")` returns the jobs in the order in which one worker does them, each with its start: `[["mix", 0], ["bake", 5], ["wash", 35]]`. When several jobs could go next, the first of them in the text does.

Change it in four ways:

1. `schedule` takes a second argument, `workers`, the number of workers, which is 1 when left out. Each worker does one job at a time. A job starts as soon as a worker is free and every job that it depends on is done, also in the minute in which the last of these ends. The result now holds a list `[name, start, end]` for each job, in the order in which the jobs start.
2. A line can give the job a priority, an integer after the minutes, as in `bake 30 2: mix`. Without one, it is 0. When several jobs could go next, the one with the highest priority does, and of those with the same priority, the first in the text.
3. A job that depends on one that isn't in the text raises an error with a text such as `bake needs mix, which is not a job`.
4. Jobs that depend on each other in a circle raise an error with a text such as `circle: bake > mix > bake`. It names the jobs of the circle, each followed by one that it depends on. It starts and ends with the one of them that comes first in the text.
