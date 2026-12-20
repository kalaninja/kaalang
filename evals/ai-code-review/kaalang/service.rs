const TICKS: usize = 12;

#[kaalang::kaa("A request from one of two lanes, pending until it completes, expires or fails a third time.")]
#[derive(Clone, Copy)]
pub struct Job {
    #[kaa::value("The lane that submitted it. The lower lane wins a tie.")]
    lane: usize,
    #[kaa::value("The tick it was submitted. Its latency counts from here.")]
    born: usize,
    #[kaa::value("The tick it expires: its birth plus its lane's lifetime.")]
    deadline: usize,
    #[kaa::value("The first tick it may be attempted.")]
    ready: usize,
    #[kaa::value("How many attempts at it have failed.")]
    failures: usize,
}

#[kaalang::kaa("The worker's state between ticks.")]
#[derive(Default)]
pub struct Worker {
    #[kaa::value("The pending jobs.")]
    queue: Vec<Job>,
    #[kaa::value("The first tick after a pause at which attempts resume.")]
    resume: usize,
    #[kaa::value("Consecutive failed attempts since the last success or pause.")]
    streak: usize,
    #[kaa::value("The total latency of the completed jobs: each one's age plus one.")]
    latency: usize,
    #[kaa::value("How many jobs completed.")]
    completed: usize,
}

#[kaalang::kaa]
pub fn service(signals: &str) -> usize {
    #[kaa::action("Start with no pending jobs, no pause and no failure streak.")]
    let mut worker = Worker::default();
    #[kaa::cycle("Replay the signals one character per tick, starting the string again when it runs out, for exactly `TICKS` ticks. An empty string runs none.")]
    |signals| for tick in signals.bytes().cycle().take(TICKS).enumerate() {
        #[kaa::action("Take the tick's number and its signal.")]
        let (now, signal) = |tick| tick;
        #[kaa::action("Remove every job whose lifetime has run out. This happens at the start of every tick, even while attempts are paused.")]
        |now, &mut worker| worker.queue.retain(|job| job.deadline > now);
        #[kaa::cycle("Accept new jobs from lane 0, then lane 1.")]
        || for schedule in [(0, 3, 9), (1, 4, 8)] {
            #[kaa::action("Take the lane, its submission period and its jobs' lifetime: 9 ticks in lane 0, 8 in lane 1.")]
            let (lane, period, lifetime) = |schedule| schedule;
            #[kaa::question("Does the lane submit a job this tick? Lane 0 submits every third tick from tick 0, lane 1 every fourth tick from tick 1.")]
            #[kaa::yes("YES")]
            #[kaa::no("NO")]
            let (arrival, _checked) = |now, lane, period| now % period == lane;
            #[kaa::question("Are fewer than four jobs pending?")]
            #[kaa::yes("YES")]
            #[kaa::no("NO: drop the arrival")]
            let (admitted, _checked) = |arrival, &worker| worker.queue.len() < 4;
            #[kaa::action("Queue the new job, ready at once and without failures.")]
            let _checked = |admitted, now, lane, lifetime, &mut worker| {
                let deadline = now + lifetime;
                let job = Job { lane, born: now, deadline, ready: now, failures: 0 };
                worker.queue.push(job);
            };
        };
        #[kaa::question("Are attempts paused?")]
        #[kaa::no("NO")]
        #[kaa::yes("YES")]
        let (running, _ticked) = |now, &worker| now < worker.resume;
        #[kaa::choice("Is a job ready to attempt?")]
        #[kaa::case("The ready job with the earliest expiry, then the fewest failures, the earliest birth and the lowest lane.")]
        #[kaa::case("No job is ready.")]
        let (index, _ticked) = |running, now, &worker| match worker
            .queue
            .iter()
            .enumerate()
            .filter(|(_, job)| job.ready <= now)
            .min_by_key(|(_, job)| (job.deadline, job.failures, job.born, job.lane))
            .map(|(index, _)| index)
        {
            Some(index) => index,
            None => (),
        };
        #[kaa::action("Take the job out of the queue to attempt it.")]
        let job = |index, &mut worker| worker.queue.swap_remove(index);
        #[kaa::question("Does the signal report a success ('1')?")]
        #[kaa::yes("YES")]
        #[kaa::no("NO")]
        let (success, failure) = |job, signal| signal == b'1';
        #[kaa::action("Count the job as completed and add its age plus one to the total latency.")]
        |success, now, job, &mut worker| {
            worker.completed += 1;
            worker.latency += now + 1 - job.born;
        };
        #[kaa::action("Clear the failure streak: a success ends it.")]
        let _ticked = |success, &mut worker| worker.streak = 0;
        #[kaa::action("Count the failed attempt against the job.")]
        let failed = |failure, job| Job { failures: job.failures + 1, ..job };
        #[kaa::question("Has the job failed fewer than three times?")]
        #[kaa::yes("YES")]
        #[kaa::no("NO: drop it")]
        let (retry, settled) = |failure, failed| failed.failures < 3;
        #[kaa::action("Keep the job pending: it is ready again 2 ticks after its first failure or 4 after its second.")]
        let settled = |retry, now, failed, &mut worker| {
            worker.queue.push(Job { ready: now + (1 << failed.failures), ..failed });
        };
        #[kaa::action("Extend the streak of consecutive failed attempts.")]
        |settled, &mut worker| worker.streak += 1;
        #[kaa::question("Is this the second failed attempt in a row?")]
        #[kaa::no("NO")]
        #[kaa::yes("YES")]
        let (_ticked, pausing) = |settled, &worker| worker.streak == 2;
        #[kaa::action("Pause attempts for the next two ticks and clear the failure streak.")]
        let _ticked = |pausing, now, &mut worker| {
            worker.resume = now + 3;
            worker.streak = 0;
        };
    };
    #[kaa::question("Did at least 5 jobs complete?")]
    #[kaa::yes("YES")]
    #[kaa::no("NO")]
    let (enough, missed) = |&worker| worker.completed >= 5;
    #[kaa::question("Is the total latency at most 15?")]
    #[kaa::yes("YES")]
    #[kaa::no("NO")]
    let (met, missed) = |enough, &worker| worker.latency <= 15;
    #[kaa::action("Report 1: the worker met its targets.")]
    let result = |met| 1;
    #[kaa::action("Report 0: the worker missed its targets.")]
    let result = |missed| 0;
    |result| return result;
}
