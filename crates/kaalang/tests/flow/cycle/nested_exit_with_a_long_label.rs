use kaalang::kaa;

#[kaa]
fn nested_exit_with_a_long_label(mut value: u32, limit: u32) -> u32 {
    #[kaa::cycle("Raise the value past the limit.")]
    let odd = loop {
        #[kaa::question("Is the raised value within the limit?")]
        let (within, past) = |&mut value, limit| {
            *value += 3;
            *value <= limit
        };

        #[kaa::cycle("Halve the value while it is even.")]
        let odd = |past| loop {
            #[kaa::question("Is the value even?")]
            #[kaa::yes("It can be halved.")]
            #[kaa::no("The value is odd, so halving is over.")]
            let (even, odd) = |&value| *value % 2 == 0;

            #[kaa::action("Halve the value.")]
            let halved = |even, &mut value| *value /= 2;

            |halved| continue;
        };

        |within| continue;
    };

    |odd, value| return value;
}

#[test]
fn the_inner_exit_completes_the_outer_cycle() {
    assert_eq!(nested_exit_with_a_long_label(9, 5), 3);
    assert_eq!(nested_exit_with_a_long_label(1, 9), 5);
}
