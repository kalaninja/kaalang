//! Flow models, execution summaries, convergence, and lowering plans.

pub(crate) use kaalang_model::{BlockKind, QuestionBranch};
use proc_macro2::{Delimiter, Ident, Span, TokenStream, TokenTree};
use quote::ToTokens;
use syn::{Expr, ExprPath, FnArg, Pat, PatIdent, ReturnType, ext::IdentExt};

use crate::{ProducerId, executions::Executions, parse::is_flow_input};

/// Semantic analysis and lowering plan, before diagram construction.
#[derive(Clone)]
pub struct Analysis {
    pub name: Ident,
    pub parameters: Vec<FnArg>,
    pub return_type: ReturnType,
    /// The resolved blocks and wires, ending with the implicit completion boundary.
    pub flow: Flow,
    pub execution_plan: ExecutionPlan,
    pub executions: Executions,
    /// Every continuation group, ordered by branching block, then branch list.
    pub convergence_groups: Vec<ConvergenceGroup>,
    pub merges: Vec<WireMerge>,
    /// Other locally analyzed parts of a staged flow, in declaration order.
    pub stages: Vec<StageAnalysis>,
    /// Preparation outputs that remain in scope across stage visits.
    pub common_wires: Vec<Ident>,
}

/// One stage and its independent, verified local execution plan.
#[derive(Clone)]
pub struct StageAnalysis {
    pub description: String,
    pub entry: Ident,
    pub entry_alias: Ident,
    pub analysis: Box<Analysis>,
    /// The stage's attribute.
    pub span: Span,
}

/// A semantic model with the analysis it was decided from, which the
/// compiler's own readers need.
#[cfg(any(feature = "source", test))]
pub(crate) struct Built {
    pub(crate) analysis: Analysis,
    pub(crate) model: kaalang_model::SemanticModel,
}

#[cfg(any(feature = "source", test))]
impl Built {
    /// One local flow: the flow itself or its preparation, or a stage.
    pub(crate) fn part(&self, part: Option<usize>) -> Part<'_> {
        match part {
            None => Part {
                analysis: &self.analysis,
                topology: &self.model.topology,
            },
            Some(stage) => Part {
                analysis: &self.analysis.stages[stage].analysis,
                topology: &self.model.stages[stage].topology,
            },
        }
    }
}

/// One local flow of a [`Built`]: its analysis and its topology.
#[cfg(any(feature = "source", test))]
#[derive(Clone, Copy)]
pub(crate) struct Part<'a> {
    pub(crate) analysis: &'a Analysis,
    pub(crate) topology: &'a kaalang_model::topology::Topology,
}

/// One kaalang block: an authored statement, the implicit end block, or a block
/// the parser adds: a cycle's boundary consumer, a for cycle's hidden choice and
/// `continue`, or a stage transition.
#[derive(Clone)]
pub struct Block {
    pub kind: BlockKind,
    /// The exact authored description, absent for transfers, end, and a
    /// `#[kaa::call]` without one.
    pub description: Option<String>,
    /// A question's two answers, paired with its outputs.
    pub question_branches: Vec<QuestionBranch>,
    /// The ordered authored case descriptions of a choice.
    pub case_descriptions: Vec<String>,
    pub outputs: Vec<Ident>,
    /// Positions of compiler-only outputs, omitted from captions and stage inputs.
    pub unnamed_outputs: Vec<usize>,
    /// The validated identifier or flat tuple pattern declaring the outputs.
    /// Each binding preserves its authored mutability. An outputless block uses `()`.
    pub output_pattern: Pat,
    pub output_span: Span,
    /// The authored captures, in order. A loop cycle's are its optional gate and
    /// a for cycle's its header captures, then its derived inputs.
    pub inputs: Vec<Input>,
    /// The authored body, normalized to a plain block expression; a call keeps
    /// its one application and a return its value.
    pub body: Expr,
    pub span: Span,
    /// The enclosing cycle block, if this block belongs to an iteration.
    pub parent: Option<usize>,
    /// The exclusive end of a cycle body's depth-first block sequence.
    pub cycle_end: Option<usize>,
    /// The cycle whose declared output a boundary consumer exports.
    pub export_target: Option<usize>,
    /// Destination of a synthetic stage transition, absent on authored returns.
    pub transition_target: Option<usize>,
    /// What a for cycle iterates. A loop cycle and every other block have none.
    pub iteration: Option<Iteration>,
}

