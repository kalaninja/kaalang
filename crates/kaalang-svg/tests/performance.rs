//! What rendering costs. Nothing else bounds layout and serialization, so a
//! routing change that doubled them would show up only as a slow test suite.

use std::time::{Duration, Instant};

use kaalang_compiler::SourceFile;
use kaalang_model::SourceType;
use kaalang_svg::{TypeCard, TypeOptions};
use kaalang_testing::{
    corpus::{self, Suite},
    performance::{ItemBudget, assert_pass_budget, assert_within},
    probes::accepted,
};

// Every timing below was measured on an Intel Core i7-12800H efficiency core at
// 1.8 GHz, with Turbo Boost disabled, the `performance` governor, and the
// `balanced` platform profile.

/// Per-diagram allowance over the ordinary flow corpus, whose median serial
/// pass took about 11.5 ms a diagram. A diagram is read from its source and
/// rendered, so its budget stands on its own.
const RENDER_FLOW_CORPUS_DIAGRAM_BUDGET: Duration = Duration::from_millis(25);
/// Per-diagram allowance over the stress flow corpus, whose median serial pass
/// took about 475 ms a diagram.
const RENDER_FLOW_CORPUS_STRESS_DIAGRAM_BUDGET: Duration = Duration::from_millis(1100);
/// One ordinary flow fixture diagram, against a typical median of about 10 ms
/// and a worst of about 72 ms.
const RENDER_FLOW_DIAGRAM_BUDGET: Duration = Duration::from_millis(150);
/// One stress-fixture flow diagram, against a worst median of about 910 ms.
const RENDER_FLOW_STRESS_DIAGRAM_BUDGET: Duration = Duration::from_millis(2100);

// Generated probes sit outside the fixture corpus.
/// One rendered generated probe, against a worst measured figure of about 7.2 s:
/// `4 cycles and 120 steps` expanded, some 250 blocks. The geometry costs about
/// twenty times the decision below it at that size. Only `cargo kaalang`
/// and the IDE page pay this; a macro expansion never renders.
const RENDER_GENERATED_FLOW_BUDGET: Duration = Duration::from_secs(16);

/// Per-diagram allowance over the type fixtures, whose median serial pass took
/// about 7 ms a diagram. A diagram is read from its source and rendered, as
/// the IDE page draws one on each edit.
const RENDER_TYPE_CORPUS_DIAGRAM_BUDGET: Duration = Duration::from_millis(15);
/// One type fixture diagram, against a typical median of about 5.5 ms and a
/// worst of about 27 ms.
const RENDER_TYPE_DIAGRAM_BUDGET: Duration = Duration::from_millis(60);

/// Reads the flow at `position` for the fixture target and renders it.
fn draw_flow(source: &str, position: usize, collapse_cycles: bool) -> Result<String, String> {
    let flow = SourceFile::parse(source, &corpus::TARGET)
        .and_then(|file| file.flow(position, &|_| collapse_cycles))
        .map_err(|error| error.to_string())?;
    kaalang_svg::render_flow(flow)
        .map(|(svg, _)| svg)
        .map_err(|error| error.to_string())
}

/// The path of every flow `source` declares for the fixture target, in the order
/// `SourceFile::flow` counts them.
fn flow_paths(source: &str) -> Vec<String> {
    let file = SourceFile::parse(source, &corpus::TARGET).expect("the source parses");
    kaalang_compiler::flows(file.items())
        .into_iter()
        .map(|flow| flow.path)
        .collect()
}

fn check_flow_corpus_budgets(suite: Suite, tier: &str, allowance: Duration, limit: Duration) {
    let diagrams = corpus::diagrams(suite);

    assert_pass_budget(
        &format!("flow renderer, {tier}"),
        "diagrams",
        &diagrams,
        allowance * u32::try_from(diagrams.len()).expect("the diagram count fits in u32"),
        |diagram| ItemBudget {
            name: diagram.to_string(),
            limit,
            report: matches!(suite, Suite::Stress),
        },
        |diagram| {
            draw_flow(&diagram.source, diagram.position, diagram.collapse_cycles)
                .unwrap_or_else(|error| panic!("{diagram}: {error}"));
        },
    );
}

