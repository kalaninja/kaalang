use kaalang::kaa;

#[kaa]
fn render_tall_branch_label(mut number: u32) -> u32 {
    #[kaa::action("Start with an empty sum.")]
    let mut sum_of_digits = || 0;

    #[kaa::cycle("Add the digits from right to left.")]
    let all_digits_added = loop {
        #[kaa::action("Add the last digit; remove it from the number.")]
        |&mut number, &mut sum_of_digits| {
            *sum_of_digits += *number % 10;
            *number /= 10;
        };

        #[kaa::question("Have all digits been added?")]
        #[kaa::yes(r"$$\sum_{i=0}^{n} d_i$$")]
        #[kaa::no("NO")]
        let (all_digits_added, again) = |number| number == 0;

        |again| continue;
    };

    #[kaa::action("Double the sum.")]
    let doubled = |all_digits_added, mut sum_of_digits| {
        sum_of_digits *= 2;
        sum_of_digits
    };

    |doubled| return doubled;
}

#[test]
fn the_sum_is_doubled_once_every_digit_is_added() {
    assert_eq!(render_tall_branch_label(0), 0);
    assert_eq!(render_tall_branch_label(123), 12);
}
