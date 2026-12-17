use kaalang::kaa;

/// One branch reaches the merge through a cycle. The block below does not capture
/// the merged wire, yet both branches meet above it.
#[kaa]
fn merge_above_an_unrelated_block(hot: bool, mut degrees: u32) -> u32 {
    #[kaa::question("Is the oven hot?")]
    let (cooling, ready) = |hot| hot;

    #[kaa::cycle("Cool it down.")]
    let ready = |cooling| loop {
        #[kaa::question("Is it cool enough?")]
        let (ready, warm) = |&degrees| *degrees < 50;

        #[kaa::action("Wait a minute.")]
        let waited = |warm, &mut degrees| *degrees -= 10;

        |waited| continue;
    };

    #[kaa::action("Read the thermometer.")]
    let reading = |&degrees| *degrees;

    #[kaa::action("Open the door.")]
    let opened_at = |ready, reading| reading;

    |opened_at| return opened_at;
}

#[test]
fn a_hot_oven_cools_before_it_opens() {
    assert_eq!(merge_above_an_unrelated_block(true, 75), 45);
    assert_eq!(merge_above_an_unrelated_block(false, 20), 20);
}
