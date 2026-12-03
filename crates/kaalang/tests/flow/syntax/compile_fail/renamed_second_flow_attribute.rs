use kaalang::kaa;
use kaalang::kaa as flow;

#[kaa]
#[flow]
fn doubled(value: u8) -> u8 {
    |value| return value;
}

fn main() {}
