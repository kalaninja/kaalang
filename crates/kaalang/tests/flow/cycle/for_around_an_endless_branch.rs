use kaalang::kaa;

/// The middle case never rejoins the other two, so their merge lies below its
/// cycle. The route that leaves the outer cycle stays outside the for cycle.
#[kaa]
fn for_around_an_endless_branch(mut left: u32, codes: &[u8]) -> u32 {
    #[kaa::action("Nothing is counted yet.")]
    let mut count = || 0;

    #[kaa::cycle("Take every batch.")]
    let done = loop {
        #[kaa::question("Any batch left?")]
        let (batch, done) = |&left| *left > 0;

        #[kaa::cycle("Read the codes.")]
        let read = |batch, &codes| {
            for code in *codes {
                #[kaa::choice("What does the code say?")]
                #[kaa::case("Skip.")]
                #[kaa::case("Halt.")]
                #[kaa::case("Anything else.")]
                let (skip, halt, other) = |code| match code {
                    0 => (),
                    1 => (),
                    _ => (),
                };

                #[kaa::action("Note the skip.")]
                let noted = |skip| ();

                #[kaa::cycle("Halt forever.")]
                |halt| loop {
                    #[kaa::action("Wait.")]
                    let waited = || std::hint::spin_loop();

                    |waited| continue;
                };

                #[kaa::action("Count the code.")]
                let noted = |other, &mut count| *count += 1;

                #[kaa::action("Move on.")]
                |noted| ();
            }
        };

        #[kaa::action("Drop the batch.")]
        let dropped = |read, &mut left| *left -= 1;

        |dropped| continue;
    };

    |done, count| return count;
}

#[test]
fn every_batch_counts_the_codes_it_does_not_skip() {
    assert_eq!(for_around_an_endless_branch(2, &[0, 2, 3]), 4);
    assert_eq!(for_around_an_endless_branch(0, &[2]), 0);
}
