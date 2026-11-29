use kaalang::kaa;

fn bonus() -> u8 {
    1
}

#[kaa]
fn disabled_parameter_named_in_a_body(
    #[cfg(any())] bonus: u8,
    #[cfg(unix)] base: u8,
    #[cfg(not(unix))] base: u8,
) -> u8 {
    #[kaa::action("Add the bonus.")]
    let sum = |base| base + bonus();

    |sum| return sum;
}

#[test]
fn a_body_may_name_a_parameter_left_out() {
    assert_eq!(disabled_parameter_named_in_a_body(2), 3);
}
