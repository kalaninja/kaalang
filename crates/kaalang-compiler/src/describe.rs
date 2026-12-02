//! Reports a refused construction, naming the parts of a topology the way the
//! author wrote them, so a diagnostic points at a block description or a cycle
//! rather than at an internal identifier.

use kaalang_arrange::{Climb, Reason, Refusal};
use proc_macro2::Span;
use syn::Error;

use crate::{
    BlockKind,
    model::{Flow, FlowKind, WireMerge},
    topology::{ExitId, NodeId, Source, Topology, Vertex},
};

/// The error one refused construction reports.
pub(crate) fn refusal(
    flow: &Flow,
    merges: &[WireMerge],
    topology: &Topology,
    refusal: Refusal,
) -> Error {
    match refusal {
        Refusal::Internal(reason) => Error::new(
            flow.end_span(),
            format!("internal kaalang construction error: {reason}"),
        ),
        Refusal::Impossible(reason) => Error::new(
            reason_span(flow, topology, reason),
            format!(
                "could not construct a diagram: {}",
                message(flow, merges, topology, reason)
            ),
        ),
    }
}

/// The span to report one reason at: the block the blamed route leaves, the
/// cycle to blame, or the deepest vertex the sweep reached.
fn reason_span(flow: &Flow, topology: &Topology, reason: Reason) -> Span {
    match reason {
        Reason::OutputsOutOfOrder { header } => flow.blocks[header].span,
        Reason::RunsAcross { connection, .. }
        | Reason::RunsAcrossBothEnds { connection, .. }
        | Reason::SharesRow { connection }
        | Reason::Crosses { connection, .. } => vertex_span(
            flow,
            topology,
            Vertex::from(topology.connections[connection].source),
        ),
        Reason::BackEdge { cycle, .. } => flow.blocks[topology.cycles[cycle].header].span,
        Reason::Exhausted { vertex } => vertex_span(flow, topology, vertex),
        Reason::Unarrangeable => flow.end_span(),
    }
}

fn message(flow: &Flow, merges: &[WireMerge], topology: &Topology, reason: Reason) -> String {
    let route = |index| connection(flow, merges, topology, index);
    match reason {
        Reason::OutputsOutOfOrder { header } => format!(
            "the outputs of {} cannot leave it in declaration order",
            cycle_name(flow, header)
        ),
        Reason::RunsAcross { connection, other } => format!(
            "{} runs across {}, which passes through the same row",
            route(connection),
            route(other)
        ),
        Reason::RunsAcrossBothEnds { connection, other } => format!(
            "{} runs across both ends of {} in one row",
            route(connection),
            route(other)
        ),
        Reason::SharesRow { connection } => format!(
            "{} cannot share a row with the routes it meets there",
            route(connection)
        ),
        Reason::Crosses { connection, other } => {
            format!("{} crosses {}", route(connection), route(other))
        }
        Reason::BackEdge { cycle, side, climb } => {
            let side = match side {
                kaalang_model::Side::Left => "left",
                kaalang_model::Side::Right => "right",
            };
            let blocked = match climb {
                Climb::Inside => "it would climb inside the body it leaves".to_owned(),
                Climb::Crosses(other) => format!("it would cross {}", route(other)),
                Climb::CrossesNested => {
                    "it would cross the iteration back edge of a nested cycle".to_owned()
                }
            };
            format!(
                "the iteration back edge of {} cannot climb the {side} side of its body: {blocked}; reorder the branches so the routes that repeat the body sit at one edge",
                cycle_name(flow, topology.cycles[cycle].header)
            )
        }
        Reason::Exhausted { vertex } => format!(
            "its routes and column constraints have no conforming arrangement; the exhaustive search reached {} before exhausting its alternatives",
            self::vertex(flow, merges, topology, vertex)
        ),
        Reason::Unarrangeable => "its connections cannot be arranged without a crossing".to_owned(),
    }
}

/// The span to report one vertex at: the block it draws, or the cycle whose
/// entry or tail it is.
fn vertex_span(flow: &Flow, topology: &Topology, vertex: Vertex) -> Span {
    match vertex {
        Vertex::Node(NodeId::Block(block) | NodeId::Case { choice: block, .. }) => {
            flow.blocks[block].span
        }
        Vertex::Junction(junction) => topology
            .cycles
            .iter()
            .find(|cycle| cycle.tail == junction || cycle.entry == junction)
            .map_or_else(|| flow.end_span(), |cycle| flow.blocks[cycle.header].span),
        Vertex::Node(NodeId::Start) => flow.end_span(),
    }
}

