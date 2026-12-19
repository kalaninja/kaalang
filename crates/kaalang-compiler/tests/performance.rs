//! What this crate costs: analysis, topology projection, arrangement
//! construction and lowering to Rust.

use std::time::{Duration, Instant};

use kaalang_testing::{
    corpus::{self, Suite},
    performance::{ItemBudget, assert_pass_budget, assert_within},
    probes::{
        accepted, branching, branching_with_work, cyclic_branching_with_work, data_branching, flow,
        staged_branching_with_work,
    },
};
use syn::ItemFn;

struct Cost {
    /// Whether the construction found a conforming arrangement. A refusal is
    /// a potential worst case: it exhausts the conflict-guided search.
    accepted: bool,
    /// Projection, construction and its check: the diagram decision alone. The
    /// generated-probe bounds are stated over it, keeping analysis separate
    /// from a shape built to stress the decision.
    diagram: Duration,
}

fn cost(function: &ItemFn) -> Option<Cost> {
    let analyzed = kaalang_compiler::analyze(function).ok()?;

    let started = Instant::now();
    let mut accepted = true;
    for part in
        std::iter::once(&analyzed).chain(analyzed.stages.iter().map(|stage| &*stage.analysis))
    {
        let topology = kaalang_compiler::project(part, &|_| false);
        let built = kaalang_compiler::construct(part, &topology);
        if let Err(error) = &built {
            assert!(!error.to_string().contains("internal kaalang"), "{error}");
        }
        accepted &= built.is_ok();
    }
    let diagram = started.elapsed();

    Some(Cost { accepted, diagram })
}

// Every timing below was measured on an Intel Core i7-12800H efficiency core at
// 1.8 GHz, with Turbo Boost disabled, the `performance` governor, and the
// `balanced` platform profile.

/// Per-flow allowance over the ordinary corpus, whose median serial pass took
/// about 4.4 ms a flow.
const MODEL_CORPUS_FLOW_BUDGET: Duration = Duration::from_millis(10);
/// Per-flow allowance over the stress corpus, whose median serial pass took
/// about 150 ms a flow.
const MODEL_CORPUS_STRESS_FLOW_BUDGET: Duration = Duration::from_millis(300);
/// One ordinary fixture flow's model, against a typical median of about 3.5 ms
/// and a worst of about 19 ms.
const MODEL_FLOW_BUDGET: Duration = Duration::from_millis(50);
/// One stress-fixture flow's model, against a worst median of about 290 ms,
/// with twice that cost rounded up.
const MODEL_STRESS_FLOW_BUDGET: Duration = Duration::from_millis(600);

/// Per-flow allowance over the ordinary corpus, whose median serial pass took
/// about 6.4 ms a flow. Expansion rebuilds the model, so its budget is
/// separate.
const LOWERING_CORPUS_FLOW_BUDGET: Duration = Duration::from_millis(13);
/// Per-flow allowance over the stress corpus, whose median serial pass took
/// about 185 ms a flow.
const LOWERING_CORPUS_STRESS_FLOW_BUDGET: Duration = Duration::from_millis(400);
/// One ordinary fixture flow's lowering, against a typical median of about
/// 5.3 ms and a worst of about 24 ms.
const LOWERING_FLOW_BUDGET: Duration = Duration::from_millis(50);
/// One stress-fixture flow's lowering, against a worst median of about 340 ms,
/// with the same headroom as its model.
const LOWERING_STRESS_FLOW_BUDGET: Duration = Duration::from_millis(700);

// Generated probes sit outside the fixture corpus and exercise selected steps.
/// The bound on analysis alone for a generated probe, against a measured median
/// of about 47 ms for nine branching levels.
const GENERATED_ANALYSIS_BUDGET: Duration = Duration::from_millis(150);
/// Analysis of twelve branching levels, against a measured median of about
/// 81 ms. The 4096 possible executions remain factored during compilation.
const LARGE_GENERATED_ANALYSIS_BUDGET: Duration = Duration::from_millis(250);
/// Analysis of twenty branching levels, against a measured median of about
/// 1.07 s with branch work and older captures. That flow has over sixty million
/// executions; compilation keeps their exact conditions instead of listing them.
const SERIAL_ANALYSIS_BUDGET: Duration = Duration::from_millis(2500);
/// A repeating cycle with over 120 million finite histories, against a median
/// of about 1.9 s.
const CYCLIC_ANALYSIS_BUDGET: Duration = Duration::from_secs(4);
/// Preparation and a cycle stage each analyze their own histories, against a
/// median of about 4 s.
const STAGED_ANALYSIS_BUDGET: Duration = Duration::from_millis(8500);
/// The bound on the diagram decision for a generated probe, against a worst
/// measured figure of about 355 ms.
const GENERATED_DIAGRAM_DECISION_BUDGET: Duration = Duration::from_secs(3);
fn check_compiler_corpus_budgets(
    label: &str,
    suite: Suite,
    allowance: Duration,
    limit: Duration,
    run: impl Fn(&str, &ItemFn),
) {
    let flows = corpus::corpus(suite);
    corpus::assert_corpus_shape(&flows, suite);

    assert_pass_budget(
        label,
        "flows",
        &flows,
        allowance * u32::try_from(flows.len()).expect("the flow count fits in u32"),
        |(name, _, stress)| ItemBudget {
            name: name.clone(),
            limit,
            report: *stress,
        },
        |(name, function, _)| run(name, function),
    );
}

