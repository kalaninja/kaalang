use kaalang::kaa;

#[kaa]
fn invalid(#[cfg(any())] unused: u8, base: u8) -> u8 {
    #[kaa::action("Double.")]
    let doubled = |base| base * 2;

    #[kaa::action("Triple.")]
    let tripled = |base| base * 3;

    |doubled| return doubled;
}

fn main() {}