/// The header of a for cycle after its capture list.
#[derive(Clone)]
pub struct Iteration {
    /// The authored item binding, or `_`.
    pub item: Pat,
    /// The expression the cycle iterates, evaluated once over its header captures.
    pub items: Expr,
}

impl Block {
    /// The number of alternative control exits: a question's two answers, a
    /// choice's cases, or a cycle's declared outputs when it has several. A
    /// single cycle output is an ordinary completed result.
    #[must_use]
    pub fn branch_count(&self) -> usize {
        match self.kind {
            BlockKind::Question => 2,
            BlockKind::Choice => self.outputs.len(),
            BlockKind::Cycle if self.outputs.len() > 1 => self.outputs.len(),
            _ => 0,
        }
    }

    /// Whether this is a cycle whose declared outputs are alternatives: it
    /// completes with exactly one of several, like the cases of a choice.
    #[must_use]
    pub fn has_alternative_outputs(&self) -> bool {
        self.kind == BlockKind::Cycle && self.outputs.len() > 1
    }

    /// Returns the authored binding at one validated output position.
    ///
    /// # Panics
    ///
    /// Panics if the position does not exist or the output pattern is invalid.
    #[must_use]
    pub fn output_binding(&self, index: usize) -> &PatIdent {
        let pattern = match &self.output_pattern {
            Pat::Tuple(tuple) => &tuple.elems[index],
            pattern if index == 0 => pattern,
            _ => panic!("output position must exist"),
        };
        let Pat::Ident(binding) = pattern else {
            unreachable!("validated outputs are identifier bindings")
        };
        binding
    }

    /// The callee path with normalized spacing and no comments, e.g.
    /// `math:: /* note */ twice` becomes `math::twice`.
    ///
    /// # Panics
    ///
    /// Panics unless this block is a call, whose body `parse::call` validated.
    #[must_use]
    pub fn callee(&self) -> String {
        let mut text = String::new();
        write_tokens(&mut text, self.callee_path().to_token_stream());
        text
    }

    /// The callee's name: the last segment of its path, without generic
    /// arguments.
    ///
    /// # Panics
    ///
    /// Panics unless this block is a call, whose body `parse::call` validated.
    #[must_use]
    pub fn callee_name(&self) -> &Ident {
        &self
            .callee_path()
            .path
            .segments
            .last()
            .expect("a path has a segment")
            .ident
    }

    fn callee_path(&self) -> &ExprPath {
        let Expr::Call(application) = &self.body else {
            unreachable!("parse::call validates a call body as one application")
        };
        // A `macro_rules!` substitution arrives inside an invisible group.
        let Expr::Path(path) = crate::parse::ungrouped(&application.func) else {
            unreachable!("parse::call validates a callee as a path")
        };
        path
    }
}

/// Appends every token in source order, separated only where running two
/// together would change what they say.
fn write_tokens(text: &mut String, tokens: TokenStream) {
    for token in tokens {
        if needs_space(text, &token) {
            text.push(' ');
        }
        match token {
            TokenTree::Group(group) => {
                let (open, close) = delimiters(group.delimiter());
                text.push_str(open);
                write_tokens(text, group.stream());
                text.push_str(close);
            }
            TokenTree::Punct(punct) => text.push(punct.as_char()),
            token => text.push_str(&token.to_string()),
        }
    }
}

/// Separates comma-delimited items and adjacent words, including `Vec<u8> as ::Trait`.
fn needs_space(text: &str, token: &TokenTree) -> bool {
    if text.ends_with(',') {
        return true;
    }
    text.ends_with(word_end)
        && (matches!(token, TokenTree::Ident(_) | TokenTree::Literal(_)) || text.ends_with(" as"))
}

/// Whether a character can end a word or the type a word wrapped.
fn word_end(character: char) -> bool {
    character.is_alphanumeric() || matches!(character, '_' | '>' | ']' | ')')
}