fn check_model_corpus_budgets(suite: Suite, tier: &str, allowance: Duration, limit: Duration) {
    check_compiler_corpus_budgets(
        &format!("model, {tier}"),
        suite,
        allowance,
        limit,
        |name, function| {
            let Some(cost) = cost(function) else {
                panic!("{name}: the fixture should parse")
            };
            assert!(
                cost.accepted,
                "{name}: the fixture should have an arrangement"
            );
        },
    );
}

#[test]
fn ordinary_flows_build_models() {
    check_model_corpus_budgets(
        Suite::Ordinary,
        "ordinary",
        MODEL_CORPUS_FLOW_BUDGET,
        MODEL_FLOW_BUDGET,
    );
}

#[test]
fn stress_flows_build_models() {
    check_model_corpus_budgets(
        Suite::Stress,
        "stress",
        MODEL_CORPUS_STRESS_FLOW_BUDGET,
        MODEL_STRESS_FLOW_BUDGET,
    );
}

fn check_lowering_corpus_budgets(suite: Suite, tier: &str, allowance: Duration, limit: Duration) {
    check_compiler_corpus_budgets(
        &format!("lowering, {tier}"),
        suite,
        allowance,
        limit,
        |name, function| {
            let function = function.clone();
            let lowered = kaalang_compiler::expand(function);
            lowered.unwrap_or_else(|error| panic!("{name}: {error}"));
        },
    );
}

/// What `#[kaa]` pays at every call site, and the only step a user waits
/// on while compiling.
#[test]
fn ordinary_flows_lower() {
    check_lowering_corpus_budgets(
        Suite::Ordinary,
        "ordinary",
        LOWERING_CORPUS_FLOW_BUDGET,
        LOWERING_FLOW_BUDGET,
    );
}

#[test]
fn stress_flows_lower() {
    check_lowering_corpus_budgets(
        Suite::Stress,
        "stress",
        LOWERING_CORPUS_STRESS_FLOW_BUDGET,
        LOWERING_STRESS_FLOW_BUDGET,
    );
}

/// Eight nested cycles, a few hundred blocks, and serial questions.
///
/// The cycle shapes reach 259 blocks but stay in the tens of summaries;
/// `branching` exercises factored choices. Larger chains have their own analysis
/// budget below.
#[test]
fn generated_flows_get_arrangements() {
    for (what, source, _) in accepted() {
        let function = flow(&source);
        // One warm-up run, for the same reason as the corpus budgets.
        let _ = cost(&function);
        let Some(measured) = cost(&function) else {
            panic!("the generated probe with {what} should parse")
        };
        assert!(
            measured.accepted,
            "the generated probe with {what} should have an arrangement"
        );
        assert_within(
            &format!("generated accepted probe: {what}"),
            GENERATED_DIAGRAM_DECISION_BUDGET,
            measured.diagram,
        );
    }
}

/// Analysis on its own, below the diagram decision. One more branching level
/// doubles the possible executions without requiring their enumeration.
#[test]
fn branching_flows_analyze() {
    for (name, source, budget) in [
        (
            "nine branching levels",
            branching(9),
            GENERATED_ANALYSIS_BUDGET,
        ),
        (
            "twelve branching levels",
            branching(12),
            LARGE_GENERATED_ANALYSIS_BUDGET,
        ),
        (
            "twenty branching levels",
            branching(20),
            SERIAL_ANALYSIS_BUDGET,
        ),
        (
            "twenty branching levels with data",
            data_branching(20),
            SERIAL_ANALYSIS_BUDGET,
        ),
        (
            "twenty branching levels with work and older captures",
            branching_with_work(20),
            SERIAL_ANALYSIS_BUDGET,
        ),
        (
            "twenty branching levels inside a repeating cycle",
            cyclic_branching_with_work(20),
            CYCLIC_ANALYSIS_BUDGET,
        ),
        (
            "twenty branching levels in preparation and a cycle stage",
            staged_branching_with_work(20),
            STAGED_ANALYSIS_BUDGET,
        ),
    ] {
        assert_pass_budget(
            &format!("analysis, {name}"),
            "probes",
            &[flow(&source)],
            budget,
            |_| ItemBudget {
                name: name.to_owned(),
                limit: budget,
                report: false,
            },
            |function| {
                kaalang_compiler::analyze(function)
                    .unwrap_or_else(|error| panic!("{name}: {error}"));
            },
        );
    }
}
