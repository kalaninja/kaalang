use kaalang::kaa;

#[kaa]
fn mutable_parameter_after_conditional_ones(
    #[cfg(unix)] step: u8,
    #[cfg(not(unix))] step: u16,
    mut total: u32,
) -> u32 {
    #[kaa::action("Double the step.")]
    let double = |step| u32::from(step) * 2;

    #[kaa::stage("Add the doubled step.")]
    |double| {
        #[kaa::action("Add it to the total.")]
        |double, &mut total| {
            *total += double;
        };
        |total| return total;
    };
}

#[test]
fn a_stage_mutates_a_parameter_after_same_named_conditional_ones() {
    assert_eq!(mutable_parameter_after_conditional_ones(2, 5), 9);
}