/// Delimiters; invisible macro substitution groups add no characters.
const fn delimiters(delimiter: Delimiter) -> (&'static str, &'static str) {
    match delimiter {
        Delimiter::Parenthesis => ("(", ")"),
        Delimiter::Brace => ("{", "}"),
        Delimiter::Bracket => ("[", "]"),
        Delimiter::None => ("", ""),
    }
}

#[derive(Clone)]
pub struct Input {
    /// Whether the input borrows the wire rather than binding its value.
    pub borrowed: bool,
    /// Mutability of the reference for a borrow, or of the local value binding.
    pub mutable: bool,
    /// The logical wire key: raw spellings normalize and cycle locals are scoped.
    pub ident: Ident,
    /// The authored spelling, which keeps `r#` so a keyword-named wire binds.
    pub alias: Ident,
    /// An outer wire recorded on a cycle, which its body captures, or on a stage
    /// transition, which carries it, so the dependency enters there. It binds
    /// nothing and does not decide whether the block runs.
    pub derived: bool,
}

impl Input {
    /// Whether the block binds the wire under the input's own name: the
    /// receiver keeps its one name, `self`, and a derived input binds nothing.
    #[must_use]
    pub fn binds(&self) -> bool {
        self.ident != "self" && !self.derived
    }
}

impl Analysis {
    /// Each flow input's binding, in flow-input order: `None` for the
    /// receiver, whose one name is `self`.
    ///
    /// # Panics
    ///
    /// Panics if a flow input is not an identifier binding, which parsing
    /// rejects.
    #[must_use]
    pub fn flow_input_bindings(&self) -> Vec<Option<&PatIdent>> {
        let inputs = self
            .parameters
            .iter()
            .filter(|parameter| is_flow_input(parameter));
        inputs
            .map(|parameter| match parameter {
                FnArg::Receiver(_) => None,
                FnArg::Typed(parameter) => match parameter.pat.as_ref() {
                    Pat::Ident(binding) => Some(binding),
                    _ => unreachable!("flow inputs are identifier bindings"),
                },
            })
            .collect()
    }

    /// What the diagram reads of this flow. A stage's `parameters` are the
    /// function's own here; the model a build returns names the stage's.
    #[must_use]
    pub fn drawn(&self) -> kaalang_model::Flow {
        let flow = &self.flow;
        kaalang_model::Flow {
            blocks: flow
                .blocks
                .iter()
                .enumerate()
                .map(|(index, block)| kaalang_model::Block {
                    kind: block.kind,
                    description: block.description.clone(),
                    callee: (block.kind == BlockKind::Call).then(|| block.callee()),
                    question_branches: block.question_branches.clone(),
                    case_descriptions: block.case_descriptions.clone(),
                    outputs: block
                        .outputs
                        .iter()
                        .enumerate()
                        .map(|(output, wire)| {
                            let binding = block.output_binding(output);
                            kaalang_model::Output {
                                wire: wire.to_string(),
                                name: binding.ident.unraw().to_string(),
                                mutable: binding.mutability.is_some(),
                            }
                        })
                        .collect(),
                    unnamed_outputs: block.unnamed_outputs.clone(),
                    inputs: block
                        .inputs
                        .iter()
                        .map(|input| kaalang_model::Input {
                            wire: input.ident.to_string(),
                            alias: input.alias.unraw().to_string(),
                            borrowed: input.borrowed,
                            mutable: input.mutable,
                            derived: input.derived,
                        })
                        .collect(),
                    parent: block.parent,
                    branches: block.branch_count(),
                    draws_branches: flow.draws_branches(index),
                    cycle_end: block.cycle_end,
                    transition_target: block.transition_target,
                })
                .collect(),
            flow_inputs: flow.flow_inputs.iter().map(ToString::to_string).collect(),
            parameters: self
                .flow_input_bindings()
                .into_iter()
                .map(|binding| {
                    binding.map_or_else(
                        || "self".to_owned(),
                        |binding| {
                            let mutable = binding.mutability.map_or("", |_| "mut ");
                            format!("{mutable}{}", binding.ident.unraw())
                        },
                    )
                })
                .collect(),
            merges: self.merges.iter().map(|merge| merge.producers[0]).collect(),
            returned: self.returned(),
            stages: self
                .stages
                .iter()
                .map(|stage| kaalang_model::Stage {
                    entry: stage.entry.to_string(),
                    alias: stage.entry_alias.to_string(),
                    description: stage.description.clone(),
                })
                .collect(),
        }
    }

