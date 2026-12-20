const TICKS: usize = 12;

#[derive(Clone, Copy)]
pub struct Job {
    lane: usize,
    born: usize,
    deadline: usize,
    ready: usize,
    failures: usize,
}

#[derive(Default)]
pub struct Worker {
    queue: Vec<Job>,
    resume: usize,
    streak: usize,
    latency: usize,
    completed: usize,
}

pub fn service(signals: &str) -> usize {
    let mut worker = Worker::default();
    for (now, signal) in signals.bytes().cycle().take(TICKS).enumerate() {
        worker.queue.retain(|job| job.deadline > now);
        for (lane, period, lifetime) in [(0, 3, 9), (1, 4, 8)] {
            if now % period == lane && worker.queue.len() < 4 {
                let deadline = now + lifetime;
                let job = Job { lane, born: now, deadline, ready: now, failures: 0 };
                worker.queue.push(job);
            }
        }
        if now < worker.resume {
            continue;
        }
        let Some(index) = worker
            .queue
            .iter()
            .enumerate()
            .filter(|(_, job)| job.ready <= now)
            .min_by_key(|(_, job)| (job.deadline, job.failures, job.born, job.lane))
            .map(|(index, _)| index)
        else {
            continue;
        };
        let job = worker.queue.swap_remove(index);
        if signal == b'1' {
            worker.completed += 1;
            worker.latency += now + 1 - job.born;
            worker.streak = 0;
        } else {
            let failed = Job { failures: job.failures + 1, ..job };
            if failed.failures < 3 {
                worker.queue.push(Job { ready: now + (1 << failed.failures), ..failed });
            }
            worker.streak += 1;
            if worker.streak == 2 {
                worker.resume = now + 3;
                worker.streak = 0;
            }
        }
    }
    usize::from(worker.completed >= 5 && worker.latency <= 15)
}
