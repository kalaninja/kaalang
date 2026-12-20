const KEEP_TICKS: usize = 30;
const KEEP_AT_LEAST: usize = 3;

pub fn prune(finished: &mut Vec<usize>, now: usize) {
    finished.sort_unstable();
    while finished.len() > KEEP_AT_LEAST && finished[0] + KEEP_TICKS < now {
        finished.remove(0);
    }
}