    /// What construction reads of this flow: the blocks' structure, without
    /// the text [`Self::drawn`] names. Expansion arranges a flow it never draws.
    pub(crate) fn arranged(&self) -> kaalang_model::Flow {
        let flow = &self.flow;
        kaalang_model::Flow {
            blocks: flow
                .blocks
                .iter()
                .enumerate()
                .map(|(index, block)| kaalang_model::Block {
                    kind: block.kind,
                    description: None,
                    callee: None,
                    question_branches: Vec::new(),
                    case_descriptions: Vec::new(),
                    outputs: Vec::new(),
                    unnamed_outputs: Vec::new(),
                    inputs: Vec::new(),
                    parent: block.parent,
                    branches: block.branch_count(),
                    draws_branches: flow.draws_branches(index),
                    cycle_end: block.cycle_end,
                    transition_target: block.transition_target,
                })
                .collect(),
            ..kaalang_model::Flow::default()
        }
    }

    /// What this flow's `return` hands to end, operand by operand: the name each
    /// operand gives its wire, with the producer whose wire it is, or `None` for
    /// `()`. A tuple-valued wire is one operand.
    fn returned(&self) -> Vec<Option<(String, Option<ProducerId>)>> {
        let Some(block) = self.returning() else {
            return Vec::new();
        };
        operands(&block.body)
            .into_iter()
            .map(|operand| {
                operand.map(|operand| {
                    let producer = crate::parse::capture(&block.inputs, operand)
                        .and_then(|input| self.flow.producer(&input.ident));
                    (operand.unraw().to_string(), producer)
                })
            })
            .collect()
    }

    /// The authored `return`, not a stage's transition.
    pub(crate) fn returning(&self) -> Option<&Block> {
        self.flow
            .blocks
            .iter()
            .find(|block| block.kind == BlockKind::Return && block.transition_target.is_none())
    }
}

/// A return value's operands in order, `None` for the empty tuple.
fn operands(value: &Expr) -> Vec<Option<&Ident>> {
    match value {
        Expr::Group(group) => operands(&group.expr),
        Expr::Paren(parenthesized) => operands(&parenthesized.expr),
        Expr::Path(path) => vec![Some(
            path.path
                .get_ident()
                .expect("a return value is one captured input"),
        )],
        Expr::Tuple(tuple) if tuple.elems.is_empty() => vec![None],
        Expr::Tuple(tuple) => tuple.elems.iter().flat_map(operands).collect(),
        _ => unreachable!("a return value is validated as captured inputs"),
    }
}

/// A flow's named inputs and blocks, wire-validated by the time consumers see it.
#[derive(Clone)]
pub struct Flow {
    pub flow_inputs: Vec<Ident>,
    pub blocks: Vec<Block>,
    pub kind: FlowKind,
}

/// The local sequence represented by a flow's block arena.
#[derive(Clone)]
pub enum FlowKind {
    Plain,
    Preparation,
    Stage { entry: Ident, self_output: bool },
}

