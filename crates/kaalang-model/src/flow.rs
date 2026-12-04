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

/// One flow, a stage of it, or its preparation. Wires go by their logical
/// keys: raw spellings normalized and cycle locals scoped.
#[derive(Clone, Debug, Default)]
pub struct Flow {
    /// One entry per block, the implicit end block last.
    pub blocks: Vec<Block>,
    /// The logical wire of each flow input.
    pub flow_inputs: Vec<String>,
    /// Each flow input as the start node hands it over: its binding with a
    /// permitted `mut`, or `self` for a receiver. A stage hands over its entry
    /// by its wire, and each wire it shares with preparation as preparation
    /// provides it.
    pub parameters: Vec<String>,
    /// The first producer of each merged wire, in the analysis's merge order.
    pub merges: Vec<ProducerId>,
    /// What the authored `return` hands to end, operand by operand: the name an
    /// operand gives its wire with that wire's producer, or `None` for `()`.
    pub returned: Vec<Option<(String, Option<ProducerId>)>>,
    /// A staged flow's stages, in declaration order.
    pub stages: Vec<Stage>,
}

impl Flow {
    /// The first producer of one logical wire. Alternative producers share its
    /// name and mutability.
    #[must_use]
    pub fn producer(&self, wire: &str) -> Option<ProducerId> {
        self.flow_inputs
            .iter()
            .position(|input| input == wire)
            .map(ProducerId::FlowInput)
            .or_else(|| {
                self.blocks
                    .iter()
                    .enumerate()
                    .find_map(|(block, declaration)| {
                        declaration
                            .outputs
                            .iter()
                            .position(|output| output.wire == wire)
                            .map(|output| ProducerId::BlockOutput { block, output })
                    })
            })
    }

    /// The displayed name of the wire one producer provides, without internal
    /// scope keys or a raw prefix.
    #[must_use]
    pub fn wire_name(&self, producer: ProducerId) -> String {
        match producer {
            ProducerId::FlowInput(index) => {
                let wire = &self.flow_inputs[index];
                wire.strip_prefix("r#").unwrap_or(wire).to_owned()
            }
            ProducerId::BlockOutput { block, output } => {
                self.blocks[block].outputs[output].name.clone()
            }
        }
    }

    /// The logical wire one producer provides.
    #[must_use]
    pub fn wire(&self, producer: ProducerId) -> &str {
        match producer {
            ProducerId::FlowInput(index) => &self.flow_inputs[index],
            ProducerId::BlockOutput { block, output } => &self.blocks[block].outputs[output].wire,
        }
    }
}

/// The header of one stage.
#[derive(Clone, Debug)]
pub struct Stage {
    /// The logical wire the stage's entry binds.
    pub entry: String,
    /// The entry as authored.
    pub alias: String,
    pub description: String,
}

/// One kaalang block: an authored statement, the implicit end block, or a block
/// the parser adds: a cycle's boundary consumer, a for cycle's hidden choice and
/// `continue`, or a stage transition.
#[derive(Clone, Debug)]
pub struct Block {
    pub kind: BlockKind,
    /// The exact authored description, absent for transfers, end, and a
    /// `#[kaa::call]` without one.
    pub description: Option<String>,
    /// A call's callee path with normalized spacing and no comments.
    pub callee: Option<String>,
    /// A question's two answers, paired with its outputs.
    pub question_branches: Vec<QuestionBranch>,
    /// The ordered authored case descriptions of a choice.
    pub case_descriptions: Vec<String>,
    pub outputs: Vec<Output>,
    /// Positions of compiler-only outputs, omitted from captions and stage inputs.
    pub unnamed_outputs: Vec<usize>,
    /// The authored captures, in order. A loop cycle's are its optional gate and
    /// a for cycle's its header captures, then its derived inputs.
    pub inputs: Vec<Input>,
    /// The enclosing cycle block, if this block belongs to an iteration.
    pub parent: Option<usize>,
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

#[derive(Clone, Debug)]
pub struct QuestionBranch {
    /// Whether a true question body selects this branch.
    pub is_yes: bool,
    pub description: Option<String>,
}

/// One output and the binding that declares it.
#[derive(Clone, Debug)]
pub struct Output {
    /// The logical wire.
    pub wire: String,
    /// The binding's name, without a raw prefix.
    pub name: String,
    pub mutable: bool,
}

impl Output {
    /// The binding as a caption shows it: its name, with a permitted `mut`.
    #[must_use]
    pub fn label(&self) -> String {
        let mutable = if self.mutable { "mut " } else { "" };
        format!("{mutable}{}", self.name)
    }
}

/// One capture.
#[derive(Clone, Debug)]
pub struct Input {
    /// The logical wire.
    pub wire: String,
    /// The authored spelling, without a raw prefix.
    pub alias: String,
    /// Whether the input borrows the wire rather than binding its value.
    pub borrowed: bool,
    /// Mutability of the reference for a borrow, or of the local value binding.
    pub mutable: bool,
    /// An outer wire recorded on a cycle, which its body captures, or on a stage
    /// transition, which carries it, so the dependency enters there. It binds
    /// nothing and does not decide whether the block runs.
    pub derived: bool,
}

impl Input {
    /// The capture as a caption shows it: the authored form, a borrow and a
    /// permitted `mut` included.
    #[must_use]
    pub fn label(&self) -> String {
        let borrow = if self.borrowed { "&" } else { "" };
        let mutable = if self.mutable { "mut " } else { "" };
        format!("{borrow}{mutable}{}", self.alias)
    }
}
