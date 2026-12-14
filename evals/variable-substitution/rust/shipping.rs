pub fn shipping(items: i64, coupon: i64, delivery: i64, threshold: i64) -> i64 {
    let subtotal = (items - coupon).max(0);
    if subtotal >= threshold {
        subtotal
    } else {
        subtotal + delivery
    }
}
