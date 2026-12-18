use kaalang::kaa;

/// A cold oven heats in a cycle and then joins the warm one before the baking
/// cycle, which merges its own routes. The heating question decides nothing the
/// baking merge sees, so the warm and the cold oven are one route there.
#[kaa]
fn cycle_merge_after_a_merge_through_a_cycle(oven: u8, mut heat: u32, mut left: u32) -> u32 {
    #[kaa::choice("How is the oven?")]
    #[kaa::case("Warm.")]
    #[kaa::case("Cold.")]
    #[kaa::case("Broken.")]
    let (ready, cold, broken) = |oven| match oven {
        0 => (),
        1 => (),
        _ => (),
    };

    #[kaa::cycle("Heat the oven.")]
    let ready = |cold| loop {
        #[kaa::action("Turn up the heat.")]
        let turned = |&mut heat| *heat += 1;

        #[kaa::question("Is it warm now?")]
        let (ready, again) = |turned, &heat| *heat >= 3;

        |again| continue;
    };

    #[kaa::cycle("Bake every batch.")]
    let done = |ready| loop {
        #[kaa::question("Is every batch baked?")]
        let (done, more) = |&left| *left == 0;

        #[kaa::question("Did the batch burn?")]
        let (next, fine) = |more, &mut left, &heat| {
            *left -= 1;
            *heat > 5
        };

        #[kaa::action("Box the batch.")]
        let next = |fine| ();

        |next| continue;
    };

    #[kaa::action("Call for a repair.")]
    let done = |broken| ();

    |done, heat| return heat;
}

#[test]
fn a_cold_oven_heats_before_the_batches_bake() {
    assert_eq!(cycle_merge_after_a_merge_through_a_cycle(1, 0, 2), 3);
    assert_eq!(cycle_merge_after_a_merge_through_a_cycle(0, 4, 1), 4);
    assert_eq!(cycle_merge_after_a_merge_through_a_cycle(2, 0, 1), 0);
}
