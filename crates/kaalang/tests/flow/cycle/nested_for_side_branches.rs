use kaalang::kaa;

#[kaa]
fn nested_for_side_branches(ticks: &[u32], lanes: &[u32]) -> u32 {
    #[kaa::action("Start with nothing queued.")]
    let mut queued = || 0;

    #[kaa::cycle("Run every tick.")]
    |ticks| {
        for tick in ticks {
            #[kaa::cycle("Check every lane.")]
            |lanes| {
                for lane in lanes {
                    #[kaa::question("Does the lane submit on this tick?")]
                    let (arrival, _checked) = |tick, lane| *tick % *lane == 0;

                    #[kaa::question("Is there room?")]
                    let (admitted, _checked) = |arrival, &queued| *queued < 4;

                    #[kaa::action("Queue a job.")]
                    let _checked = |admitted, &mut queued| *queued += 1;
                }
            };

            #[kaa::question("Is the worker paused?")]
            #[kaa::no("NO")]
            #[kaa::yes("YES")]
            let (running, paused) = |tick| *tick % 5 == 0;

            #[kaa::action("Wait out the pause.")]
            let _ticked = |paused| ();

            #[kaa::question("Is a job queued?")]
            let (ready, _ticked) = |running, &queued| *queued > 0;

            #[kaa::action("Finish a job.")]
            let _ticked = |ready, &mut queued| *queued -= 1;
        }
    };

    |queued| return queued;
}

#[test]
fn an_inner_for_cycle_queues_what_the_outer_body_finishes() {
    assert_eq!(nested_for_side_branches(&[], &[2]), 0);
    assert_eq!(nested_for_side_branches(&[1, 2, 3, 4, 5, 6], &[2, 3]), 1);
}
