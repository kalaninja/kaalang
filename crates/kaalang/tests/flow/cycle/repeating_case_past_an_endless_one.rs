use kaalang::kaa;

/// The first two cases meet before the cycle repeats, and the last one repeats
/// past a case that never ends: the back edge starts under the last case.
#[kaa]
fn repeating_case_past_an_endless_one(orders: &str) -> u32 {
    #[kaa::action("Open the kitchen.")]
    let (mut queue, mut served, mut courses) = |orders| (orders.chars(), 0_u32, 0_u32);

    #[kaa::cycle("Serve every order.")]
    let closed = loop {
        #[kaa::action("Take the next order.")]
        let order = |&mut queue| queue.next();

        #[kaa::question("Is the queue empty?")]
        let (closed, waiting) = |&order| order.is_none();

        #[kaa::choice("What is it?")]
        #[kaa::case("Soup.")]
        #[kaa::case("A table for the night.")]
        #[kaa::case("A fire alarm.")]
        #[kaa::case("A question.")]
        let (ready, banquet, alarm, next) = |waiting, order| match order {
            Some('s') => (),
            Some('t') => (),
            Some('!') => (),
            _ => (),
        };

        #[kaa::cycle("Stay outside.")]
        |alarm| loop {
            #[kaa::action("Wait.")]
            let waited = || std::thread::yield_now();

            |waited| continue;
        };

        #[kaa::cycle("Cook every course.")]
        let ready = |banquet| loop {
            #[kaa::action("Cook a course.")]
            let cooked = |&mut courses| *courses += 1;

            #[kaa::question("Is everyone full?")]
            let (ready, hungry) = |cooked, &courses| courses.is_multiple_of(3);

            |hungry| continue;
        };

        #[kaa::action("Bring it to the table.")]
        let next = |ready, &mut served| *served += 1;

        |next| continue;
    };

    |closed, served| return served;
}

#[test]
fn every_soup_and_banquet_is_served_once() {
    assert_eq!(repeating_case_past_an_endless_one(""), 0);
    assert_eq!(repeating_case_past_an_endless_one("s"), 1);
    assert_eq!(repeating_case_past_an_endless_one("tt"), 2);
    assert_eq!(repeating_case_past_an_endless_one("?s?t"), 2);
}