impl Flow {
    /// The first producer of one logical wire. Alternative producers share its
    /// name and mutability.
    #[must_use]
    pub fn producer(&self, wire: &Ident) -> Option<ProducerId> {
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
                            .position(|output| output == wire)
                            .map(|output| ProducerId::BlockOutput { block, output })
                    })
            })
    }

    /// The cycle whose body provides a producer's wire, or `None` at the root.
    pub(crate) fn producer_cycle(&self, producer: ProducerId) -> Option<usize> {
        match producer {
            ProducerId::FlowInput(_) => None,
            ProducerId::BlockOutput { block, .. } => self.blocks[block].parent,
        }
    }

    /// The cycles enclosing one block, innermost first.
    pub(crate) fn enclosing(&self, block: usize) -> impl Iterator<Item = usize> + '_ {
        std::iter::successors(self.blocks[block].parent, |&header| {
            self.blocks[header].parent
        })
    }

    /// Whether `block` lies in the sequence `parent` heads, at any depth; the
    /// root sequence, `None`, holds every block.
    #[must_use]
    pub(crate) fn inside(&self, block: usize, parent: Option<usize>) -> bool {
        parent.is_none_or(|parent| self.enclosing(block).any(|header| header == parent))
    }

    /// The hidden boundary consumers of a cycle's declared outputs: one per
    /// output, in declaration order, closing its body.
    #[must_use]
    pub(crate) fn exports(&self, header: usize) -> std::ops::Range<usize> {
        let end = self.blocks[header].cycle_end.expect("a cycle owns a body");
        end - self.blocks[header].outputs.len()..end
    }

    /// The position, among its cycle's declared outputs, of the one a boundary
    /// consumer exports.
    #[must_use]
    pub(crate) fn exported_output(&self, consumer: usize) -> usize {
        let header = self.blocks[consumer]
            .export_target
            .expect("a boundary consumer has a cycle");
        consumer - self.exports(header).start
    }

    /// The hidden choice that opens every iteration of a for cycle, when
    /// `block` runs inside one: it takes the next item, or exports the
    /// cycle's completion once none is left. Every other block of the body,
    /// apart from that export, belongs to its first case.
    #[must_use]
    pub(crate) fn next_item(&self, block: usize) -> Option<usize> {
        let header = self.blocks[block].parent?;
        self.blocks[header].iteration.as_ref()?;
        let next = header + 1;
        (block != next && self.blocks[block].kind != BlockKind::Export).then_some(next)
    }

    /// The for cycles that must have an item to reach `block`, including
    /// enclosing bodies. A cycle's own choice and export need only outer items.
    pub(crate) fn required_items(&self, block: usize) -> impl Iterator<Item = usize> + '_ {
        std::iter::once(block)
            .chain(self.enclosing(block))
            .filter_map(|block| self.next_item(block))
    }

    /// Whether `block` is the hidden `continue` that ends a for cycle's
    /// iteration. It runs on every route with an item that does not diverge,
    /// so it may run on none.
    #[must_use]
    pub(crate) fn ends_iteration(&self, block: usize) -> bool {
        self.blocks[block].kind == BlockKind::Continue && self.next_item(block).is_some()
    }

    /// Whether `block` may run on no route at all: a preparation's transition
    /// to a stage no route selects, or the end of a for cycle's iteration when
    /// every route through its body diverges.
    #[must_use]
    pub(crate) fn may_never_run(&self, block: usize) -> bool {
        matches!(self.kind, FlowKind::Preparation) && self.blocks[block].transition_target.is_some()
            || self.ends_iteration(block)
    }

    /// Whether `block` draws its branches: a question, a choice or a cycle with
    /// several outputs, but not the hidden choice a for-entry stands for.
    #[must_use]
    pub(crate) fn draws_branches(&self, block: usize) -> bool {
        self.blocks[block].branch_count() > 0 && !self.takes_next_item(block)
    }

    /// Whether `block` is the hidden choice that opens a for cycle's iterations.
    #[must_use]
    pub(crate) fn takes_next_item(&self, block: usize) -> bool {
        self.blocks[block]
            .parent
            .is_some_and(|header| self.blocks[header].iteration.is_some() && block == header + 1)
    }

    /// The hidden choice and continue a for cycle at `header` draws as its
    /// for-entry and for-end.
    #[must_use]
    pub(crate) fn for_caps(&self, header: usize) -> Option<(usize, usize)> {
        self.blocks[header].iteration.as_ref()?;
        Some((header + 1, self.exports(header).start - 1))
    }

    /// The repeat relation depends on where two blocks sit, not on which
    /// execution repeats. [`Passes::of`] computes it once per cycle and block.
    pub(crate) fn repeat_reaches(
        &self,
        cycle_index: usize,
        block: usize,
        together: impl FnOnce(usize, usize) -> bool,
    ) -> bool {
        if block == cycle_index || self.enclosing(block).any(|header| header == cycle_index) {
            return true;
        }
        let sequence = std::iter::successors(Some(self.blocks[block].parent), |&sequence| {
            sequence.map(|header| self.blocks[header].parent)
        })
        .find(|&sequence| {
            std::iter::successors(Some(cycle_index), |&header| self.blocks[header].parent)
                .any(|header| self.blocks[header].parent == sequence)
        })
        .expect("the root contains every block");
        let part = |mut block: usize| {
            while self.blocks[block].parent != sequence {
                block = self.blocks[block]
                    .parent
                    .expect("the sequence encloses the block");
            }
            block
        };
        let (block_part, repeat_part) = (part(block), part(cycle_index));
        block_part == repeat_part || (block_part < repeat_part && together(block_part, repeat_part))
    }

    /// A cycle completes only when the execution exports one of its outputs.
    #[must_use]
    pub(crate) fn completes_cycle(&self, execution: &Execution, header: usize) -> bool {
        self.exports(header)
            .any(|consumer| execution.participates(consumer))
    }

    /// Whether one producer occurrence exists in this finite execution.
    #[must_use]
    pub(crate) fn produces(&self, execution: &Execution, producer: ProducerId) -> bool {
        match producer {
            ProducerId::FlowInput(_) => true,
            ProducerId::BlockOutput { block, output } => {
                execution.participates(block)
                    && match self.blocks[block].kind {
                        BlockKind::Question | BlockKind::Choice => {
                            execution.selected(block) == Some(output)
                        }
                        BlockKind::Cycle => {
                            execution.participates(self.exports(block).start + output)
                        }
                        BlockKind::Action | BlockKind::Call => true,
                        BlockKind::Export
                        | BlockKind::Continue
                        | BlockKind::Return
                        | BlockKind::End => false,
                    }
            }
        }
    }

    /// The span of the implicit end block, where a diagnostic about the flow as
    /// a whole lands.
    pub(crate) fn end_span(&self) -> Span {
        self.blocks
            .last()
            .expect("a flow owns the implicit end block")
            .span
    }

    #[must_use]
    pub fn wire(&self, producer: ProducerId) -> &Ident {
        match producer {
            ProducerId::FlowInput(index) => &self.flow_inputs[index],
            ProducerId::BlockOutput { block, output } => &self.blocks[block].outputs[output],
        }
    }

    /// The displayed name of a wire, without internal scope keys or raw prefixes.
    #[must_use]
    pub fn wire_name(&self, wire: &Ident) -> String {
        match self.producer(wire) {
            Some(ProducerId::BlockOutput { block, output }) => self.blocks[block]
                .output_binding(output)
                .ident
                .unraw()
                .to_string(),
            _ => wire.unraw().to_string(),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct CaptureId {
    pub block: usize,
    pub input: usize,
}

/// A capture resolved to the producer occurrence that provided it in one
/// execution.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct CaptureDependency {
    pub producer: ProducerId,
    pub capture: CaptureId,
}

/// The output a question, choice, or cycle with several outputs selected in one
/// execution.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct BranchSelection {
    pub block: usize,
    pub branch: usize,
}

