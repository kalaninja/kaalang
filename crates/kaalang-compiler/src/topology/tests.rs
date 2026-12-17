use std::collections::BTreeSet;

use super::*;
use crate::{Built, tests::model};

fn drawn(source: &str) -> Topology {
    model(source).model.topology
}

fn collapsed(source: &str) -> Topology {
    let function = syn::parse_str(source).expect("the flow parses");
    crate::build_with_options(&function, &|_| true)
        .expect("the flow is valid")
        .topology
}

fn fixture(source: &str, flow: &str) -> Built {
    crate::tests::build(&crate::tests::fixture(source, flow)).expect("the fixture is valid")
}

/// Whether any chain of connections leads from one vertex to another.
fn reaches(topology: &Topology, from: Vertex, to: Vertex) -> bool {
    let mut frontier = vec![from];
    let mut seen = BTreeSet::from([from]);
    while let Some(vertex) = frontier.pop() {
        if vertex == to {
            return true;
        }
        for connection in topology.outgoing(vertex) {
            let next = connection.destination;
            if seen.insert(next) {
                frontier.push(next);
            }
        }
    }
    false
}

/// The wires that meet at one junction, as a consumer would display them.
fn merged(model: &Built, junction: usize) -> Vec<String> {
    model.model.topology.junctions[junction]
        .merges
        .iter()
        .map(|&merge| {
            model
                .analysis
                .flow
                .wire_name(&model.analysis.merges[merge].wire)
        })
        .collect()
}

#[test]
fn an_empty_unconditional_cycle_uses_only_its_entry_and_tail() {
    let topology = drawn(
        r#"
        fn example() -> usize {
            #[kaa::cycle("Repeat forever.")]
            loop {
                continue;
            };
        }
    "#,
    );
    let cycle = topology.cycles[0];
    assert_eq!(topology.nodes.len(), 1);
    assert_eq!(topology.nodes[0].id, NodeId::Start);
    assert_eq!(topology.junctions.len(), 2);
    assert_eq!(topology.cycle_boundaries[0].results, []);
    assert_eq!(
        topology.connections,
        [
            Connection {
                source: Source::Exit(ExitId::of(NodeId::Start)),
                destination: Destination::Junction(cycle.entry),
            },
            Connection {
                source: Source::Junction(cycle.entry),
                destination: Destination::Junction(cycle.tail),
            },
        ]
    );
    assert_eq!(
        topology.back_edges,
        [Connection {
            source: Source::Junction(cycle.tail),
            destination: Destination::Junction(cycle.entry),
        }]
    );
}

#[test]
fn a_fully_diverging_collapsed_cycle_has_no_normal_exit() {
    let topology = collapsed(
        r#"
        fn forever() -> ! {
            #[kaa::cycle("Never completes.")]
            loop {
                continue;
            };
        }
        "#,
    );
    let cycle = NodeId::Block(0);
    assert_eq!(topology.node(cycle).kind, NodeKind::Cycle);
    assert!(!topology.exits.iter().any(|exit| exit.id.node == cycle));
    assert!(topology.outgoing(Vertex::Node(cycle)).next().is_none());
}

#[test]
fn a_collapsed_cycle_omits_its_internal_choice_connections() {
    let function = crate::tests::fixture(
        include_str!("../../../kaalang/tests/flow/cycle/diverging_middle_branch.rs"),
        "diverging_middle_branch",
    );
    let topology = crate::build_with_options(&function, &|_| true)
        .expect("the collapsed cycle hides its internal choice")
        .topology;

    assert!(
        topology
            .nodes
            .iter()
            .all(|node| !matches!(node.kind, NodeKind::Select | NodeKind::Case))
    );
}

#[test]
fn nested_completing_cycles_reach_the_root_return() {
    let topology = drawn(
        r#"
        fn example(flag: bool) -> usize {
            #[kaa::cycle("Choose the result.")]
            let selected = |flag| loop {
                #[kaa::question("Flag?")]
                let (iterate_1, leave_1) = |flag| flag;
                #[kaa::action("Return two.")]
                let selected = |leave_1| 2;
                #[kaa::cycle("Produce one.")]
                let selected = |iterate_1| loop {
                    #[kaa::action("Return one.")]
                    let selected = || 1;
                };
            };
            |selected| return selected;
        }
        "#,
    );
    assert!(topology.cycles.is_empty());
    let end = topology
        .nodes
        .iter()
        .find(|node| node.kind == NodeKind::End)
        .expect("the returning flow has an end boundary")
        .id;
    for result in topology
        .cycle_boundaries
        .iter()
        .flat_map(|boundary| &boundary.results)
    {
        assert!(reaches(&topology, (*result).into(), Vertex::Node(end)));
    }
}

