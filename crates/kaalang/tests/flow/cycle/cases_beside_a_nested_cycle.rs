use kaalang::kaa;

/// The line to the cases runs along the row of its choice, so it must end
/// before the back edge of the cycle beside it.
#[kaa]
fn cases_beside_a_nested_cycle(visits: &str) -> u32 {
    #[kaa::action("Open the shop.")]
    let (mut queue, mut sold, mut dark) = |visits| (visits.chars(), 0, true);

    #[kaa::cycle("Serve until closing time.")]
    let closed = loop {
        #[kaa::action("Look at the door.")]
        let visit = |&mut queue| queue.next();

        #[kaa::question("Is anyone there?")]
        let (visitor, nobody) = |&visit| *visit != Some('.');

        #[kaa::choice("What do they want?")]
        #[kaa::case("To lock up.")]
        #[kaa::case("To buy the last piece.")]
        #[kaa::case("To look around.")]
        #[kaa::case("To buy.")]
        let (closed, last, served, buy) = |visitor, visit| match visit {
            None => (),
            Some('!') => (),
            Some('?') => (),
            Some(_) => (),
        };

        #[kaa::action("Sell the last piece.")]
        let closed = |last, &mut sold| *sold += 1;

        #[kaa::action("Sell a piece.")]
        let served = |buy, &mut sold| *sold += 1;

        #[kaa::cycle("Wait at the counter.")]
        let served = |nobody| loop {
            #[kaa::question("Is it dark?")]
            let (unlit, lit) = |&dark| *dark;

            #[kaa::action("Switch on the light.")]
            let lit = |unlit, &mut dark| *dark = false;

            #[kaa::choice("Who is outside?")]
            #[kaa::case("Someone.")]
            #[kaa::case("Nobody.")]
            let (served, quiet) = |lit, &queue| match queue.as_str().starts_with('.') {
                false => (),
                true => (),
            };

            #[kaa::action("Let the moment pass.")]
            let passed = |quiet, &mut queue| queue.next();

            |passed| continue;
        };

        |served| continue;
    };

    |closed, sold| return sold;
}

#[test]
fn the_shop_sells_until_it_closes() {
    assert_eq!(cases_beside_a_nested_cycle("b?...b!b"), 3);
    assert_eq!(cases_beside_a_nested_cycle(".b"), 1);
}
