//! An action whose body is `()` leaves no `()` at the end of the block it is
//! lowered into, where `clippy::unused_unit` would report it.
#![forbid(clippy::unused_unit)]

use kaalang::kaa;

#[kaa]
fn unit_literal_body(value: u32) -> u32 {
    #[kaa::action("Signal the start.")]
    let started = ();

    #[kaa::action("Signal that the value was seen.")]
    let seen = |started, &value| ();

    |seen, value| return value;
}

#[test]
fn compiles_where_an_unneeded_unit_is_forbidden() {
    assert_eq!(unit_literal_body(7), 7);
}
