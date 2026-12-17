use kaalang::kaa;

/// The first cycle's exit label and the rails of the next two cycles share one
/// column gap, which widens until their boundaries stand apart.
#[kaa]
fn long_exit_beside_nested_cycles(mut waiting: u32, mut mark: u32, mut level: u32) -> u32 {
    #[kaa::cycle("Wait for the pump.")]
    let the_pump_is_ready_to_start = loop {
        #[kaa::question("Still waiting?")]
        let (wait, the_pump_is_ready_to_start) = |&waiting| *waiting > 0;

        #[kaa::action("Wait a little.")]
        let waited = |wait, &mut waiting| *waiting -= 1;

        |waited| continue;
    };

    #[kaa::cycle("Lower the mark to the bottom.")]
    let drained = |the_pump_is_ready_to_start| loop {
        #[kaa::question("Is the mark above the bottom?")]
        let (above, drained) = |&mark| *mark > 0;

        #[kaa::cycle("Drain to the mark.")]
        let reached = |above| loop {
            #[kaa::question("Is the water above the mark?")]
            let (full, reached) = |&level, &mark| *level > *mark;

            #[kaa::action("Drain a little.")]
            let lowered = |full, &mut level| *level -= 1;

            |lowered| continue;
        };

        #[kaa::action("Lower the mark.")]
        let moved = |reached, &mut mark| *mark -= 1;

        |moved| continue;
    };

    |drained, level| return level;
}

#[test]
fn the_water_drains_to_the_last_mark() {
    assert_eq!(long_exit_beside_nested_cycles(2, 3, 9), 1);
    assert_eq!(long_exit_beside_nested_cycles(0, 0, 4), 4);
}
