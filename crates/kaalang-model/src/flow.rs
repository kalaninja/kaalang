//! What a flow's diagram names of the flow itself.

/// One value a wire carries: a flow input, or one output of a block.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ProducerId {
    FlowInput(usize),
    BlockOutput { block: usize, output: usize },
}
