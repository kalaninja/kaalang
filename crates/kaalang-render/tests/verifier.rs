use kaalang_arrange::ArrangementChecks;
use kaalang_model::{Arrangement, RunLine, SemanticModel, topology::Vertex};
use kaalang_render::ArrangementVerifier;

/// One action between the flow's start and end: the smallest arrangement a
/// reference can be removed from.
const SERIAL_PROBE: &str = "fn probe(value: u8) -> u8 {
    #[kaa::action(\"Keep the value.\")]
    let kept = |value| value;
    |kept| return kept;
}";

fn model(source: &str) -> SemanticModel {
    kaalang_compiler::build(&kaalang_testing::function(source).expect("the flow parses"))
        .expect("the flow has an arrangement")
}

fn fixture(source: &str, name: &str) -> SemanticModel {
    kaalang_compiler::build(&kaalang_testing::corpus::flow_named(source, name))
        .expect("the fixture has an arrangement")
}

/// Why the verifier rejects the compacted arrangement of the fixture flow
/// `name` once `mutate` changes it; unchanged, the arrangement passes.
fn rejection(source: &str, name: &str, mutate: impl FnOnce(&mut Arrangement)) -> String {
    let mut model = fixture(source, name);
    kaalang_render::compact_arrangement(&mut model);
    let verifier = ArrangementVerifier::new(&model.flow, &model.topology);
    verifier
        .normalize(model.arrangement.clone())
        .expect("the compacted arrangement passes");
    let mut broken = model.arrangement.clone();
    mutate(&mut broken);
    verifier
        .normalize(broken)
        .expect_err("the changed arrangement is rejected")
}

#[test]
fn the_public_verifier_rejects_missing_and_invalid_references() {
    let model = model(SERIAL_PROBE);
    let verifier = ArrangementVerifier::new(&model.flow, &model.topology);
    verifier.normalize(model.arrangement.clone()).unwrap();

    let vertex = model.topology.vertices[0];
    let mut missing = model.arrangement.clone();
    missing.rank.remove(&vertex);
    assert!(verifier.normalize(missing).is_err());

    let mut invalid = model.arrangement.clone();
    let rank = invalid.rank.remove(&vertex).unwrap();
    invalid.rank.insert(Vertex::Junction(usize::MAX), rank);
    assert!(verifier.normalize(invalid).is_err());
}

#[test]
fn the_public_verifier_rejects_broken_order() {
    let model = model(SERIAL_PROBE);
    let verifier = ArrangementVerifier::new(&model.flow, &model.topology);
    let mut broken = model.arrangement.clone();
    let deepest = broken
        .rank
        .iter()
        .max_by_key(|(_, rank)| **rank)
        .map(|(vertex, _)| *vertex)
        .unwrap();
    broken.rank.insert(deepest, 0);
    assert!(verifier.normalize(broken).is_err());
}

#[test]
fn the_public_verifier_rejects_overflowing_coordinates() {
    let model = model(SERIAL_PROBE);
    let verifier = ArrangementVerifier::new(&model.flow, &model.topology);
    let mut broken = model.arrangement.clone();
    let start = Vertex::Node(kaalang_model::topology::NodeId::Start);
    broken.column.insert(start, 1);
    *broken.exit_offset.values_mut().next().unwrap() = i32::MAX;
    assert!(
        ArrangementChecks::new(&model.flow, &model.topology)
            .verify(&broken)
            .is_err()
    );
    assert!(verifier.normalize(broken).is_err());
}

#[test]
fn the_public_verifier_rejects_an_overflowing_contour_lane() {
    let source = kaalang_testing::shapes::cycle_routes(&["repeat", "leave"]);
    let model = model(&source);
    let verifier = ArrangementVerifier::new(&model.flow, &model.topology);
    let mut broken = model.arrangement.clone();
    broken.contours[0].lane = i32::MAX as usize;
    assert!(
        ArrangementChecks::new(&model.flow, &model.topology)
            .verify(&broken)
            .is_err()
    );
    assert!(verifier.normalize(broken).is_err());
}

#[test]
fn the_public_verifiers_reject_unrepresentable_grid_spacing() {
    let source = kaalang_testing::shapes::cycle_routes(&["repeat", "leave"]);
    let model = model(&source);
    let checks = ArrangementChecks::new(&model.flow, &model.topology);
    let verifier = ArrangementVerifier::new(&model.flow, &model.topology);
    let mutations: [fn(&mut Arrangement); 3] = [
        |built| built.gap_lanes[0] = usize::MAX,
        |built| built.gap_lanes[0] = (i32::MAX - 2) as usize,
        |built| built.contours[0].column = i32::MAX,
    ];
    for mutate in mutations {
        let mut broken = model.arrangement.clone();
        mutate(&mut broken);
        assert!(checks.verify(&broken).is_err());
        assert!(verifier.normalize(broken).is_err());
    }
}

#[test]
fn the_public_verifier_rejects_a_crossed_corridor() {
    let reason = rejection(
        include_str!("../../kaalang/tests/flow/wire/blocked_terminal_crossing.rs"),
        "blocked_terminal_crossing",
        |crossed| {
            crossed.routes[10].runs[0].line = RunLine::Rank(0);
            crossed.routes[10].runs[0].enter = 1;
            crossed.routes[10].runs[0].exit = -1;
        },
    );
    assert!(reason.contains("passes through"), "{reason}");
}

#[test]
fn the_public_verifier_rejects_overlapping_sibling_cycles() {
    let reason = rejection(
        include_str!("../../kaalang/tests/flow/cycle/cycle_on_each_branch.rs"),
        "cycle_on_each_branch",
        |moved| moved.contours[0].column += 1,
    );
    assert!(reason.contains("boundaries of the cycles"), "{reason}");
}

#[test]
fn the_public_verifier_rejects_a_cycle_enclosing_a_vertex_it_does_not_own() {
    let reason = rejection(
        include_str!("../../kaalang/tests/flow/cycle/conditional_nested_cycle.rs"),
        "conditional_nested_cycle",
        |raised| raised.routes[3].runs[0].line = RunLine::Rank(0),
    );
    assert!(reason.contains("encloses"), "{reason}");
}

#[test]
fn the_public_verifier_rejects_a_foreign_route_crossing_a_cycle() {
    let reason = rejection(
        include_str!("../../kaalang/tests/flow/cycle/conditional_nested_cycle.rs"),
        "conditional_nested_cycle",
        |crossed| crossed.routes[3].runs[0].enter -= 3,
    );
    assert!(reason.contains("is crossed by"), "{reason}");
}

#[test]
fn the_public_verifier_rejects_a_back_edge_entering_another_cycle() {
    let reason = rejection(
        include_str!("../../kaalang/tests/flow/cycle/empty_trailing_cycle.rs"),
        "empty_trailing_cycle",
        |moved| moved.contours[0].column -= 3,
    );
    assert!(reason.contains("enters the boundary"), "{reason}");
}

#[test]
fn a_lifted_completion_is_a_renderer_exception_not_a_construction_result() {
    let mut model = fixture(
        include_str!("../../kaalang/tests/flow/cycle/collect_steps.rs"),
        "collect_steps",
    );
    kaalang_render::compact_arrangement(&mut model);

    ArrangementVerifier::new(&model.flow, &model.topology)
        .normalize(model.arrangement.clone())
        .unwrap();
    let reason = ArrangementChecks::new(&model.flow, &model.topology)
        .verify(&model.arrangement)
        .expect_err("construction keeps strict placement precedence");
    assert!(reason.contains("placement precedence"), "{reason}");
}