#[test]
fn an_inner_cycle_output_reaches_the_outer_iteration_tail() {
    let topology = drawn(
        r#"
        fn example(flag: bool) -> usize {
            #[kaa::cycle("Repeat the outer cycle.")]
            |flag| loop {
                #[kaa::cycle("Leave or repeat the inner cycle.")]
                let leave_2 = |flag| loop {
                    #[kaa::question("Flag?")]
                    let (iterate_2, leave_2) = |flag| flag;
                    |iterate_2| continue;
                };
                |leave_2| continue;
            };
        }
        "#,
    );
    let [outer, inner] = topology.cycles[..] else {
        panic!("both cycles repeat");
    };
    assert!(topology.connections.contains(&Connection {
        source: Source::Exit(ExitId {
            node: NodeId::Block(inner.header + 1),
            branch: Some(0),
        }),
        destination: Destination::Junction(inner.tail),
    }));
    let leave = ExitId {
        node: NodeId::Block(inner.header + 1),
        branch: Some(1),
    };
    assert!(topology.leaving(leave).any(|connection| reaches(
        &topology,
        connection.destination,
        Vertex::Junction(outer.tail)
    )));
}

#[test]
fn a_merged_cycle_output_reaches_the_enclosing_iteration_tail() {
    let model = model(
        r#"
        fn example(first: bool, second: bool) {
            #[kaa::cycle("Repeat the outer cycle.")]
            loop {
                #[kaa::cycle("Leave or repeat the inner cycle.")]
                let leave = loop {
                    #[kaa::question("Leave immediately?")]
                    let (leave, check) = |first| first;

                    #[kaa::question("Leave after checking?")]
                    let (leave, again) = |check, second| second;

                    |again| continue;
                };
                |leave| continue;
            };
        }
        "#,
    );
    let topology = &model.model.topology;
    let merge = (0..topology.junctions.len())
        .find(|&junction| merged(&model, junction) == ["leave"])
        .expect("the question outputs merge before the cycle result");
    assert_eq!(
        topology.cycle_boundaries[1].results,
        [Source::Junction(merge)]
    );
    assert!(topology.junctions[merge].is_cycle_result);
    assert!(reaches(
        topology,
        Vertex::Junction(merge),
        Vertex::Junction(topology.cycles[0].tail)
    ));
}

#[test]
fn work_after_a_merge_keeps_the_cycle_result_separate() {
    let model = model(
        r#"
        fn example(flag: bool) {
            #[kaa::cycle("Choose, then finish.")]
            let done = |flag| loop {
                #[kaa::question("Which route?")]
                let (done, other) = |flag| flag;
                #[kaa::action("Finish the other route.")]
                let done = |other| {};
                #[kaa::action("Finish after the merge.")]
                |done| {};
            };
            |done| return;
        }
        "#,
    );
    let topology = &model.model.topology;
    let merge = (0..topology.junctions.len())
        .find(|&junction| merged(&model, junction) == ["done"])
        .unwrap();
    let result = topology.cycle_boundaries[0].results[0];
    assert_eq!(result, Source::Exit(ExitId::of(NodeId::Block(3))));
    assert!(reaches(topology, Vertex::Junction(merge), result.into()));
}

