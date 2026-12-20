const SHIFT_TICKS: usize = 8;

pub fn on_call<'a>(operators: &[&'a str], tick: usize) -> Option<&'a str> {
    if operators.is_empty() {
        return None;
    }
    Some(operators[(tick / SHIFT_TICKS) % operators.len()])
}
