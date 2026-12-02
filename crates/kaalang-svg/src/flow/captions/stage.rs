use std::collections::BTreeSet;

use kaalang_compiler::SemanticModel;
use kaalang_model::topology::{ExitId, NodeId};

use super::{Captions, NamedWires, derive_with_parameters, handed_over, provided};
use crate::text::RichText;

/// Reuses ordinary captions, then resolves stage labels from their destinations.
/// `root` is the whole flow's model and `part` the local flow `model` draws.
pub(crate) fn derive_stage(
    model: &SemanticModel,
    root: &SemanticModel,
    part: Option<usize>,
    start: &str,
    return_type: &str,
) -> Captions {
    let stages = &root.flow.stages;
    let mut parameters = root.flow.parameters.clone();
    if let Some(index) = part {
        parameters = model
            .flow
            .flow_inputs
            .iter()
            .map(|wire| {
                if *wire == stages[index].entry {
                    wire.clone()
                } else {
                    provided(
                        &root.flow,
                        &parameters,
                        root.flow
                            .producer(wire)
                            .expect("a stage's outer wire has a preparation producer"),
                    )
                }
            })
            .collect();
    }
    let mut captions =
        derive_with_parameters(model, &root.analysis, part, start, return_type, &parameters);
    if let Some(index) = part {
        captions.label.insert(
            NodeId::Start,
            RichText::markdown(&stages[index].description),
        );
        captions
            .handover
            .insert(ExitId::of(NodeId::Start), NamedWires::default());
        if root.stages.iter().enumerate().any(|(from, stage)| {
            stage
                .flow
                .blocks
                .iter()
                .any(|block| block.transition_target == Some(index) && index <= from)
        }) {
            captions.back_marker.insert(NodeId::Start);
        }
    }
    for (block, statement) in model.flow.blocks.iter().enumerate() {
        let Some(target) = statement.transition_target else {
            continue;
        };
        let node = NodeId::Block(block);
        captions
            .label
            .insert(node, RichText::markdown(&stages[target].description));
        captions.capture.insert(node, Vec::new());
        captions.capture_label.insert(node, NamedWires::default());
        if part.is_some_and(|from| target <= from) {
            captions.back_marker.insert(node);
        }
    }
    let flow = &model.flow;
    let signals = flow
        .blocks
        .iter()
        .filter(|block| block.transition_target.is_some())
        .flat_map(|block| &block.inputs)
        .filter(|input| !input.derived)
        .map(|input| input.wire.as_str())
        .collect::<BTreeSet<_>>();
    let is_signal = |producer| signals.contains(flow.wire(producer));
    for exit in &model.topology.exits {
        let listed: Vec<_> = handed_over(flow, exit).collect();
        captions
            .handover
            .get_mut(&exit.id)
            .expect("each exit has a hand-over caption")
            .retain_at(|position| !is_signal(listed[position]));
    }
    for (junction, merged) in model.topology.junctions.iter().enumerate() {
        let kept = |position: usize| !is_signal(flow.merges[merged.merges[position]]);
        captions.junction[junction].retain_at(kept);
    }
    captions
}