#[test]
fn reduction_preserves_a_direct_branch_beside_a_longer_branch() {
    let topology = drawn(
        r#"
        fn example(condition: bool) -> u8 {
            #[kaa::question("Use the value directly?")]
            let (value, needs_work) = |condition| { condition };
            #[kaa::action("Prepare the other value.")]
            let value = |needs_work| { () };
            #[kaa::action("Use the merged value.")]
            let result = |value| { 1 };
            |result| return result;
        }
    "#,
    );
    for (branch, destination) in [
        (0, Destination::Junction(0)),
        (1, Destination::Node(NodeId::Block(1))),
    ] {
        let exit = ExitId {
            node: NodeId::Block(0),
            branch: Some(branch),
        };
        assert_eq!(
            topology.leaving(exit).copied().collect::<Vec<_>>(),
            [Connection {
                source: Source::Exit(exit),
                destination
            }]
        );
    }
    assert_eq!(topology.incoming(Vertex::Junction(0)).count(), 2);
    assert_eq!(topology.incoming(Vertex::Node(NodeId::Block(2))).count(), 1);
    assert!(topology.connections.contains(&Connection {
        source: Source::Junction(0),
        destination: Destination::Node(NodeId::Block(2)),
    }));
}

#[test]
fn every_node_and_exit_has_one_identity() {
    let topology = drawn(
        r#"
        fn example(r#type: u8, _spare: u8, _: u8) -> u8 {
            #[kaa::choice("Pick a case.")]
            #[kaa::case("Near.")]
            #[kaa::case("Far.")]
            let (near, far) = |r#type| { match r#type { 0 => 1, _ => 2 } };
            #[kaa::action("Split the near value.")]
            let (width, depth, _unused) = |near| { (near, near, ()) };
            #[kaa::action("Use both dimensions.")]
            let result = |&width, depth| { *width + depth };
            #[kaa::action("Use the far value.")]
            let result = |far| { far };
            |result| return result;
        }
    "#,
    );
    // Every named flow input is an output of start; the wildcard provides
    // nothing.
    assert_eq!(
        topology.exit(ExitId::of(NodeId::Start)).provides,
        [ProducerId::FlowInput(0), ProducerId::FlowInput(1)]
    );
    let distributor = ExitId::of(NodeId::Block(0));
    assert_eq!(topology.exit(distributor).provides, []);
    assert_eq!(topology.leaving(distributor).count(), 2);
    for branch in 0..2 {
        let case = NodeId::Case { choice: 0, branch };
        assert_eq!(
            topology.exit(ExitId::of(case)).provides,
            [ProducerId::BlockOutput {
                block: 0,
                output: branch
            }]
        );
        assert_eq!(
            topology
                .incoming(Vertex::Node(case))
                .copied()
                .collect::<Vec<_>>(),
            [Connection {
                source: Source::Exit(distributor),
                destination: Destination::Node(case),
            }]
        );
    }
    assert_eq!(
        topology
            .exits
            .iter()
            .map(|exit| exit.id)
            .collect::<BTreeSet<_>>()
            .len(),
        topology.exits.len()
    );
    assert_eq!(
        topology
            .nodes
            .iter()
            .map(|node| node.id)
            .collect::<BTreeSet<_>>()
            .len(),
        topology.nodes.len()
    );
    // End has no exit.
    assert!(
        !topology
            .exits
            .iter()
            .any(|exit| exit.id.node == NodeId::Block(5))
    );
}

#[test]
fn a_merge_written_above_a_question_reaches_it_first() {
    let model = fixture(
        include_str!("../../../kaalang/tests/flow/wire/a_branch_captures_a_merged_value.rs"),
        "a_branch_captures_a_merged_value",
    );
    let topology = &model.model.topology;
    let question = NodeId::Block(3);
    let connection = Connection {
        source: Source::Junction(0),
        destination: Destination::Node(question),
    };
    assert_eq!(merged(&model, 0), ["counted", "seen"]);
    assert_eq!(
        topology
            .incoming(Vertex::Node(question))
            .copied()
            .collect::<Vec<_>>(),
        [connection]
    );
    assert_eq!(
        topology
            .outgoing(Vertex::Junction(0))
            .copied()
            .collect::<Vec<_>>(),
        [connection]
    );
}

