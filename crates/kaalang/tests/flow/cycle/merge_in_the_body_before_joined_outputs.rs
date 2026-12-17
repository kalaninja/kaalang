use kaalang::kaa;

/// After the cycle one output turns into the other. That merge counts the work
/// of the whole body, so it must not take the place of the merge inside it.
#[kaa]
fn merge_in_the_body_before_joined_outputs(fast: bool, mut count: i32) -> i32 {
    #[kaa::cycle("Count down to a small distance.")]
    let (distance, overshoot) = loop {
        #[kaa::question("Count fast?")]
        let (quick, slow) = |fast| fast;

        #[kaa::action("Step by four.")]
        let step = |quick| 4;

        #[kaa::action("Step by one.")]
        let step = |slow| 1;

        #[kaa::action("Take the step.")]
        let stepped = |step, &mut count| *count -= step;

        #[kaa::choice("Where did the step lead?")]
        #[kaa::case("Close to zero.")]
        #[kaa::case("Below zero.")]
        #[kaa::case("Still far away.")]
        let (distance, overshoot, far) = |stepped, &count| match *count {
            0..=2 => *count,
            ..0 => *count,
            _ => (),
        };

        |far| continue;
    };

    #[kaa::action("Drop the sign.")]
    let distance = |overshoot| -overshoot;

    |distance| return distance;
}

#[test]
fn either_output_gives_the_distance() {
    assert_eq!(merge_in_the_body_before_joined_outputs(false, 9), 2);
    assert_eq!(merge_in_the_body_before_joined_outputs(true, 9), 1);
    assert_eq!(merge_in_the_body_before_joined_outputs(true, 7), 1);
}
