use kaalang::kaa;

/// A session that is not stuck leaves its cycle and the next one starts. A
/// stuck one hangs forever inside the session's frame, so the next session
/// starts below the hang rather than beside it.
#[kaa]
fn repeats_below_an_endless_cycle_in_a_nested_one(mut count: u32) -> u32 {
    #[kaa::cycle("Serve sessions.")]
    let closed = loop {
        #[kaa::question("Close for the day?")]
        let (closed, open) = |&count| *count >= 10;

        #[kaa::cycle("Run the session.")]
        let next = |open| loop {
            #[kaa::question("Is it idle?")]
            let (idle, busy) = |&count| *count > 10;

            #[kaa::action("Finish the request.")]
            let idle = |busy, &mut count| *count += 1;

            #[kaa::question("Is it stuck?")]
            let (stuck, next) = |idle, &count| *count > 100;

            #[kaa::cycle("Hang forever.")]
            |stuck| loop {
                #[kaa::action("Wait.")]
                let waited = || std::hint::spin_loop();

                |waited| continue;
            };
        };

        |next| continue;
    };

    |closed, count| return count;
}

#[test]
fn sessions_finish_requests_until_the_day_closes() {
    assert_eq!(repeats_below_an_endless_cycle_in_a_nested_one(4), 10);
    assert_eq!(repeats_below_an_endless_cycle_in_a_nested_one(12), 12);
}
