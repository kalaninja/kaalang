#[kaalang::kaa]
pub fn retry(start: i64, now: i64, delay: i64, timeout: i64) -> Option<i64> {
    #[kaa::action("Set the deadline from the original start time.")]
    let deadline = |start, timeout| start + timeout;

    #[kaa::action("Schedule the next attempt after the delay.")]
    let candidate = |now, delay| now + delay;

    #[kaa::question("Would the retry start before the deadline?")]
    #[kaa::yes("YES")]
    #[kaa::no("NO")]
    let (yes, no) = |candidate, deadline| candidate < deadline;

    #[kaa::action("Return the scheduled time.")]
    let result = |yes, candidate| Some(candidate);

    #[kaa::action("Skip the retry.")]
    let result = |no| None;

    |result| return result;
}
