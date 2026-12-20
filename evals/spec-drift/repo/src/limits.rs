const BURST: u32 = 5;
const REFILL_EVERY: u32 = 2;

pub struct Bucket {
    tokens: u32,
    last: u32,
}

impl Bucket {
    pub fn new() -> Self {
        Self { tokens: BURST, last: 0 }
    }

    pub fn allow(&mut self, tick: u32) -> bool {
        let refill = (tick - self.last) / REFILL_EVERY;
        self.tokens = (self.tokens + refill).min(BURST);
        self.last += refill * REFILL_EVERY;
        if self.tokens == 0 {
            return false;
        }
        self.tokens -= 1;
        true
    }
}
