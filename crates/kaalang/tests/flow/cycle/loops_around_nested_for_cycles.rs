use kaalang::kaa;

#[kaa]
fn loops_around_nested_for_cycles(rows: u32, cells: u32, limit: u32) -> u32 {
    #[kaa::action("Start with nothing printed.")]
    let (mut printed, mut asked) = || (0, 0);

    #[kaa::cycle("Print pages up to the limit.")]
    let finished = loop {
        #[kaa::question("Is another page needed?")]
        let (page, finished) = |&printed, limit| *printed < limit;

        #[kaa::cycle("Print the page twice.")]
        let page_done = |page| loop {
            #[kaa::question("Is another copy needed?")]
            let (copy, page_done) = |&mut asked| {
                *asked += 1;
                *asked % 3 != 0
            };

            #[kaa::cycle("Print every row.")]
            let copied = |copy, rows| {
                for _ in 0..rows {
                    #[kaa::cycle("Print every cell.")]
                    |cells| {
                        for _ in 0..cells {
                            #[kaa::action("Print the cell.")]
                            |&mut printed| *printed += 1;
                        }
                    };
                }
            };

            |copied| continue;
        };

        |page_done| continue;
    };

    |finished, printed| return printed;
}

#[test]
fn every_page_is_printed_twice_before_the_limit_is_checked() {
    assert_eq!(loops_around_nested_for_cycles(2, 3, 0), 0);
    assert_eq!(loops_around_nested_for_cycles(2, 3, 1), 12);
    assert_eq!(loops_around_nested_for_cycles(2, 3, 13), 24);
}
