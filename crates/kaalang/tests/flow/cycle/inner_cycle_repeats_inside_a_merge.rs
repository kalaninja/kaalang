use kaalang::kaa;

/// The grinding cycle and the small item meet at the end of the iteration. The
/// crank cycle inside the grinding cycle repeats before the grinding is done,
/// so its repetition does not lie between them.
#[kaa]
fn inner_cycle_repeats_inside_a_merge(items: &[u32]) -> u32 {
    #[kaa::action("No turns yet.")]
    let mut turns = || 0;

    #[kaa::cycle("Take every item.")]
    let done = |&items| {
        for item in *items {
            #[kaa::question("Is it big?")]
            let (big, small) = |item| *item > 10;

            #[kaa::cycle("Grind it down.")]
            let _ground = |big| loop {
                #[kaa::cycle("Turn the crank until it clicks.")]
                let clicked = loop {
                    #[kaa::action("Turn the crank.")]
                    let turned = |&mut turns| *turns += 1;

                    #[kaa::question("Did it click?")]
                    let (clicked, slipped) = |turned, &turns| *turns % 2 == 0;

                    |slipped| continue;
                };

                #[kaa::action("Sweep up.")]
                let _ground = |clicked| ();
            };

            #[kaa::action("Keep it whole.")]
            let _ground = |small| ();
        }
    };

    |done, turns| return turns;
}

#[test]
fn every_big_item_turns_the_crank_until_it_clicks() {
    assert_eq!(inner_cycle_repeats_inside_a_merge(&[5, 20, 30]), 4);
    assert_eq!(inner_cycle_repeats_inside_a_merge(&[5]), 0);
}