/// A question branch or a case exit has at most one connection,
/// however many blocks capture the merged wire: the alternatives meet at the
/// junction and the common segment leaves it.
#[test]
fn a_merged_wire_leaves_each_branch_exit_once() {
    let two_consumers = drawn(
        r#"
        fn example(condition: bool) -> u8 {
            #[kaa::question("Choose a value?")]
            let (yes, no) = |condition| { condition };
            #[kaa::action("Build the yes value.")]
            let value = |yes| { 1 };
            #[kaa::action("Build the no value.")]
            let value = |no| { 2 };
            #[kaa::action("Double the merged value.")]
            let doubled = |&value| { *value * 2 };
            #[kaa::action("Add both.")]
            let result = |value, doubled| { value + doubled };
            |result| return result;
        }
    "#,
    );
    let only_end = fixture(
        include_str!("../../../kaalang/tests/flow/question/run_question.rs"),
        "run_question",
    )
    .model
    .topology;

    // The consumers of the merged wire, including the end reached through a
    // structural return in the second flow.
    for (topology, consumers) in [
        (&two_consumers, &[NodeId::Block(3), NodeId::Block(4)][..]),
        (&only_end, &[NodeId::Block(4)][..]),
    ] {
        for exit in &topology.exits {
            assert!(
                topology.leaving(exit.id).count() <= 1,
                "{:?} leaves more than once",
                exit.id
            );
        }
        assert_eq!(
            topology
                .junctions
                .iter()
                .filter(|junction| !junction.merges.is_empty())
                .count(),
            1
        );
        assert_eq!(topology.incoming(Vertex::Junction(0)).count(), 2);
        // One common segment leaves the junction however many blocks capture
        // the wire; later consumers are reached through the first.
        assert_eq!(topology.outgoing(Vertex::Junction(0)).count(), 1);
        for &consumer in consumers {
            assert!(
                reaches(topology, Vertex::Junction(0), Vertex::Node(consumer)),
                "{consumer:?} is not reached from the junction"
            );
        }
    }
}

/// A branch output with no alternative producers keeps its exit's single
/// connection however many blocks capture it. The first consumer is reached
/// from the exit and the rest through that consumer, so nothing routes around
/// the branch, leaving one edge per exit after reduction.
#[test]
fn an_unmerged_branch_output_leaves_its_exit_once() {
    let topology = fixture(
        include_str!("../../../kaalang/tests/flow/wire/branch_output_captured_twice.rs"),
        "branch_output_captured_twice",
    )
    .model
    .topology;

    for exit in &topology.exits {
        assert!(
            topology.leaving(exit.id).count() <= 1,
            "{:?} leaves more than once",
            exit.id
        );
    }
    // Both captures of `yes` sit in the branch, the second below the first.
    assert!(reaches(
        &topology,
        Vertex::Node(NodeId::Block(1)),
        Vertex::Node(NodeId::Block(2))
    ));
}

/// A branch-local block written above a merge reaches the junction like the
/// producers do, without becoming one of them.
#[test]
fn a_branch_local_block_reaches_the_merge_it_precedes() {
    let model = fixture(
        include_str!("../../../kaalang/tests/flow/wire/local_work_before_a_wire_merge.rs"),
        "local_work_before_a_wire_merge",
    );
    // `selected` and `noted` arrive from the same two exits, so they share one
    // junction.
    assert_eq!(
        model
            .model
            .topology
            .junctions
            .iter()
            .filter(|junction| !junction.merges.is_empty())
            .count(),
        1
    );
    assert_eq!(merged(&model, 0), ["selected", "noted"]);

    for source in [NodeId::Block(1), NodeId::Block(2), NodeId::Block(3)] {
        assert!(
            reaches(
                &model.model.topology,
                Vertex::Node(source),
                Vertex::Junction(0)
            ),
            "{source:?} does not reach the junction"
        );
    }
}

/// A fixture's model with the cycle described as `collapsed` drawn as one node.
fn collapsing(source: &str, flow: &str, collapsed: &str) -> Built {
    crate::built(&crate::tests::fixture(source, flow), &|block| {
        block.description.as_deref() == Some(collapsed)
    })
    .expect("the view is drawn")
}

/// The descriptions of the cycles drawn with a boundary, then of those drawn
/// as one node.
fn cycle_views(model: &Built) -> (Vec<&str>, Vec<&str>) {
    let described = |header: usize| {
        model.analysis.flow.blocks[header]
            .description
            .as_deref()
            .expect("a cycle is described")
    };
    let boundaries = model.model.topology.cycle_boundaries.iter();
    let nodes = model
        .model
        .topology
        .nodes
        .iter()
        .filter_map(|node| match node.id {
            NodeId::Block(header) if node.kind == NodeKind::Cycle => Some(header),
            _ => None,
        });
    (
        boundaries
            .map(|boundary| described(boundary.header))
            .collect(),
        nodes.map(described).collect(),
    )
}

