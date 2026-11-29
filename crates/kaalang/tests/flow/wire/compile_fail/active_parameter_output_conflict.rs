use kaalang::kaa;

#[kaa]
fn invalid(#[cfg(any())] rate: u32, #[cfg(all())] total: u32, base: u32) -> u32 {
    #[kaa::action("Pick the rate.")]
    let rate = |base| base / 10;

    #[kaa::action("Add the rate.")]
    let total = |base, rate| base + rate;

    |total| return total;
}

fn main() {}