/// One connection, named by the ends it joins.
fn connection(flow: &Flow, merges: &[WireMerge], topology: &Topology, connection: usize) -> String {
    let wire = topology.connections[connection];
    let branch = match wire.source {
        Source::Exit(ExitId {
            node: NodeId::Block(block),
            branch: Some(branch),
        }) => flow.blocks[block]
            .question_branches
            .get(branch)
            .and_then(|answer| answer.description.clone())
            .map_or_else(
                || format!(" answer {}", branch + 1),
                |text| format!(" `{text}`"),
            ),
        _ => String::new(),
    };
    format!(
        "the route from {from}{branch} to {to}",
        from = vertex(flow, merges, topology, Vertex::from(wire.source)),
        to = vertex(flow, merges, topology, wire.destination),
    )
}

/// One vertex, named by the block or the structure it draws.
fn vertex(flow: &Flow, merges: &[WireMerge], topology: &Topology, vertex: Vertex) -> String {
    match vertex {
        Vertex::Node(NodeId::Start) => match &flow.kind {
            FlowKind::Stage { entry, .. } => format!("the stage entry `{}`", flow.wire_name(entry)),
            FlowKind::Plain | FlowKind::Preparation => "the start of the flow".to_owned(),
        },
        Vertex::Node(NodeId::Block(block)) => block_name(flow, block),
        Vertex::Node(NodeId::Case { choice, branch }) => flow.blocks[choice]
            .case_descriptions
            .get(branch)
            .map_or_else(
                || format!("case {} of {}", branch + 1, block_name(flow, choice)),
                |text| format!("case `{text}`"),
            ),
        Vertex::Junction(junction) => junction_name(flow, merges, topology, junction),
    }
}

/// One cycle, named by its authored description.
fn cycle_name(flow: &Flow, header: usize) -> String {
    flow.blocks[header].description.as_deref().map_or_else(
        || "this cycle".to_owned(),
        |text| format!("the cycle `{text}`"),
    )
}

fn block_name(flow: &Flow, block: usize) -> String {
    let declaration = &flow.blocks[block];
    // A for cycle's hidden choice and continue draw as its for-entry and for-end.
    if let Some(header) = declaration
        .parent
        .filter(|_| flow.takes_next_item(block) || flow.ends_iteration(block))
    {
        let part = if flow.takes_next_item(block) {
            "for-entry"
        } else {
            "for-end"
        };
        return flow.blocks[header].description.as_deref().map_or_else(
            || format!("the {part} of this cycle"),
            |text| format!("the {part} `{text}`"),
        );
    }
    if declaration.transition_target.is_some() {
        return format!(
            "the stage transition `{}`",
            flow.wire_name(&declaration.inputs[0].ident)
        );
    }
    match (&declaration.description, declaration.kind) {
        (Some(text), _) => format!("`{text}`"),
        (None, BlockKind::Cycle) => cycle_name(flow, block),
        (None, BlockKind::Call) => format!("the call `{}`", flow.blocks[block].callee()),
        (None, BlockKind::Export) => {
            let header = declaration
                .export_target
                .expect("a boundary consumer has a cycle");
            let output = &flow.blocks[header]
                .output_binding(flow.exported_output(block))
                .ident;
            format!("the export of `{output}`")
        }
        (None, BlockKind::Continue) => "a continue".to_owned(),
        (None, BlockKind::End) => "the end of the flow".to_owned(),
        (None, _) => format!("the block at position {}", block + 1),
    }
}

