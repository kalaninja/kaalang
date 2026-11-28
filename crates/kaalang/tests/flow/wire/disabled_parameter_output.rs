use kaalang::kaa;

#[kaa]
fn disabled_parameter_output(#[cfg(any())] rate: u32, #[cfg(any())] total: u32, base: u32) -> u32 {
    #[kaa::action("Pick the rate.")]
    let rate = |base| base / 10;

    #[kaa::action("Add the rate.")]
    let total = |base, rate| base + rate;

    |total| return total;
}

#[test]
fn outputs_may_take_the_names_of_parameters_left_out() {
    assert_eq!(disabled_parameter_output(20), 22);
}
