use kaalang::kaa;

/// Tea and coffee merge before the takeaway question. A cup to stay joins water
/// in a later merge, while a takeaway leaves at once beside it.
#[kaa]
fn answer_of_a_partial_merge_joins_another_case(order: char, takeaway: bool) -> String {
    #[kaa::action("Start a receipt.")]
    let mut receipt = || String::new();

    #[kaa::choice("What is ordered?")]
    #[kaa::case("Tea.")]
    #[kaa::case("Coffee.")]
    #[kaa::case("Water.")]
    let (tea, coffee, water) = |order| match order {
        't' => (),
        'c' => (),
        _ => (),
    };

    #[kaa::action("Brew tea.")]
    let brewed = |tea, &mut receipt| receipt.push_str("tea");

    #[kaa::action("Brew coffee.")]
    let brewed = |coffee, &mut receipt| receipt.push_str("coffee");

    #[kaa::question("To take away?")]
    let (served, staying) = |brewed, takeaway| takeaway;

    #[kaa::action("Pour a cup.")]
    let poured = |staying, &mut receipt| receipt.push_str(" in a cup");

    #[kaa::action("Pour water.")]
    let poured = |water, &mut receipt| receipt.push_str("water");

    #[kaa::action("Bring it to the table.")]
    let served = |poured, &mut receipt| receipt.push_str(", at the table");

    |served, receipt| return receipt;
}

#[test]
fn a_cup_to_stay_and_water_reach_the_table_and_a_takeaway_does_not() {
    assert_eq!(
        answer_of_a_partial_merge_joins_another_case('t', true),
        "tea"
    );
    assert_eq!(
        answer_of_a_partial_merge_joins_another_case('c', false),
        "coffee in a cup, at the table"
    );
    assert_eq!(
        answer_of_a_partial_merge_joins_another_case('w', false),
        "water, at the table"
    );
}