#[test]
fn ordinary_flows_render() {
    check_flow_corpus_budgets(
        Suite::Ordinary,
        "ordinary",
        RENDER_FLOW_CORPUS_DIAGRAM_BUDGET,
        RENDER_FLOW_DIAGRAM_BUDGET,
    );
}

#[test]
fn stress_flows_render() {
    check_flow_corpus_budgets(
        Suite::Stress,
        "stress",
        RENDER_FLOW_CORPUS_STRESS_DIAGRAM_BUDGET,
        RENDER_FLOW_STRESS_DIAGRAM_BUDGET,
    );
}

/// Generated probes push depth and size beyond the fixture corpus to
/// expose growth in routing and label costs.
#[test]
fn generated_flows_render() {
    for (what, source, name) in accepted() {
        for collapse_cycles in [false, true] {
            let position = flow_paths(&source)
                .iter()
                .position(|listed| listed == name)
                .expect("the probe declares its flow");
            // No warm-up: at seconds a page fault is noise, not what it removes.
            let started = Instant::now();
            let drawn = draw_flow(&source, position, collapse_cycles);
            let elapsed = started.elapsed();
            drawn.unwrap_or_else(|error| panic!("{what} (collapsed={collapse_cycles}): {error}"));
            assert_within(
                &format!("generated flow probe: {what}, collapsed={collapse_cycles}"),
                RENDER_GENERATED_FLOW_BUDGET,
                elapsed,
            );
        }
    }
}

/// One type diagram of the type fixtures: the type at `focus` among those
/// its file declares, under the types of the file that name it.
struct TypeDiagram {
    name: String,
    source: String,
    focus: usize,
}

fn type_diagrams() -> Vec<TypeDiagram> {
    corpus::files(Suite::Ordinary)
        .into_iter()
        .filter(|(path, _)| path.components().any(|part| part.as_os_str() == "datatype"))
        .flat_map(|(path, source)| {
            let file = SourceFile::parse(&source, &corpus::TARGET).expect("the fixture parses");
            kaalang_compiler::type_items(file.items())
                .into_iter()
                .enumerate()
                .map(|(focus, (ty, _))| TypeDiagram {
                    name: format!("{}: {ty}", path.display()),
                    source: source.clone(),
                    focus,
                })
                .collect::<Vec<_>>()
        })
        .collect()
}

/// Reads every type of the diagram's file for the fixture target and renders
/// the focus under the types that name it, as `crates/kaalang/tests/diagrams.rs`
/// draws it.
fn draw_type(diagram: &TypeDiagram) -> String {
    let file = SourceFile::parse(&diagram.source, &corpus::TARGET).expect("the fixture parses");
    let types: Vec<SourceType> = kaalang_compiler::type_items(file.items())
        .into_iter()
        .map(|(path, _)| file.ty(&path).expect("the type reads"))
        .collect();
    let focus = &types[diagram.focus].path;
    let name = focus
        .rsplit("::")
        .next()
        .expect("a path has a last segment");
    let drawn: Vec<Vec<usize>> = types.iter().map(|ty| corpus::naming(ty, name)).collect();
    let card = |index: usize| TypeCard {
        ty: &types[index],
        header: &types[index].path,
        relationships: &drawn[index],
    };
    let incoming: Vec<TypeCard> = (0..types.len())
        .filter(|&index| index != diagram.focus && !drawn[index].is_empty())
        .map(card)
        .collect();
    let groups = vec![(); incoming.len()];
    kaalang_svg::render_type(
        &card(diagram.focus),
        &incoming,
        &groups,
        TypeOptions::default(),
    )
    .unwrap_or_else(|error| panic!("{}: {error}", diagram.name))
    .0
}

#[test]
fn types_render() {
    let diagrams = type_diagrams();
    assert_pass_budget(
        "type renderer",
        "diagrams",
        &diagrams,
        RENDER_TYPE_CORPUS_DIAGRAM_BUDGET
            * u32::try_from(diagrams.len()).expect("the diagram count fits in u32"),
        |diagram| ItemBudget {
            name: diagram.name.clone(),
            limit: RENDER_TYPE_DIAGRAM_BUDGET,
            report: false,
        },
        |diagram| {
            draw_type(diagram);
        },
    );
}
