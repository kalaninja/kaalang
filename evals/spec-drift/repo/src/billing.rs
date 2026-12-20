const CENTS_PER_JOB: u64 = 40;
const DISCOUNT_FROM: u64 = 100;

pub fn invoice(completed: u64) -> u64 {
    let full = completed.min(DISCOUNT_FROM) * CENTS_PER_JOB;
    let discounted = completed.saturating_sub(DISCOUNT_FROM) * CENTS_PER_JOB * 3 / 4;
    full + discounted
}