/// Start is implicit; `Return` reaches end. Blocks run in source order.
/// All vectors are sorted and deduplicated; field order defines the derived order.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Execution {
    pub branches: Vec<BranchSelection>,
    pub blocks: Vec<usize>,
    pub dependencies: Vec<CaptureDependency>,
    pub outcome: ExecutionOutcome,
}

/// Whether a repeated cycle reaches each block, computed from the finite
/// executions once per analysis. Blocks of one sequence run in source order.
pub(crate) struct Passes {
    /// Indexed by repeating cycle, then queried block. Non-cycle rows are empty.
    reaching: Vec<Vec<bool>>,
    /// Per block, the hidden choices of the for cycles whose items it needs.
    items: Vec<Vec<usize>>,
}

impl Passes {
    /// Whether an execution reaches `block`: it finishes the flow, repeats a
    /// cycle enclosing `block`, or passes `block` before its repetition.
    #[must_use]
    pub(crate) fn reaches(&self, execution: &Execution, block: usize) -> bool {
        // A for cycle out of items passes its body by.
        if self.items[block]
            .iter()
            .any(|&next| execution.selected(next) == Some(1))
        {
            return false;
        }
        let ExecutionOutcome::Repeat { cycle_index } = execution.outcome else {
            return true;
        };
        self.reaching[cycle_index][block]
    }

