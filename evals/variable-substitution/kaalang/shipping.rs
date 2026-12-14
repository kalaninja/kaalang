#[kaalang::kaa]
pub fn shipping(items: i64, coupon: i64, delivery: i64, threshold: i64) -> i64 {
    #[kaa::action("Apply the coupon without going below zero.")]
    let subtotal = |items, coupon| (items - coupon).max(0);

    #[kaa::question("Does the discounted amount qualify for free delivery?")]
    #[kaa::yes("YES")]
    #[kaa::no("NO")]
    let (yes, no) = |subtotal, threshold| subtotal >= threshold;

    #[kaa::action("Charge just the discounted amount.")]
    let result = |yes, subtotal| subtotal;

    #[kaa::action("Include the delivery fee.")]
    let result = |no, subtotal, delivery| subtotal + delivery;

    |result| return result;
}
