pub fn retry(start: i64, now: i64, delay: i64, timeout: i64) -> Option<i64> {
    let deadline = start + timeout;
    let candidate = now + delay;
    if candidate < deadline {
        Some(candidate)
    } else {
        None
    }
}
