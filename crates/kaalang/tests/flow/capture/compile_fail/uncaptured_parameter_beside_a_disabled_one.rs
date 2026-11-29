use kaalang::kaa;

#[kaa]
fn invalid(#[cfg(any())] unused: u8, #[cfg(all())] _trace: u8, base: u8) -> u8 {
    #[kaa::action("Double.")]
    let doubled = |base| base * 2 + dbg!(_trace);

    |doubled| return doubled;
}

fn main() {}
