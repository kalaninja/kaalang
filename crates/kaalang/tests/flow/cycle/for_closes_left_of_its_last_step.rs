use kaalang::kaa;

/// The inner cycle leaves through a side exit, so the last step of an iteration
/// stands right of the for-end, which keeps the column of its for-entry.
#[kaa]
fn for_closes_left_of_its_last_step(numbers: &[u32]) -> u32 {
    #[kaa::action("Nothing is walked yet.")]
    let mut longest = || 0;

    #[kaa::cycle("Walk from every number.")]
    let done = |&numbers| {
        for number in *numbers {
            #[kaa::action("Start at the number.")]
            let (mut value, mut steps) = |number| (*number, 0);

            #[kaa::cycle("Walk down to one.")]
            let arrived = loop {
                #[kaa::question("Is it even?")]
                let (even, odd) = |&value| *value % 2 == 0;

                #[kaa::action("Halve it.")]
                let stepped = |even, &mut value| *value /= 2;

                #[kaa::action("Triple it and add one.")]
                let stepped = |odd, &mut value| *value = *value * 3 + 1;

                #[kaa::action("Count the step.")]
                let counted = |stepped, &mut steps| *steps += 1;

                #[kaa::question("Is it above one?")]
                let (above, arrived) = |counted, &value| *value > 1;

                |above| continue;
            };

            #[kaa::action("Keep the longest walk.")]
            |arrived, steps, &mut longest| *longest = steps.max(*longest);
        }
    };

    |done, longest| return longest;
}

#[test]
fn the_longest_walk_is_kept() {
    assert_eq!(for_closes_left_of_its_last_step(&[2, 6, 4]), 8);
    assert_eq!(for_closes_left_of_its_last_step(&[]), 0);
}
