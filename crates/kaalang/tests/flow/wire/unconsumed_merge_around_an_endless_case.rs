use kaalang::kaa;

/// A skip goes straight on, where it meets the count in a merge that nothing
/// consumes. The halt case between them never ends, so the merge passes below
/// its cycle.
#[kaa]
fn unconsumed_merge_around_an_endless_case(code: u8, mut count: u32) -> u32 {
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

    #[kaa::action("Report the count.")]
    let end = |&count| ();

    |end, count| return count;
}

#[test]
fn anything_else_is_counted_and_a_skip_is_not() {
    assert_eq!(unconsumed_merge_around_an_endless_case(0, 4), 4);
    assert_eq!(unconsumed_merge_around_an_endless_case(2, 4), 5);
}
