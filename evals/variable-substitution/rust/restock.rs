pub fn restock(stock: i64, reserved: i64, incoming: i64, target: i64) -> i64 {
    let supply = stock + incoming;
    let available = supply - reserved;
    if available < target {
        target - available
    } else {
        0
    }
}
