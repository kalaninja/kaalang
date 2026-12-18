use kaalang::kaa;

/// Tea and coffee merge before two questions whose answers merge again, and
/// water joins only at the end. A takeaway skips the inner merge without
/// splitting it, since tea and coffee are already one route there.
#[kaa]
fn partial_merge_before_a_nested_merge(order: char, takeaway: bool, large: bool) -> String {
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
    #[kaa::no]
    #[kaa::yes]
    let (staying, served) = |brewed, takeaway| takeaway;

    #[kaa::question("A large cup?")]
    let (big, small) = |staying, large| large;

    #[kaa::action("Pour a large cup.")]
    let poured = |big, &mut receipt| receipt.push_str(", large");

    #[kaa::action("Pour a small cup.")]
    let poured = |small, &mut receipt| receipt.push_str(", small");

    #[kaa::action("Bring it to the table.")]
    let served = |poured, &mut receipt| receipt.push_str(", at the table");

    #[kaa::action("Pour water.")]
    let served = |water, &mut receipt| receipt.push_str("water");

    |served, receipt| return receipt;
}

#[test]
fn each_order_is_served_once_on_its_own_route() {
    assert_eq!(partial_merge_before_a_nested_merge('t', true, true), "tea");
    assert_eq!(
        partial_merge_before_a_nested_merge('c', false, true),
        "coffee, large, at the table"
    );
    assert_eq!(
        partial_merge_before_a_nested_merge('t', false, false),
        "tea, small, at the table"
    );
    assert_eq!(
        partial_merge_before_a_nested_merge('w', false, true),
        "water"
    );
}
