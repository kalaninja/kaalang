#[kaalang::kaa]
pub fn restock(stock: i64, reserved: i64, incoming: i64, target: i64) -> i64 {
    #[kaa::action("Count the stock and the incoming units.")]
    let supply = |stock, incoming| stock + incoming;

    #[kaa::action("Deduct all reservations, including backorders.")]
    let available = |supply, reserved| supply - reserved;

    #[kaa::question("Is the available quantity below the target?")]
    #[kaa::yes("YES")]
    #[kaa::no("NO")]
    let (yes, no) = |available, target| available < target;

    #[kaa::action("Order the missing units.")]
    let result = |yes, target, available| target - available;

    #[kaa::action("Order nothing.")]
    let result = |no| 0;

    |result| return result;
}
