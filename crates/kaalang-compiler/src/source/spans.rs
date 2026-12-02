//! Where a flow's drawn elements stand in its source: facts a renderer reports
//! beside its drawing, with no say in what a reader does with them.

use proc_macro2::{Ident, Span};
use syn::spanned::Spanned;

use crate::{
    Analysis, BlockKind, ProducerId, choice_match,
    topology::{Node, NodeId, NodeKind},
};

impl Analysis {
    /// The local flow `part` of this flow: a stage by its index, or with `None`
    /// the flow itself, or its preparation.
    fn part(&self, part: Option<usize>) -> &Self {
        part.map_or(self, |index| &self.stages[index].analysis)
    }

    /// Where `producer`, a producer of the local flow `part`, binds its wire:
    /// in the signature, or in an output pattern. A stage's entry is bound where
    /// the stage's header names it, and a wire a stage shares with preparation
    /// where preparation binds it.
    ///
    /// # Panics
    ///
    /// Panics unless `producer` is one of that local flow.
    #[must_use]
    pub(crate) fn binding(&self, part: Option<usize>, producer: ProducerId) -> Span {
        let local = self.part(part);
        match producer {
            ProducerId::BlockOutput { block, output } => {
                local.flow.blocks[block].output_binding(output).ident.span()
            }
            ProducerId::FlowInput(input) => {
                let wire = &local.flow.flow_inputs[input];
                match part {
                    Some(stage) if *wire != self.stages[stage].entry => {
                        let producer = self
                            .flow
                            .producer(wire)
                            .expect("a wire a stage shares has a producer in preparation");
                        self.binding(None, producer)
                    }
                    _ => wire.span(),
                }
            }
        }
    }

    /// Where the expansion binds each wire of the local flow `part` to a
    /// block's own name for it: each capture the expansion copies from the
    /// source, a borrow binding a reference to the wire's value. A wire
    /// preparation shares with a stage counts the stage's captures too.
    #[must_use]
    pub(crate) fn captures(&self, part: Option<usize>) -> Vec<(&Ident, Vec<Span>)> {
        let sharing = self.stages.iter().filter(|_| part.is_none());
        let parts = std::iter::once((self.part(part), None))
            .chain(sharing.map(|stage| (&*stage.analysis, Some(stage))));
        // A list, not a map: hashing an `Ident` allocates its text, comparing
        // does not.
        let mut captures: Vec<(&Ident, Vec<Span>)> = Vec::new();
        for (analysis, stage) in parts {
            // As the expansion binds them: a loop cycle binds no gate, and a
            // hidden export renames what it forwards.
            let blocks = analysis
                .flow
                .blocks
                .iter()
                .filter(|block| match block.kind {
                    BlockKind::Cycle => block.iteration.is_some(),
                    BlockKind::End | BlockKind::Export => false,
                    _ => true,
                });
            for input in blocks.flat_map(|block| &block.inputs) {
                let shared = stage.is_none_or(|stage| {
                    input.ident != stage.entry && analysis.flow.flow_inputs.contains(&input.ident)
                });
                if input.binds() && shared {
                    let span = input.alias.span();
                    match captures.iter_mut().find(|(wire, _)| **wire == input.ident) {
                        Some((_, spans)) => spans.push(span),
                        None => captures.push((&input.ident, vec![span])),
                    }
                }
            }
        }
        captures
    }

