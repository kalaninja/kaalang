use kaalang::kaa;

/// The second cycle leaves through an action that arrives at the for-end from
/// the side, below the back edges of both cycles.
#[kaa]
fn two_cycles_inside_for(mut shifts: u32, jobs: &[u32]) -> u32 {
    #[kaa::action("Start empty.")]
    let (mut charge, mut worked) = || (0, 0);

    #[kaa::cycle("Work every shift.")]
    let closed = loop {
        #[kaa::question("Any shift left?")]
        let (shift, closed) = |&shifts| *shifts > 0;

        #[kaa::cycle("Do every job.")]
        let finished = |shift, &jobs| {
            for job in *jobs {
                #[kaa::action("Read the job.")]
                let (started, need) = |job| ((), *job);

                #[kaa::cycle("Charge for the job.")]
                let charged = |started| loop {
                    #[kaa::question("Is the charge too low?")]
                    let (low, charged) = |&charge, &need| *charge < *need;

                    #[kaa::action("Charge a little.")]
                    let more = |low, &mut charge| *charge += 1;

                    |more| continue;
                };

                #[kaa::cycle("Work until the charge is gone.")]
                let _reported = |charged| loop {
                    #[kaa::question("Any charge left?")]
                    let (left, gone) = |&charge| *charge > 0;

                    #[kaa::action("Work a little.")]
                    let less = |left, &mut charge, &mut worked| {
                        *charge -= 1;
                        *worked += 1;
                    };

                    #[kaa::action("Report the job.")]
                    let _reported = |gone| ();

                    |less| continue;
                };
            }
        };

        #[kaa::action("End the shift.")]
        let ended = |finished, &mut shifts| *shifts -= 1;

        |ended| continue;
    };

    |closed, worked| return worked;
}

#[test]
fn every_job_is_worked_every_shift() {
    assert_eq!(two_cycles_inside_for(2, &[1, 0, 3]), 8);
    assert_eq!(two_cycles_inside_for(0, &[1]), 0);
}
