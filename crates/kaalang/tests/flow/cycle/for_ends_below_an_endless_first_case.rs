use kaalang::kaa;

/// The first case never ends an iteration, so the other two, which meet on
/// their way left to the for-end, pass below its cycle.
#[kaa]
fn for_ends_below_an_endless_first_case(mut laps: u32, signals: &[char]) -> u32 {
    #[kaa::action("Nothing is moved yet.")]
    let mut moved = || 0;

    #[kaa::cycle("Walk every lap.")]
    let finished = loop {
        #[kaa::question("Is a lap left?")]
        let (lap, finished) = |&laps| *laps > 0;

        #[kaa::cycle("Follow the signals.")]
        let walked = |lap, &signals| {
            for signal in *signals {
                #[kaa::choice("What is the signal?")]
                #[kaa::case("Stop.")]
                #[kaa::case("Turn.")]
                #[kaa::case("Go.")]
                let (stop, turn, go) = |signal| match signal {
                    's' => (),
                    't' => (),
                    _ => (),
                };

                #[kaa::cycle("Stand forever.")]
                |stop| loop {
                    #[kaa::action("Stand.")]
                    let stood = || std::hint::spin_loop();

                    |stood| continue;
                };

                #[kaa::action("Look around.")]
                let clear = |turn| ();

                #[kaa::action("Turn the corner.")]
                let _stepped = |clear, &mut moved| *moved += 1;

                #[kaa::action("Cross the street.")]
                let _stepped = |go, &mut moved| *moved += 2;
            }
        };

        #[kaa::action("Finish the lap.")]
        let next = |walked, &mut laps| *laps -= 1;

        |next| continue;
    };

    |finished, moved| return moved;
}

#[test]
fn every_lap_follows_every_signal() {
    assert_eq!(for_ends_below_an_endless_first_case(2, &['t', 'g']), 6);
    assert_eq!(for_ends_below_an_endless_first_case(0, &['s']), 0);
}