    /// The source `node`, a node of the local flow `part`, draws: where its
    /// block starts, at its kind attribute. Start draws the flow's name, a
    /// stage's entry its stage and a transition the stage it selects, each at the
    /// stage's attribute, end the `return`, a for cycle's caps their cycle, and a
    /// case its `match` arm. End draws nothing in a part without a `return`.
    ///
    /// # Panics
    ///
    /// Panics unless `node` is one of that local flow.
    #[must_use]
    pub(crate) fn node_span(&self, part: Option<usize>, node: &Node) -> Option<Span> {
        let flow = &self.part(part).flow;
        let index = match node.id {
            NodeId::Start => {
                return Some(
                    part.map_or_else(|| self.name.span(), |stage| self.stages[stage].span),
                );
            }
            NodeId::Case { choice, branch } => {
                let choice =
                    choice_match(&flow.blocks[choice].body).expect("choice bodies are validated");
                return Some(choice.arms[branch].span());
            }
            NodeId::Block(index) => index,
        };
        let block = &flow.blocks[index];
        Some(match node.kind {
            NodeKind::ForEntry | NodeKind::ForEnd => {
                flow.blocks[block.parent.expect("a for cycle's cap stands in its body")].span
            }
            NodeKind::End => self.part(part).returning()?.span,
            NodeKind::StageTransition => {
                let target = block
                    .transition_target
                    .expect("a transition selects a stage");
                self.stages[target].span
            }
            _ => block.span,
        })
    }
}

#[cfg(test)]
mod tests {
    use crate::{Analysis, ProducerId, tests::model};

    /// The lines of the captures of the wire `producer` binds.
    fn lines(analysis: &Analysis, producer: ProducerId) -> Vec<usize> {
        let wire = analysis.flow.wire(producer);
        let captures = analysis.captures(None);
        let spans = captures.iter().find(|(captured, _)| *captured == wire);
        spans
            .into_iter()
            .flat_map(|(_, spans)| spans)
            .map(|span| span.start().line)
            .collect()
    }

    /// The lines of the captures of the output of the block `described`.
    fn capture_lines(analysis: &Analysis, described: &str) -> Vec<usize> {
        let block = analysis
            .flow
            .blocks
            .iter()
            .position(|block| block.description.as_deref() == Some(described))
            .unwrap();
        lines(analysis, ProducerId::BlockOutput { block, output: 0 })
    }

    #[test]
    fn captures_include_a_borrow() {
        let model = model(
            r#"#[kaa]
            fn scale(value: i32) -> i32 {
                #[kaa::question("Is the value positive?")]
                let (positive, negative) = |&value| *value > 0;

                #[kaa::action("Double it.")]
                let scaled = |positive, value| value * 2;

                #[kaa::action("Negate it.")]
                let scaled = |negative, value| -value;

                |scaled| return scaled;
            }"#,
        );
        assert_eq!(lines(&model.analysis, ProducerId::FlowInput(0)), [4, 7, 10]);
    }

    #[test]
    fn captures_reach_a_stage_from_each_producer_in_preparation() {
        let model = model(
            r#"#[kaa]
            fn settle(flag: bool) -> u8 {
                #[kaa::question("Big?")]
                let (yes, no) = |flag| flag;

                #[kaa::action("Take one.")]
                let base = |yes| 1u8;

                #[kaa::action("Take two.")]
                let base = |no| 2u8;

                #[kaa::action("Begin.")]
                let go = |&base| ();

                #[kaa::stage("Return it.")]
                |go| {
                    |base| return base;
                };
            }"#,
        );
        assert_eq!(capture_lines(&model.analysis, "Take two."), [13, 17]);
    }

    #[test]
    fn captures_leave_out_a_loop_cycle_gate() {
        let model = model(
            r#"#[kaa]
            fn spin(start: u8) -> u8 {
                #[kaa::action("Step.")]
                let ready = |start| start + 1;

                #[kaa::cycle("Wait until ready.")]
                let done = |ready| loop {
                    #[kaa::question("Ready?")]
                    let (done, again) = |&ready| *ready > 0;

                    |again| continue;
                };

                |done, ready| return ready;
            }"#,
        );
        assert_eq!(capture_lines(&model.analysis, "Step."), [9, 14]);
    }

    #[test]
    fn captures_leave_out_the_receiver() {
        let model = model(
            r#"#[kaa]
            fn read(self) -> u8 {
                #[kaa::action("Read it.")]
                let value = |self| self.0;

                |value| return value;
            }"#,
        );
        assert_eq!(lines(&model.analysis, ProducerId::FlowInput(0)), []);
    }
}
