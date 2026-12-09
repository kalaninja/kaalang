//! Exits own hand-overs; nodes own captures.

use std::collections::{BTreeMap, BTreeSet};

use kaalang_model::{
    Flow, Input, ProducerId, SemanticModel,
    topology::{Connection, Destination, Exit, ExitId, Node, NodeId, NodeKind, Source, Topology},
};

pub(crate) use self::stage::derive_stage;
use crate::text::RichText;

mod stage;

/// One list of wire names, as a label draws it.
#[derive(Clone, Copy)]
pub(crate) enum WireList {
    /// The displayed captures of a node.
    Capture(NodeId),
    Handover(ExitId),
    Junction(usize),
}

/// One name of a wire list and the producer of its wire.
type Wire = (String, Option<ProducerId>);

/// The names of one wire list, and the producer of each one's wire. `()` names
/// no wire and has no producer.
#[derive(Clone, Default)]
struct NamedWires {
    names: Vec<String>,
    producers: Vec<Option<ProducerId>>,
}

impl FromIterator<Wire> for NamedWires {
    fn from_iter<I: IntoIterator<Item = Wire>>(wires: I) -> Self {
        let (names, producers) = wires.into_iter().unzip();
        Self { names, producers }
    }
}

impl NamedWires {
    /// Keeps the names, with their producers, whose position `keep` accepts.
    fn retain_at(&mut self, keep: impl Fn(usize) -> bool) {
        let wires = std::mem::take(self);
        *self = wires
            .names
            .into_iter()
            .zip(wires.producers)
            .enumerate()
            .filter(|(position, _)| keep(*position))
            .map(|(_, wire)| wire)
            .collect();
    }
}

/// Every string the diagram shows, keyed by the structural item that owns it.
#[derive(Clone, Default)]
pub(crate) struct Captions {
    label: BTreeMap<NodeId, RichText>,
    capture: BTreeMap<NodeId, Vec<String>>,
    capture_label: BTreeMap<NodeId, NamedWires>,
    handover: BTreeMap<ExitId, NamedWires>,
    branch_description: BTreeMap<ExitId, RichText>,
    cycle_inputs: BTreeMap<usize, String>,
    /// Per cycle, each declared output's binding label and bare name.
    cycle_outputs: BTreeMap<usize, Vec<(String, String)>>,
    /// Borrowed for a node that has no caption of its own.
    empty: RichText,
    /// Per junction, the merged wire names, empty for a structural junction.
    junction: Vec<NamedWires>,
    back_marker: BTreeSet<NodeId>,
}

impl Captions {
    /// The node's own caption: its block description, the flow header at start,
    /// or the return type at end.
    pub(crate) fn label(&self, node: NodeId) -> &RichText {
        self.label.get(&node).unwrap_or(&self.empty)
    }

    /// The wires this node captures, in authored order, with capture modifiers.
    pub(crate) fn capture(&self, node: NodeId) -> &[String] {
        self.capture.get(&node).map_or(&[], Vec::as_slice)
    }

    /// The displayed capture list. `()` marks an empty input on a connected
    /// computational node; it is neither a wire name nor a synthetic capture.
    pub(crate) fn capture_label(&self, node: NodeId) -> &[String] {
        self.names(WireList::Capture(node))
    }

    /// Whether the node's displayed captures are this hand-over: a described
    /// answer they leave out does not keep them apart. Derived cycle inputs may
    /// share a hand-over regardless of order.
    pub(crate) fn matches_capture(&self, node: &Node, handover: &[String]) -> bool {
        let capture = self.capture_label(node.id);
        capture == handover
            || (node.kind == NodeKind::Cycle
                && capture.len() == handover.len()
                && capture.iter().collect::<BTreeSet<_>>() == handover.iter().collect())
    }

    /// The wires newly provided at this exit, labeled whether or not any
    /// connection leaves.
    pub(crate) fn handover(&self, exit: ExitId) -> &[String] {
        self.names(WireList::Handover(exit))
    }

    /// The authored description of a question branch, which replaces that
    /// branch's output hand-over label.
    pub(crate) fn branch_description(&self, exit: ExitId) -> Option<&RichText> {
        self.branch_description.get(&exit)
    }

    pub(crate) fn cycle_inputs(&self, block: usize) -> &str {
        self.cycle_inputs.get(&block).map_or("()", String::as_str)
    }

    /// A cycle's declared outputs, `()` for none. Several are alternatives:
    /// one leaves per completion.
    pub(crate) fn cycle_outputs(&self, block: usize) -> String {
        match self.cycle_outputs.get(&block).map(Vec::as_slice) {
            None | Some([]) => "()".to_owned(),
            Some(outputs) => outputs
                .iter()
                .map(|(label, _)| label.as_str())
                .collect::<Vec<_>>()
                .join(" or "),
        }
    }

