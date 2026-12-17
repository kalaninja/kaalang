//! What renderer-independent structural compaction costs.

use std::time::{Duration, Instant};

use kaalang_testing::{
    performance::assert_within,
    probes::{flow, nested_cycles},
};

// Every timing below was measured on an Intel Core i7-12800H efficiency core at
// 1.8 GHz, with Turbo Boost disabled, the `performance` governor, and the
// `balanced` platform profile.

/// The bound on building and compacting one generated probe, against a worst
/// measured figure of about 0.8 s.
const GENERATED_BUILD_AND_COMPACT_BUDGET: Duration = Duration::from_secs(3);
/// Measured at about 19 ms, and at about 184 ms when the steps after the cycle
/// rise one by one, which this bound has to catch.
const SERIAL_COMPACT_BUDGET: Duration = Duration::from_millis(120);

#[test]
fn a_serial_flow_compacts() {
    let mut model =
        kaalang_compiler::build(&flow(&nested_cycles(1, 40, false))).expect("the probe builds");
    let built = model.arrangement.clone();
    let mut measure = || {
        model.arrangement = built.clone();
        let started = Instant::now();
        kaalang_render::compact_arrangement(&mut model);
        started.elapsed()
    };
    assert_within(
        "generated serial probe",
        SERIAL_COMPACT_BUDGET,
        (0..3).map(|_| measure()).min().expect("three runs"),
    );
    let compacted = model.arrangement.clone();
    kaalang_render::compact_arrangement(&mut model);
    assert_eq!(
        model.arrangement, compacted,
        "compaction reached a fixed point"
    );
}

/// Too slow to sample like the corpus budgets, so it takes the fastest of three
/// runs, the one least disturbed by other load.
#[test]
fn a_nested_side_tail_flow_builds_and_compacts() {
    let function = flow(&nested_cycles(8, 40, true));
    let measure = || {
        let started = Instant::now();
        let mut model = kaalang_compiler::build(&function).expect("the probe builds");
        kaalang_render::compact_arrangement(&mut model);
        started.elapsed()
    };
    assert_within(
        "generated nested side tail probe",
        GENERATED_BUILD_AND_COMPACT_BUDGET,
        (0..3).map(|_| measure()).min().expect("three runs"),
    );
}
