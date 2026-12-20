pub fn summary(met: usize, completed: u64, cents: u64) -> String {
    let verdict = if met == 1 { "met" } else { "missed" };
    format!("targets {verdict}; {completed} jobs; {}.{:02} due", cents / 100, cents % 100)
}
