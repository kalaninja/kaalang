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
/// measured figure of about 1.4 s.
const GENERATED_BUILD_AND_COMPACT_BUDGET: Duration = Duration::from_secs(3);

/// A serial flow leaves compaction almost nothing to do, so the check is that a
/// second pass finds nothing the first one left.
#[test]
fn a_generated_serial_probe_compacts_inside_its_budget() {
    let mut model =
        kaalang_compiler::build(&flow(&nested_cycles(1, 40, false))).expect("the probe builds");
    let started = Instant::now();
    kaalang_render::compact_arrangement(&mut model);
    assert_within(
        "generated serial probe",
        GENERATED_BUILD_AND_COMPACT_BUDGET,
        started.elapsed(),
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
fn a_generated_nested_side_tail_probe_builds_and_compacts_inside_its_budget() {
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
