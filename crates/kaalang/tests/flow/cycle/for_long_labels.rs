use kaalang::kaa;

#[kaa]
fn for_long_labels(prices: &[u32], discounts: &[u32]) -> (u32, u32) {
    #[kaa::action("Start both totals at zero.")]
    let (mut total_of_all_prices, mut total_of_all_discounts) = || (0, 0);

    #[kaa::cycle("Add every price.")]
    let all_prices_have_been_added = |prices, &mut total_of_all_prices| {
        for price in prices {
            #[kaa::action("Add the price.")]
            |price, &mut total_of_all_prices| *total_of_all_prices += *price;
        }
    };

    #[kaa::cycle("Add every discount.")]
    let all_discounts_have_been_added =
        |all_prices_have_been_added, discounts, &mut total_of_all_discounts| {
            for discount in discounts {
                #[kaa::action("Add the discount.")]
                |discount, &mut total_of_all_discounts| *total_of_all_discounts += *discount;
            }
        };

    |all_discounts_have_been_added, total_of_all_prices, total_of_all_discounts| {
        return (total_of_all_prices, total_of_all_discounts);
    };
}

#[test]
fn each_for_cycle_adds_up_its_own_slice() {
    assert_eq!(for_long_labels(&[], &[]), (0, 0));
    assert_eq!(for_long_labels(&[5, 7], &[1, 2]), (12, 3));
}
