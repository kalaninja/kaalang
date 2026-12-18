use kaalang::kaa;

#[kaa]
fn invalid(choose: bool, mode: u8) -> u8 {
    #[kaa::question("Choose a mode?")]
    let (chosen, bypass) = |choose| choose;

    #[kaa::choice("Which mode?")]
    #[kaa::case("First.")]
    #[kaa::case("Second.")]
    #[kaa::case("Third.")]
    let (first, second, third) = |chosen, mode| match mode {
        0 => (),
        1 => (),
        _ => (),
    };

    #[kaa::action("Join from the second mode.")]
    let joined = |second| 2;

    #[kaa::action("Join from the bypass.")]
    let joined = |bypass| 100;

    #[kaa::action("Use the joined value.")]
    let result = |joined| joined + 1;

    #[kaa::action("Keep the first mode.")]
    let result = |first| 1;

    #[kaa::action("Keep the third mode.")]
    let result = |third| 3;

    |result| return result;
}

fn main() {}
