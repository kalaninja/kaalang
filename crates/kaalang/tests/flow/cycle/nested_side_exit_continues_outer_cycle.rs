use kaalang::kaa;

/// The inner cycle leaves through a side exit straight into the next row. The
/// outer back edge starts below the inner boundary, which is wider than the
/// exit's own column.
#[kaa]
fn nested_side_exit_continues_outer_cycle(mut cells: u32) -> u32 {
    #[kaa::action("Pad nothing yet.")]
    let mut padded = || 0;

    #[kaa::cycle("Print every row.")]
    let done = loop {
        #[kaa::question("Is the table over?")]
        let (done, row) = |&cells| *cells == 0;

        #[kaa::cycle("Print the cells of the row.")]
        let printed = |row| loop {
            #[kaa::question("Is the cell wide?")]
            let (ready, narrow) = |&cells| *cells % 2 == 0;

            #[kaa::action("Pad the cell.")]
            let ready = |narrow, &mut padded| *padded += 1;

            #[kaa::action("Print the cell.")]
            let shown = |ready, &mut cells| *cells -= 1;

            #[kaa::question("Is the row unfinished?")]
            let (more, printed) = |shown, &cells| *cells % 3 > 0;

            |more| continue;
        };

        |printed| continue;
    };

    |done, padded| return padded;
}

#[test]
fn every_narrow_cell_is_padded() {
    assert_eq!(nested_side_exit_continues_outer_cycle(6), 3);
    assert_eq!(nested_side_exit_continues_outer_cycle(0), 0);
}
