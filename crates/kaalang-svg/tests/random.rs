use std::{
    sync::{
        atomic::{AtomicU64, Ordering},
        mpsc,
    },
    thread,
    time::Duration,
};

use kaalang_compiler::{CfgSet, SourceFile};
use kaalang_testing::random;

const FLOWS: u64 = 10_000;
/// The bound on one flow, both views drawn while every core draws another:
/// the slowest take about a second alone.
const LIMIT: Duration = Duration::from_secs(10);

/// Why the flow of `seed` does not compile and draw, as every random flow must.
fn failure(seed: u64) -> Option<String> {
    let source = random::flow(seed);
    let file = SourceFile::parse(&source, CfgSet::EMPTY).expect("a random flow parses");
    [false, true].into_iter().find_map(|collapsed| {
        let failed = match file.flow(0, &|_| collapsed) {
            Ok(flow) => kaalang_svg::render_flow(flow, kaalang_svg::Look::default())
                .err()?
                .to_string(),
            Err(refused) => refused.to_string(),
        };
        Some(format!(
            "seed {seed}, collapsed {collapsed}: {failed}\n{source}"
        ))
    })
}

/// [`failure`] on a thread of its own, so that a panic or a flow over the limit
/// still names its seed. A flow over the limit keeps its thread busy, so the
/// first one hands out no more seeds.
fn guarded_failure(seed: u64, next: &AtomicU64) -> Option<String> {
    let (done, result) = mpsc::channel();
    thread::Builder::new()
        .name(format!("seed {seed}"))
        .spawn(move || done.send(failure(seed)))
        .expect("a thread starts");
    result.recv_timeout(LIMIT).unwrap_or_else(|error| {
        let what = match error {
            mpsc::RecvTimeoutError::Timeout => {
                next.store(FLOWS, Ordering::Relaxed);
                format!("is not done in {LIMIT:?}")
            }
            mpsc::RecvTimeoutError::Disconnected => "panics".to_owned(),
        };
        Some(format!("seed {seed} {what}\n{}", random::flow(seed)))
    })
}

#[test]
#[ignore = "random flows; run it with `just rust test-random`"]
fn every_random_flow_compiles_and_draws() {
    let next = AtomicU64::new(0);
    let take = || {
        std::iter::from_fn(|| Some(next.fetch_add(1, Ordering::Relaxed)))
            .take_while(|&seed| seed < FLOWS)
            .filter_map(|seed| guarded_failure(seed, &next))
            .collect::<Vec<_>>()
    };
    let failures = thread::scope(|scope| {
        let workers = (0..thread::available_parallelism().map_or(1, usize::from))
            .map(|_| scope.spawn(take))
            .collect::<Vec<_>>();
        workers
            .into_iter()
            .flat_map(|worker| worker.join().expect("every failure is collected"))
            .collect::<Vec<_>>()
    });
    assert!(
        failures.is_empty(),
        "{} of {FLOWS} random flows failed:\n\n{}",
        failures.len(),
        failures.join("\n")
    );
}
