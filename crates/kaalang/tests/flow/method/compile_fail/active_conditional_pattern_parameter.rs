use kaalang::kaa;

#[kaa]
fn read(#[cfg(all())] (_first, _second): (u8, u8), value: u8) -> u8 {
    |value| return value;
}

fn main() {}