/// Whether nothing inside the cycle described as `cycle` draws a node of its
/// own.
fn hides_body(model: &Built, cycle: &str) -> bool {
    let blocks = &model.analysis.flow.blocks;
    let header = blocks
        .iter()
        .position(|block| block.description.as_deref() == Some(cycle))
        .expect("the cycle is in the flow");
    let body = header + 1..blocks[header].cycle_end.expect("a cycle owns a body");
    model.model.topology.nodes.iter().all(|node| match node.id {
        NodeId::Block(block) | NodeId::Case { choice: block, .. } => !body.contains(&block),
        NodeId::Start => true,
    })
}

const COLLECT_STEPS: &str = include_str!("../../../kaalang/tests/flow/cycle/collect_steps.rs");
const NESTED_CYCLES: &str = include_str!("../../../kaalang/tests/flow/cycle/nested_cycles.rs");

#[test]
fn a_collapsed_cycle_beside_an_expanded_one_draws_as_one_node() {
    let first = "Collect the first steps.";
    let model = collapsing(COLLECT_STEPS, "collect_steps", first);
    assert_eq!(
        cycle_views(&model),
        (vec!["Collect the second steps."], vec![first])
    );
    assert!(hides_body(&model, first));
}

#[test]
fn a_collapsed_cycle_inside_an_expanded_one_is_a_node_of_its_body() {
    let inner = "Advance the inner counter to the outer counter.";
    let model = collapsing(NESTED_CYCLES, "nested_cycles", inner);
    assert_eq!(
        cycle_views(&model),
        (vec!["Advance the outer counter to the limit."], vec![inner])
    );
    assert!(hides_body(&model, inner));
    let outer = &model.model.topology.cycle_boundaries[0];
    assert!(
        model
            .model
            .topology
            .nodes
            .iter()
            .any(|node| node.kind == NodeKind::Cycle
                && matches!(node.id, NodeId::Block(header) if outer.encloses(header)))
    );
}

/// The merge in the outer body completes before the outputs that turn into one
/// another after the cycle, also where the body's own cycle is one node.
#[test]
fn a_merge_fed_by_a_collapsed_cycle_completes_before_joined_outputs() {
    let source = r#"
        #[kaa]
        fn merge_in_the_body(wait: bool) {
            #[kaa::cycle("Outer.")]
            let (left, right) = loop {
                #[kaa::question("Wait?")]
                let (waits, ready) = |&wait| *wait;

                #[kaa::cycle("Inner.")]
                let ready = |waits| loop {
                    #[kaa::question("Over?")]
                    let (ready, again) = |&wait| !*wait;

                    |again| continue;
                };

                #[kaa::action("Common.")]
                let common = |ready| ();

                #[kaa::question("Which?")]
                let (left, right) = |common| true;
            };

            #[kaa::action("Turn.")]
            let left = |right| ();

            |left| return;
        }
    "#;
    let model = collapsing(source, "merge_in_the_body", "Inner.");
    assert_eq!(cycle_views(&model), (vec!["Outer."], vec!["Inner."]));
    let topology = &model.model.topology;
    let junction = (0..topology.junctions.len())
        .find(|&junction| merged(&model, junction) == ["ready"])
        .expect("the body has the merge");
    let common = model
        .analysis
        .flow
        .blocks
        .iter()
        .position(|block| block.description.as_deref() == Some("Common."))
        .expect("the flow has the block");
    assert_eq!(
        topology
            .outgoing(Vertex::Junction(junction))
            .copied()
            .collect::<Vec<_>>(),
        [Connection {
            source: Source::Junction(junction),
            destination: Destination::Node(NodeId::Block(common)),
        }]
    );
}

#[test]
fn a_collapsed_cycle_hides_the_cycles_inside_it() {
    let outer = "Advance the outer counter to the limit.";
    let model = collapsing(NESTED_CYCLES, "nested_cycles", outer);
    assert_eq!(cycle_views(&model), (Vec::new(), vec![outer]));
    assert!(hides_body(&model, outer));
}
