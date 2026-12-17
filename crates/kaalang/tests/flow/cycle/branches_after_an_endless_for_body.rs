use kaalang::kaa;

/// No iteration of the for cycle ends, yet what follows it belongs to the same
/// answer, which is as wide as the question after it.
#[kaa]
fn branches_after_an_endless_for_body(mut heat: u32, faults: &[&str]) -> u32 {
    #[kaa::cycle("Keep the stove at work.")]
    let cooled = loop {
        #[kaa::question("Is it hot?")]
        let (hot, cold) = |&heat| *heat > 50;

        #[kaa::cycle("Cool it down.")]
        let cooled = |hot| loop {
            #[kaa::cycle("Halt on the first fault, if there is one.")]
            let checked = |&faults| {
                for fault in *faults {
                    #[kaa::action("Report the fault.")]
                    let reported = |fault| println!("{fault}");

                    #[kaa::cycle("Halt forever.")]
                    |reported| loop {
                        #[kaa::action("Wait.")]
                        let waited = || std::hint::spin_loop();

                        |waited| continue;
                    };
                }
            };

            #[kaa::question("Is it close to the limit?")]
            let (close, far) = |checked, &heat| *heat < 60;

            #[kaa::action("Blow gently.")]
            let blown = |close, &mut heat| *heat -= 1;

            #[kaa::action("Blow hard.")]
            let blown = |far, &mut heat| *heat -= 10;

            #[kaa::question("Is it still hot?")]
            let (still, cooled) = |blown, &heat| *heat > 50;

            |still| continue;
        };

        #[kaa::action("Burn one more log.")]
        let warmer = |cold, &mut heat| *heat += 20;

        |warmer| continue;
    };

    |cooled, heat| return heat;
}

#[test]
fn the_stove_heats_up_and_cools_down_to_the_limit() {
    assert_eq!(branches_after_an_endless_for_body(20, &[]), 50);
    assert_eq!(branches_after_an_endless_for_body(75, &[]), 50);
}