fn junction_name(
    flow: &Flow,
    merges: &[WireMerge],
    topology: &Topology,
    junction: usize,
) -> String {
    if let Some(cycle) = topology
        .cycles
        .iter()
        .find(|cycle| cycle.tail == junction || cycle.entry == junction)
    {
        let part = if cycle.tail == junction {
            "the iteration tail"
        } else {
            "the entry"
        };
        return format!("{part} of {}", cycle_name(flow, cycle.header));
    }
    // Several iteration endings of a for cycle meet here before its for-end.
    if let Some(boundary) = topology.cycle_boundaries.iter().find(|boundary| {
        boundary
            .caps
            .is_some_and(|caps| caps.rail == Some(junction))
    }) {
        return format!(
            "the iteration tail of {}",
            cycle_name(flow, boundary.header)
        );
    }
    let junction = &topology.junctions[junction];
    if junction.is_cycle_result {
        return "a cycle result".to_owned();
    }
    let wires = junction
        .merges
        .iter()
        .map(|&merge| flow.wire_name(&merges[merge].wire))
        .collect::<Vec<_>>();
    if wires.is_empty() {
        "a structural junction".to_owned()
    } else {
        format!("the `{}` merge", wires.join("` and `"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn structural_junctions_use_their_authored_roles() {
        let source = r#"
            fn example(value: u8) -> u8 {
                #[kaa::cycle("Choose the result.")]
                let result = |value| loop {
                    #[kaa::question("Keep the value?")]
                    let (keep, zero) = |value| value > 1;
                    #[kaa::action("Keep it.")]
                    let result = |keep, value| value;
                    #[kaa::action("Use zero.")]
                    let result = |zero| 0;
                };
                |result| return result;
            }
        "#;
        let model = crate::tests::model(source);
        let name = |predicate: fn(&crate::topology::Junction) -> bool| {
            let index = model.topology.junctions.iter().position(predicate).unwrap();
            junction_name(
                &model.analysis.flow,
                &model.analysis.merges,
                &model.topology,
                index,
            )
        };
        assert_eq!(name(|junction| junction.is_cycle_result), "a cycle result");

        let mut topology = model.topology.clone();
        topology
            .junctions
            .push(crate::topology::Junction::default());
        assert_eq!(
            junction_name(
                &model.analysis.flow,
                &model.analysis.merges,
                &topology,
                topology.junctions.len() - 1,
            ),
            "a structural junction"
        );
    }

    #[test]
    fn undescribed_calls_are_told_apart_by_the_functions_they_run() {
        let source = r"
            fn example(value: u8) -> u8 {
                #[kaa::call]
                let halved = |value| math::halve(value);

                #[kaa::call]
                let end = |halved| math::square(halved);

                |end| return end;
            }
        ";
        let model = crate::tests::model(source);
        assert_eq!(
            block_name(&model.analysis.flow, 0),
            "the call `math::halve`"
        );
        assert_eq!(
            block_name(&model.analysis.flow, 1),
            "the call `math::square`"
        );
    }

    #[test]
    fn diagnostics_name_a_for_cycles_entry_end_and_tail() {
        let model = crate::tests::build(&crate::tests::fixture(
            include_str!("../../kaalang/tests/flow/cycle/for_merged_question.rs"),
            "for_merged_question",
        ))
        .expect("the fixture is valid");
        let name = |part| {
            vertex(
                &model.analysis.flow,
                &model.analysis.merges,
                &model.topology,
                part,
            )
        };
        let caps = model.topology.cycle_boundaries[0]
            .caps
            .expect("a for cycle draws caps");
        let (entry, end) = (caps.top, caps.bottom);
        assert_eq!(
            name(Vertex::Node(entry)),
            "the for-entry `Add the even values.`"
        );
        assert_eq!(
            name(Vertex::Node(end)),
            "the for-end `Add the even values.`"
        );
        let tail = model
            .topology
            .incoming(Vertex::Node(end))
            .find_map(|edge| match edge.source {
                Source::Junction(junction) => Some(Vertex::Junction(junction)),
                Source::Exit(_) => None,
            })
            .expect("both routes meet before the for-end");
        assert_eq!(
            name(tail),
            "the iteration tail of the cycle `Add the even values.`"
        );
    }

    #[test]
    fn diagnostics_name_a_stage_entry_and_transition() {
        let model = crate::tests::model(
            "fn probe(seed: u32) -> u32 {
                #[kaa::action(\"Enter the stage.\")]
                let go = || {};
                #[kaa::stage(\"Forward the seed.\")]
                let finish = |go| {
                    #[kaa::action(\"Leave.\")]
                    let finish = || ();
                };
                #[kaa::stage(\"Return the seed.\")]
                |finish| {
                    |seed| return seed;
                };
            }",
        );
        let stage = &model.stages[0];
        let name = |part| {
            vertex(
                &stage.analysis.flow,
                &stage.analysis.merges,
                &stage.topology,
                part,
            )
        };
        assert_eq!(name(Vertex::Node(NodeId::Start)), "the stage entry `go`");
        let transition = stage
            .topology
            .nodes
            .iter()
            .find(|node| node.kind == crate::topology::NodeKind::StageTransition)
            .expect("the stage hands over to the next one");
        assert_eq!(
            name(Vertex::Node(transition.id)),
            "the stage transition `finish`"
        );
    }
}
