use kaalang::kaa;

/// A skip goes straight to the end of the iteration, where it meets the count in
/// a merge that nothing consumes. The halt case between them never ends, so the
/// merge passes below its cycle.
#[kaa]
fn tail_merge_around_an_endless_case(codes: &[u8]) -> u32 {
    #[kaa::action("Nothing is counted yet.")]
    let mut count = || 0;

    #[kaa::cycle("Read the codes.")]
    let read = |&codes| {
        for code in *codes {
            #[kaa::choice("What does the code say?")]
            #[kaa::case("Skip.")]
            #[kaa::case("Halt.")]
            #[kaa::case("Anything else.")]
            let (_next, halt, other) = |code| match code {
                0 => (),
                1 => (),
                _ => (),
            };

            #[kaa::cycle("Halt forever.")]
            |halt| loop {
                #[kaa::action("Wait.")]
                let waited = || std::hint::spin_loop();

                |waited| continue;
            };

            #[kaa::action("Count the code.")]
            let _next = |other, &mut count| *count += 1;
        }
    };

    |read, count| return count;
}

#[test]
fn anything_else_is_counted_and_a_skip_is_not() {
    assert_eq!(tail_merge_around_an_endless_case(&[0, 2, 3]), 2);
    assert_eq!(tail_merge_around_an_endless_case(&[]), 0);
}
