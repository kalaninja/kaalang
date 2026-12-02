//! What a diagram reads of the flow it draws.

/// One value a wire carries: a flow input, or one output of a block.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ProducerId {
    FlowInput(usize),
    BlockOutput { block: usize, output: usize },
}

/// The semantic role of one block. Every kind but `End` and `Export` is authored.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BlockKind {
    Action,
    Call,
    Question,
    Cycle,
    /// The boundary consumer of one declared cycle output, closing the body in
    /// declaration order. It lowers to a Rust `break`.
    Export,
    Continue,
    Return,
    Choice,
    End,
}

/// One entry per block, the implicit end block last.
#[derive(Clone, Debug, Default)]
pub struct Flow {
    pub blocks: Vec<Block>,
}

#[derive(Clone, Debug)]
pub struct Block {
    pub kind: BlockKind,
    /// The alternative control exits: a question's two answers, a choice's
    /// cases, or a cycle's declared outputs when it has several.
    pub branches: usize,
    /// Whether its branches draw as its own exits. A for cycle's hidden choice
    /// draws as the cycle's for-entry instead.
    pub draws_branches: bool,
    /// The exclusive end of a cycle body's block sequence.
    pub cycle_end: Option<usize>,
    /// Destination of a synthetic stage transition, absent on authored returns.
    pub transition_target: Option<usize>,
}
