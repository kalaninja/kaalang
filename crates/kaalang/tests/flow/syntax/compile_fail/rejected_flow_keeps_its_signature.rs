use kaalang::kaa;

struct Counter;

impl Counter {
    #[kaa]
    fn undescribed_cycle(&self, value: u8) -> u8 {
        for _ in 0..value {}

        |&self, value| return value;
    }

    #[kaa(unexpected)]
    fn with_arguments(&self, value: u8) -> u8 {
        |&self, value| return value;
    }

    #[kaa]
    #[cfg_attr(all(), kaa)]
    fn twice(&self, value: u8) -> u8 {
        |&self, value| return value;
    }
}

fn main() {
    // Each call resolves although its flow is rejected.
    let counter = Counter;
    let _ = counter.undescribed_cycle(1) + counter.with_arguments(2) + counter.twice(3);
}
