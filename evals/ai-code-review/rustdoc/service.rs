const TICKS: usize = 12;

/// A queued job.
#[derive(Clone, Copy)]
pub struct Job {
    /// Submitting lane.
    lane: usize,
    /// Submission tick.
    born: usize,
    /// Expiry tick.
    deadline: usize,
    /// Earliest tick the job can be attempted.
    ready: usize,
    /// Failed attempts so far.
    failures: usize,
}

/// Worker state.
#[derive(Default)]
pub struct Worker {
    /// Pending jobs.
    queue: Vec<Job>,
    /// Tick at which attempts resume after a pause.
    resume: usize,
    /// Consecutive failed attempts.
    streak: usize,
    /// Total latency of completed jobs.
    latency: usize,
    /// Completed jobs.
    completed: usize,
}

/// Runs the worker for [`TICKS`] ticks, one signal per tick (`'1'` is a success).
///
/// Returns 1 if the worker met its throughput and latency targets, otherwise 0.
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