    #[must_use]
    pub(crate) fn of(flow: &Flow, executions: &[Execution]) -> Self {
        let mut runs =
            vec![vec![0u64; executions.len().div_ceil(u64::BITS as usize)]; flow.blocks.len()];
        for (index, execution) in executions.iter().enumerate() {
            for &block in &execution.blocks {
                runs[block][index / u64::BITS as usize] |= 1 << (index % u64::BITS as usize);
            }
        }
        let reaching = flow
            .blocks
            .iter()
            .enumerate()
            .map(|(cycle_index, block)| {
                if block.kind == BlockKind::Cycle {
                    (0..flow.blocks.len())
                        .map(|block| {
                            flow.repeat_reaches(cycle_index, block, |first, second| {
                                runs[first]
                                    .iter()
                                    .zip(&runs[second])
                                    .any(|(a, b)| a & b != 0)
                            })
                        })
                        .collect()
                } else {
                    Vec::new()
                }
            })
            .collect();
        let items = (0..flow.blocks.len())
            .map(|block| flow.required_items(block).collect())
            .collect();
        Self { reaching, items }
    }
}

/// The boundary reached by one finite structural execution summary.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum ExecutionOutcome {
    Return { block_index: usize },
    Repeat { cycle_index: usize },
}

impl Execution {
    /// Whether the block runs in this execution.
    #[must_use]
    pub fn participates(&self, block: usize) -> bool {
        self.blocks.binary_search(&block).is_ok()
    }

    /// The selected output, or `None` if the block does not branch or participate.
    #[must_use]
    pub fn selected(&self, block: usize) -> Option<usize> {
        self.branches
            .iter()
            .find(|selection| selection.block == block)
            .map(|selection| selection.branch)
    }
}

/// Derived from dependencies; it does not prescribe the scopes or joins used by
/// lowering.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConvergenceGroup {
    pub branching_block: usize,
    /// Positions of the branching block's outputs, in authored order.
    pub branches: Vec<usize>,
    /// The shared continuation: the authored blocks whose branch set is
    /// exactly `branches`, in authored order. The end block never belongs.
    pub continuation: Vec<usize>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WireMerge {
    pub wire: Ident,
    pub producers: Vec<ProducerId>,
    /// Branch-local blocks, including producers, that must finish before the merge.
    pub before: Vec<usize>,
    /// Its consumers, in source order. Every block in `before` is declared
    /// above every one of them.
    pub after: Vec<usize>,
}

/// Verified serial lowering plan. Its joins are distinct from semantic
/// [`ConvergenceGroup`] records.
#[derive(Clone)]
pub enum ExecutionPlan {
    Cycle {
        index: usize,
        body: Box<ExecutionPlan>,
        /// What runs once the cycle completes: one continuation per declared
        /// output when it declares several, otherwise the one continuation of
        /// its result, or none when it never completes.
        branches: Vec<Branch>,
        /// The shared continuations of several outputs, as for a choice.
        joins: Vec<Join>,
    },
    /// A boundary consumer exporting one declared output of an active cycle.
    Export { index: usize, target: usize },
    /// A completion of the root flow, or a stage transition when its block has a
    /// `transition_target`.
    Return { index: usize },
    /// A repetition of the directly containing cycle, including the hidden one
    /// that ends each iteration of a for cycle.
    Continue { index: usize },
    Action {
        index: usize,
        next: Box<ExecutionPlan>,
    },
    Call {
        index: usize,
        next: Box<ExecutionPlan>,
    },
    Question {
        index: usize,
        branches: Vec<Branch>,
        /// Successive joins from the narrowest execution context outward.
        joins: Vec<Join>,
    },
    Choice {
        index: usize,
        branches: Vec<Branch>,
        /// One join per set of cases that share downstream computation,
        /// ordered by first case.
        joins: Vec<Join>,
    },
    /// The implicit end block and the plan body, whether or not a path reaches it.
    End {
        index: usize,
        body: Box<ExecutionPlan>,
        /// Logical wire names whose alternative producers no common binding
        /// unifies; lowering adds a type gate for each.
        gates: Vec<Ident>,
    },
    /// The branch yields alternative producer values to a join.
    Yield { wires: Vec<Ident>, join: JoinTarget },
}