    /// The name of one declared output of a cycle, without its `mut`.
    pub(crate) fn cycle_output(&self, block: usize, output: usize) -> &str {
        &self.cycle_outputs[&block][output].1
    }

    /// The wires that meet at one junction, in model order.
    pub(crate) fn junction_wires(&self, junction: usize) -> &[String] {
        self.names(WireList::Junction(junction))
    }

    fn wires(&self, list: WireList) -> Option<&NamedWires> {
        match list {
            WireList::Capture(node) => self.capture_label.get(&node),
            WireList::Handover(exit) => self.handover.get(&exit),
            WireList::Junction(junction) => self.junction.get(junction),
        }
    }

    pub(crate) fn names(&self, list: WireList) -> &[String] {
        self.wires(list).map_or(&[], |wires| &wires.names)
    }

    /// The producer of each name of `list`.
    pub(crate) fn producers(&self, list: WireList) -> &[Option<ProducerId>] {
        self.wires(list).map_or(&[], |wires| &wires.producers)
    }

    /// Whether the two ends of one connection are drawn as a single label:
    /// equal, nonempty lists on a connection unique at both ends. Modifiers
    /// and empty-input markers prevent a match with bare wire names.
    pub(crate) fn shares_label(&self, topology: &Topology, connection: &Connection) -> bool {
        let (Source::Exit(exit), Destination::Node(node)) =
            (connection.source, connection.destination)
        else {
            return false;
        };
        !self.handover(exit).is_empty()
            // The body's hand-over and the cycle's output are separate transfers,
            // even when a body exit supplies the cycle's result directly.
            && !topology
                .cycle_boundaries
                .iter()
                .any(|boundary| boundary.results.contains(&connection.source))
            && self.matches_capture(topology.node(node), self.handover(exit))
            && topology.leaving(exit).count() == 1
            && topology.single_arrival(node)
    }

    pub(crate) fn back_marker(&self, node: NodeId) -> bool {
        self.back_marker.contains(&node)
    }
}

/// Reads every caption of one flow's topology. `start` labels the start node and
/// `return_type` captions end, both taken from the authored source text.
#[allow(clippy::too_many_lines)] // One cohesive pass derives every displayed caption.
pub(crate) fn derive(model: &SemanticModel, start: &str, return_type: &str) -> Captions {
    let topology = &model.topology;
    let flow = &model.flow;
    let produced = |producer| -> Wire { (provided(flow, producer), Some(producer)) };
    let end_input = end_input(flow);
    let mut captions = Captions::default();
    let captured_wire = |input: &Input| -> Wire { (input.label(), flow.producer(&input.wire)) };

    for node in &topology.nodes {
        let label = match node.id {
            NodeId::Start => RichText::marked_code(start),
            NodeId::Block(_) if node.kind == NodeKind::End => RichText::code(return_type),
            NodeId::Block(block) => match &flow.blocks[block].description {
                Some(text) => RichText::markdown(text),
                None if node.kind == NodeKind::Call => RichText::code(
                    flow.blocks[block]
                        .callee
                        .as_deref()
                        .expect("a call names its callee"),
                ),
                None => RichText::default(),
            },
            NodeId::Case { choice, branch } => {
                RichText::markdown(&flow.blocks[choice].case_descriptions[branch])
            }
        };
        captions.label.insert(node.id, label);
        // A case represents one choice output and captures nothing of its own.
        // End shows the transferred value, not every wire the structural
        // return captures for ordering.
        let capture = match node.id {
            NodeId::Block(_) if node.kind == NodeKind::End => end_input.clone(),
            NodeId::Block(block) if node.kind == NodeKind::Cycle => {
                cycle_inputs(flow, block, produced)
            }
            // The for-entry captures what the for cycle's header does.
            NodeId::Block(block) if node.kind == NodeKind::ForEntry => {
                let header = flow.blocks[block]
                    .parent
                    .expect("a for-entry opens a for cycle");
                flow.blocks[header]
                    .inputs
                    .iter()
                    .filter(|input| !input.derived)
                    .map(captured_wire)
                    .collect()
            }
            NodeId::Block(block) => flow.blocks[block]
                .inputs
                .iter()
                .map(captured_wire)
                .collect(),
            NodeId::Start | NodeId::Case { .. } => Vec::new(),
        };
        let capture: NamedWires = capture.into_iter().collect();
        // End shows the returned value, not captures.
        let mut shown = capture.clone();
        if node.kind != NodeKind::End {
            shown.retain_at(|position| !described_answer(flow, capture.producers[position]));
        }
        let displayed = if capture.names.is_empty()
            && !matches!(
                node.kind,
                NodeKind::Start | NodeKind::End | NodeKind::Case | NodeKind::ForEnd
            )
            && topology
                .incoming(Destination::Node(node.id))
                .next()
                .is_some()
        {
            NamedWires {
                names: vec!["()".to_owned()],
                producers: vec![None],
            }
        } else {
            shown
        };
        captions.capture.insert(node.id, capture.names);
        captions.capture_label.insert(node.id, displayed);
    }

    for boundary in &topology.cycle_boundaries {
        let block = &flow.blocks[boundary.header];
        let label = block
            .description
            .as_deref()
            .map_or_else(RichText::default, RichText::markdown);
        // The for-end repeats the description of the cycle it closes.
        if let Some(caps) = boundary.caps {
            captions.label.insert(caps.bottom, label.clone());
        }
        captions.label.insert(NodeId::Block(boundary.header), label);
        let inputs = cycle_inputs(flow, boundary.header, produced);
        if !inputs.is_empty() {
            let names: Vec<String> = inputs.into_iter().map(|(name, _)| name).collect();
            captions
                .cycle_inputs
                .insert(boundary.header, names.join(", "));
        }
    }
    // Every view names a cycle's outputs: an expanded cycle's results and a
    // collapsed node's exits.
    for (header, block) in flow.blocks.iter().enumerate() {
        if block.cycle_end.is_some() {
            captions.cycle_outputs.insert(
                header,
                block
                    .outputs
                    .iter()
                    .enumerate()
                    .filter(|(output, _)| !block.unnamed_outputs.contains(output))
                    .map(|(_, output)| (output.label(), output.name.clone()))
                    .collect(),
            );
        }
    }

    for exit in &topology.exits {
        // The parameter panel names the flow inputs.
        if exit.id.node == NodeId::Start {
            continue;
        }
        let wires = handed_over(flow, exit).map(produced).collect();
        captions.handover.insert(exit.id, wires);
        if let (NodeId::Block(block), Some(branch)) = (exit.id.node, exit.id.branch)
            && let Some(description) = flow.blocks[block]
                .question_branches
                .get(branch)
                .and_then(|answer| answer.description.clone())
        {
            captions
                .branch_description
                .insert(exit.id, RichText::markdown(&description));
        }
    }

    captions.junction = topology
        .junctions
        .iter()
        .map(|junction| {
            junction
                .merges
                .iter()
                .map(|&merge| produced(flow.merges[merge]))
                .collect()
        })
        .collect();

    captions
}

