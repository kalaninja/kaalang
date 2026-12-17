use kaalang::kaa;

/// Each cycle has a case that never returns, so both back edges start below
/// everything else in their cycles, the second one below the first.
#[kaa]
fn endless_cases_in_sequential_cycles(answers: &str) -> usize {
    #[kaa::action("Pick up the phone.")]
    let mut heard = |answers| answers.chars();

    #[kaa::cycle("Call until someone answers.")]
    let (operator, person) = loop {
        #[kaa::choice("Who answers?")]
        #[kaa::case("The operator.")]
        #[kaa::case("The person.")]
        #[kaa::case("Nobody.")]
        #[kaa::case("The line is dead.")]
        let (operator, person, nobody, dead) = |&mut heard| match heard.next() {
            Some('o') => (),
            Some('p') => (),
            Some(_) => (),
            None => (),
        };

        #[kaa::cycle("Wait for a repair forever.")]
        |dead| loop {
            #[kaa::action("Wait.")]
            let waited = || std::hint::spin_loop();

            |waited| continue;
        };

        |nobody| continue;
    };

    #[kaa::cycle("Ask until the operator connects the person.")]
    let person = |operator| loop {
        #[kaa::choice("What happens?")]
        #[kaa::case("The person answers.")]
        #[kaa::case("The operator asks again.")]
        #[kaa::case("The operator hangs up.")]
        let (person, again, over) = |&mut heard| match heard.next() {
            Some('p') => (),
            Some(_) => (),
            None => (),
        };

        #[kaa::cycle("Listen to the silence forever.")]
        |over| loop {
            #[kaa::action("Listen.")]
            let listened = || std::hint::spin_loop();

            |listened| continue;
        };

        |again| continue;
    };

    #[kaa::action("Count what is left to hear.")]
    let left = |person, heard| heard.count();

    |left| return left;
}

#[test]
fn the_person_is_reached_directly_or_through_the_operator() {
    assert_eq!(endless_cases_in_sequential_cycles("..p!"), 1);
    assert_eq!(endless_cases_in_sequential_cycles(".o..p"), 0);
}