/// The join a yield enters: an enclosing question, choice, or cycle with several
/// outputs, and the position of the join among that block's joins.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct JoinTarget {
    pub block: usize,
    pub join: usize,
}

/// One verified branch continuation.
pub type Branch = Box<ExecutionPlan>;

/// Wire bindings and continuation shared by branches yielding into a lowering join.
#[derive(Clone)]
pub struct Join {
    /// Output positions yielding here, in authored order. The same position may
    /// also yield to an outer join; codegen must use each yield's target.
    pub branches: Vec<usize>,
    /// Logical wire names, ordered by their first authored producer.
    pub wires: Vec<Ident>,
    pub next: Box<ExecutionPlan>,
}

#[cfg(test)]
mod tests {
    use syn::{ItemFn, parse_quote};

    /// The callee of the first block of a one-call flow.
    fn callee(body: &ItemFn) -> String {
        crate::parse::flow(body).expect("the flow parses").blocks[0].callee()
    }

    #[test]
    fn a_callee_reads_as_the_author_spelled_it() {
        assert_eq!(
            callee(&parse_quote! {
                fn probe(left: i32, right: i32) -> i32 {
                    #[kaa::call("Subtract.")]
                    let end = |left, right| math::difference(left, right);

                    |end| return end;
                }
            }),
            "math::difference"
        );
    }

    #[test]
    fn a_callee_keeps_its_generic_arguments() {
        assert_eq!(
            callee(&parse_quote! {
                fn probe(text: &str) -> u32 {
                    #[kaa::call]
                    let end = |text| str::parse::<u32>(text);

                    |end| return end;
                }
            }),
            "str::parse::<u32>"
        );
        assert_eq!(
            callee(&parse_quote! {
                fn probe() -> Map {
                    #[kaa::call]
                    let end = || HashMap::<String, u32>::new();

                    |end| return end;
                }
            }),
            "HashMap::<String, u32>::new"
        );
        assert_eq!(
            callee(&parse_quote! {
                fn probe(f: F) -> u32 {
                    #[kaa::call]
                    let end = |f| <F as ::core::ops::Fn<(u32,)>>::call(f);

                    |end| return end;
                }
            }),
            "<F as ::core::ops::Fn<(u32,)>>::call"
        );
    }

    #[test]
    fn a_callee_keeps_the_words_of_a_qualified_self_type_apart() {
        assert_eq!(
            callee(&parse_quote! {
                fn probe(text: &str) -> u32 {
                    #[kaa::call]
                    let end = |text| <u32 as FromStr>::from_str(text);

                    |end| return end;
                }
            }),
            "<u32 as FromStr>::from_str"
        );
        assert_eq!(
            callee(&parse_quote! {
                fn probe(bytes: Vec<u8>) -> &'static [u8] {
                    #[kaa::call]
                    let end = |bytes| <Vec<u8> as AsRef<[u8]>>::as_ref(bytes);

                    |end| return end;
                }
            }),
            "<Vec<u8> as AsRef<[u8]>>::as_ref"
        );
        assert_eq!(
            callee(&parse_quote! {
                fn probe(text: &str) -> u32 {
                    #[kaa::call]
                    let end = |text| <u32 as ::core::str::FromStr>::from_str(text);

                    |end| return end;
                }
            }),
            "<u32 as ::core::str::FromStr>::from_str"
        );
    }

    #[test]
    fn a_comment_inside_a_callee_stays_out_of_its_name() {
        assert_eq!(
            callee(
                &syn::parse_str(
                    "fn probe(a: u32) -> u32 {
                        #[kaa::call]
                        let end = |a| math:: /* sneaky */ twice(a);

                        |end| return end;
                    }"
                )
                .expect("the flow parses")
            ),
            "math::twice"
        );
    }
}