/// The producers whose names an exit's hand-over caption lists, in its order:
/// an unnamed output has no name to list.
fn handed_over<'a>(flow: &'a Flow, exit: &'a Exit) -> impl Iterator<Item = ProducerId> + 'a {
    exit.provides
        .iter()
        .copied()
        .filter(|&producer| match producer {
            ProducerId::BlockOutput { block, output } => {
                !flow.blocks[block].unnamed_outputs.contains(&output)
            }
            ProducerId::FlowInput(_) => true,
        })
}

/// Whether a producer is a question output whose answer carries a description:
/// the description at the question's exit is its only label, so no receiving
/// label names it. Past a merge the wire is named like any other.
fn described_answer(flow: &Flow, producer: Option<ProducerId>) -> bool {
    let Some(ProducerId::BlockOutput { block, output }) = producer else {
        return false;
    };
    flow.blocks[block]
        .question_branches
        .get(output)
        .is_some_and(|answer| answer.description.is_some())
        && !flow
            .merges
            .contains(&ProducerId::BlockOutput { block, output })
}

/// The value transferred into end, each wire with its producer.
fn end_input(flow: &Flow) -> Vec<Wire> {
    flow.returned
        .iter()
        .map(|operand| match operand {
            Some((name, producer)) => (name.clone(), *producer),
            None => ("()".to_owned(), None),
        })
        .collect()
}

/// The label one producer occurrence carries at the exit providing it.
fn provided(flow: &Flow, producer: ProducerId) -> String {
    match producer {
        ProducerId::FlowInput(input) => flow
            .parameters
            .get(input)
            .expect("a flow input caption names a declared parameter")
            .clone(),
        ProducerId::BlockOutput { block, output } => flow.blocks[block].outputs[output].label(),
    }
}

/// A cycle's gate and the outer wires its body captures, each with its
/// producer's `mut` rather than a capture form.
fn cycle_inputs(flow: &Flow, block: usize, wire: impl Fn(ProducerId) -> Wire) -> Vec<Wire> {
    flow.blocks[block]
        .inputs
        .iter()
        .map(|input| {
            wire(
                flow.producer(&input.wire)
                    .expect("a cycle input names a produced wire"),
            )
        })
        .collect()
}

#[cfg(test)]
mod tests;
