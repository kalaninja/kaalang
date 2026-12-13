//! Parses and validates kaalang flows and datatypes, builds the semantic model
//! a flow's diagram draws, with the arrangement `kaalang-arrange` finds, and
//! lowers flows to Rust.
//!
//! It serves the `kaalang` macro and the renderers, and its API may change in
//! any minor release. Its `source` feature reads flows and types from the text
//! of a source file for the renderers.

use kaalang_model::{Arrangement, SemanticModel};
pub(crate) use kaalang_model::{BlockKind, ProducerId};
use syn::{Error, ItemFn, Result};

use self::analyze::Unconsumed;
#[cfg(feature = "cfg")]
pub use self::cfg_set::CfgSet;
#[cfg(feature = "cfg")]
pub(crate) use self::configure::configure;
#[cfg(any(feature = "source", test))]
pub(crate) use self::model::Built;
#[cfg(feature = "source")]
pub use self::source::{Declared, SourceError, SourceFile, line_and_column};
pub use self::{
    attribute::expand_attribute,
    codegen::expand,
    datatype::{Relationship, TypeDeclaration, type_declaration, type_items, type_name},
    flows::{Declarations, FlowItem, Impl, Owner, declarations, flows},
    model::{Analysis, Block, StageAnalysis},
};
pub(crate) use self::{
    attribute::is_kaalang_attribute,
    choice::choice_match,
    executions::Executions,
    model::{
        Branch, BranchSelection, CaptureDependency, CaptureId, ConvergenceGroup, Execution,
        ExecutionOutcome, ExecutionPlan, Flow, FlowKind, Input, Join, JoinTarget, WireMerge,
    },
};

mod analyze;
mod attribute;
#[cfg(feature = "cfg")]
mod cfg_set;
mod choice;
mod codegen;
mod conditional;
mod configure;
mod datatype;
mod describe;
mod executions;
mod flows;
mod model;
mod names;
mod parse;
mod plan;
mod resolve;
mod scope;
#[cfg(feature = "source")]
mod source;
mod stage;
mod symbolic;
mod topology;

/// Builds the validated semantic model for one kaalang flow function.
///
/// # Errors
///
/// Returns a source-spanned error from [`analyze()`] or [`construct()`].
pub fn build(function: &ItemFn) -> Result<SemanticModel> {
    build_with_options(function, &|_| false)
}

/// Builds a validated model that draws each cycle block `collapsed` accepts
/// as one node, and every block inside it as part of that node.
/// Always validates the expanded diagram before collapsing cycles.
///
/// # Errors
///
/// Returns the same parsing, validation, and topology errors as [`build`].
pub fn build_with_options(
    function: &ItemFn,
    collapsed: &dyn Fn(&Block) -> bool,
) -> Result<SemanticModel> {
    semantic_model(&analyze(function)?, collapsed)
}

/// [`build_with_options()`], keeping the analysis.
#[cfg(any(feature = "source", test))]
pub(crate) fn built(function: &ItemFn, collapsed: &dyn Fn(&Block) -> bool) -> Result<Built> {
    let analysis = analyze(function)?;
    let model = semantic_model(&analysis, collapsed)?;
    Ok(Built { analysis, model })
}

/// The model of an analyzed flow and of each of its stages.
fn semantic_model(
    analysis: &Analysis,
    collapsed: &dyn Fn(&Block) -> bool,
) -> Result<SemanticModel> {
    let mut stages = analysis
        .stages
        .iter()
        .map(|stage| local_model(&stage.analysis, collapsed))
        .collect::<Result<Vec<_>>>()?;
    let model = local_model(analysis, collapsed)?;
    // A stage's start hands over its entry by its wire, and each wire it
    // shares with preparation as preparation provides it.
    for (stage, declared) in stages.iter_mut().zip(&model.flow.stages) {
        stage.flow.parameters = stage
            .flow
            .flow_inputs
            .iter()
            .map(|wire| {
                if *wire == declared.entry {
                    return wire.clone();
                }
                let flow = &model.flow;
                match flow
                    .producer(wire)
                    .expect("a stage's outer wire has a preparation producer")
                {
                    ProducerId::FlowInput(input) => flow.parameters[input].clone(),
                    ProducerId::BlockOutput { block, output } => {
                        flow.blocks[block].outputs[output].label()
                    }
                }
            })
            .collect();
    }
    Ok(SemanticModel { stages, ..model })
}

fn local_model(analysis: &Analysis, collapsed: &dyn Fn(&Block) -> bool) -> Result<SemanticModel> {
    let flow = analysis.drawn();
    let expanded = project(analysis, &|_| false);
    let expanded_arrangement = arrange(analysis, &flow, &expanded)?;
    let blocks = &analysis.flow.blocks;
    let (topology, arrangement) = if blocks
        .iter()
        .any(|block| block.kind == BlockKind::Cycle && collapsed(block))
    {
        let topology = project(analysis, collapsed);
        let arrangement = arrange(analysis, &flow, &topology)?;
        (topology, arrangement)
    } else {
        (expanded, expanded_arrangement)
    };

    Ok(SemanticModel {
        flow,
        topology,
        arrangement,
        stages: Vec::new(),
    })
}

/// Parses and validates a flow and builds its lowering plan, without checking
/// diagram realizability.
///
/// # Errors
///
/// Returns the first syntax, wire, execution, or convergence error at its
/// source span.
pub fn analyze(function: &ItemFn) -> Result<Analysis> {
    analyze_unconsumed(function, Unconsumed::Reject).map(|(analysis, _)| analysis)
}

/// [`analyze()`], which does with a producer no block consumes what
/// `unconsumed` says, and returns the error to report beside the analysis.
pub(crate) fn analyze_unconsumed(
    function: &ItemFn,
    unconsumed: Unconsumed,
) -> Result<(Analysis, Option<Error>)> {
    attribute::flow_attributes(&function.attrs)?;
    if let Some(asyncness) = &function.sig.asyncness {
        return Err(Error::new(
            asyncness.span,
            "kaalang does not support async flows",
        ));
    }
    if let Some(parsed) = parse::staged(function)? {
        return stage::analyze(function, parsed, unconsumed);
    }
    let mut flow = parse::flow(function)?;
    scope::resolve(&mut flow)?;
    resolve::flow(&flow)?;
    analyze_local(function, flow, unconsumed)
}

fn analyze_local(
    function: &ItemFn,
    flow: Flow,
    unconsumed: Unconsumed,
) -> Result<(Analysis, Option<Error>)> {
    let histories = if symbolic::worth_factoring(&flow) {
        Some(symbolic::histories(&flow)?)
    } else {
        None
    };
    // Count the exact finite domain before choosing the comparison strategy.
    let histories =
        histories.filter(|histories| histories.exceeds(symbolic::ENUMERATED_HISTORY_LIMIT));
    let (executions, convergence_groups, merges, execution_plan, reported) =
        if let Some(histories) = histories {
            let (mut executions, groups, merges, reported) =
                symbolic::validate(&flow, unconsumed, histories)?;
            let plan = executions.plan(&flow, &merges);
            (
                Executions::factored(executions),
                groups,
                merges,
                plan,
                reported,
            )
        } else {
            let (executions, groups, merges, passes, reported) = analyze::flow(&flow, unconsumed)?;
            let plan = plan::flow(&flow, &executions, &merges, passes);
            (
                Executions::enumerated(executions),
                groups,
                merges,
                plan,
                reported,
            )
        };

    let analysis = Analysis {
        name: function.sig.ident.clone(),
        parameters: function.sig.inputs.iter().cloned().collect(),
        return_type: function.sig.output.clone(),
        flow,
        execution_plan,
        executions,
        convergence_groups,
        merges,
        stages: Vec::new(),
        common_wires: Vec::new(),
    };
    Ok((analysis, reported))
}

/// Projects an analyzed flow onto its structural topology, drawing each cycle
/// block `collapsed` accepts as one node.
/// Projection is total; [`construct()`] checks whether the topology can be drawn.
#[must_use]
pub fn project(analysis: &Analysis, collapsed: &dyn Fn(&Block) -> bool) -> topology::Topology {
    let blocks = &analysis.flow.blocks;
    let mut collapsed = blocks
        .iter()
        .map(|block| block.kind == BlockKind::Cycle && collapsed(block))
        .collect::<Vec<_>>();
    // A parent precedes its body, so its own facts are ready. A cycle inside a
    // collapsed one is hidden, not collapsed: no node draws it.
    let mut hidden = vec![false; blocks.len()];
    for (index, block) in blocks.iter().enumerate() {
        hidden[index] = block
            .parent
            .is_some_and(|parent| collapsed[parent] || hidden[parent]);
        collapsed[index] &= !hidden[index];
    }
    topology::project(&topology::Analyzed {
        flow: &analysis.flow,
        executions: analysis.executions.summaries(),
        symbolic: analysis.executions.symbolic(),
        merges: &analysis.merges,
        execution_plan: &analysis.execution_plan,
        collapsed,
        hidden,
    })
}

/// Searches for a conforming arrangement of a projected topology and checks the
/// one it finds against an independent verifier.
///
/// # Errors
///
/// Returns a source-spanned error if no valid arrangement exists, or an
/// internal error for inconsistent projection or failed sweep verification.
pub fn construct(analysis: &Analysis, topology: &topology::Topology) -> Result<Arrangement> {
    arrange(analysis, &analysis.arranged(), topology)
}

/// [`construct()`] with the flow as the diagram reads it, drawn once per flow.
fn arrange(
    analysis: &Analysis,
    flow: &kaalang_model::Flow,
    topology: &topology::Topology,
) -> Result<Arrangement> {
    kaalang_arrange::construct(flow, topology)
        .map_err(|refusal| describe::refusal(&analysis.flow, &analysis.merges, topology, refusal))
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use kaalang_model::ProducerId;
    pub(crate) use kaalang_testing::corpus::flow_named as fixture;
    use syn::{FnArg, ItemFn, Pat, ReturnType, Type, parse_quote};

    use super::{
        BlockKind, BranchSelection, Built, CaptureDependency, CaptureId, ConvergenceGroup,
        ExecutionOutcome, ExecutionPlan,
    };

    /// The flow declared by `crates/kaalang/tests/<dir>/<stem>.rs`, named after the file.
    macro_rules! fixture {
        ($dir:literal, $stem:literal) => {
            fixture(
                include_str!(concat!("../../kaalang/tests/", $dir, "/", $stem, ".rs")),
                $stem,
            )
        };
    }

    /// How many times the plan emits one block. The end block is emitted once
    /// when the plan is rooted at it.
    fn count_block(model: &Built, target: usize) -> usize {
        crate::plan::verify::emitted(&model.analysis.execution_plan)
            .iter()
            .filter(|&&block| block == target)
            .count()
    }

    /// The validated model of one inline flow.
    pub(crate) fn model(source: &str) -> Built {
        let function = syn::parse_str(source).expect("the flow parses");
        build(&function).expect("the flow is valid")
    }

    /// [`super::build()`], keeping the analysis.
    pub(crate) fn build(function: &ItemFn) -> syn::Result<Built> {
        super::built(function, &|_| false)
    }

    fn end_body(plan: &ExecutionPlan) -> &ExecutionPlan {
        let ExecutionPlan::End { body, .. } = plan else {
            panic!("the verified plan must be rooted at end")
        };
        body
    }

    /// The message a rejected flow is built with.
    pub(crate) fn message(function: &ItemFn) -> String {
        build(function)
            .err()
            .expect("the flow is rejected")
            .to_string()
    }

    /// The diagnostic every flow that opens a second branch too early reports.
    pub(crate) fn branch_placement(kind: &str, description: &str) -> String {
        format!(
            "this kaalang block runs while the branches of the {kind} `{description}` are still separate; give it an input from one branch, or merge those branches above it"
        )
    }

    fn group(
        branching_block: usize,
        branches: &[usize],
        continuation: &[usize],
    ) -> ConvergenceGroup {
        ConvergenceGroup {
            branching_block,
            branches: branches.to_vec(),
            continuation: continuation.to_vec(),
        }
    }

    /// Builds the flow and checks its exact convergence groups. The end block
    /// is never a continuation member, so no group may mention the last block.
    fn assert_groups(function: &ItemFn, expected: &[ConvergenceGroup]) {
        let model = build(function).expect("the flow is valid");
        let end = model.analysis.flow.blocks.len() - 1;
        assert_eq!(model.analysis.convergence_groups, expected);
        for recorded in &model.analysis.convergence_groups {
            assert!(
                !recorded.continuation.contains(&end),
                "the end block is not a computational continuation member"
            );
        }
    }

    /// Expansion arranges a flow without its text, a diagram with it: every
    /// search and check must decide alike on both.
    #[test]
    fn expansion_arranges_every_corpus_flow_as_its_diagram_does() {
        use kaalang_testing::corpus::{Suite, corpus};

        for (name, function, _) in corpus(Suite::All) {
            let Ok(analysis) = crate::analyze(&function) else {
                continue;
            };
            let stages = analysis.stages.iter().map(|stage| &*stage.analysis);
            for part in std::iter::once(&analysis).chain(stages) {
                let topology = crate::project(part, &|_| false);
                let arranged = kaalang_arrange::construct(&part.arranged(), &topology);
                let drawn = kaalang_arrange::construct(&part.drawn(), &topology);
                assert_eq!(format!("{arranged:?}"), format!("{drawn:?}"), "{name}");
            }
        }
    }

    #[test]
    fn cycle_examples_have_one_verified_body_per_authored_block() {
        for function in [
            fixture!("flow/cycle", "count_to"),
            fixture!("flow/cycle", "merged_exit"),
            fixture!("flow/cycle", "nested_search"),
            fixture!("flow/cycle", "empty_cycle"),
            fixture!("flow/cycle", "repeat_until_done"),
            fixture!("flow/cycle", "nested_cycles"),
            fixture!("flow/cycle", "nested_unconditional_cycles"),
        ] {
            let name = &function.sig.ident;
            let model = build(&function).unwrap_or_else(|error| panic!("{name}: {error}"));
            for block in 0..model.analysis.flow.blocks.len() {
                assert_eq!(count_block(&model, block), 1, "{name}: block {block}");
            }
        }
    }

    #[test]
    fn a_flow_input_named_end_still_needs_an_explicit_return() {
        let function: ItemFn = parse_quote! {
            fn identity(end: u8) -> u8 {
                |end| return end;
            }
        };

        let model = build(&function).expect("the zero-computation flow is valid");
        assert_eq!(model.analysis.flow.flow_inputs, ["end"]);
        assert_eq!(model.analysis.flow.blocks.len(), 2);
        assert_eq!(model.analysis.executions.len(), 1);
        assert_eq!(model.analysis.executions[0].blocks, [0]);
        assert_eq!(model.analysis.executions[0].dependencies.len(), 1);
        assert!(matches!(
            end_body(&model.analysis.execution_plan),
            ExecutionPlan::Return { index: 0 }
        ));
    }

    #[test]
    fn a_flow_without_a_root_return_is_rejected() {
        assert_eq!(
            message(&parse_quote! {
                fn nothing() {}
            }),
            "this kaalang execution reaches the end of the flow without `return`"
        );
    }

    #[test]
    fn an_unconditional_cycle_may_repeat_without_reaching_end() {
        let function: ItemFn = parse_quote! {
            fn forever() -> usize {
                #[kaa::cycle("Repeat forever")]
                loop {
                    continue;
                };
            }
        };

        let model = build(&function).expect("the diverging flow is valid");
        assert_eq!(model.analysis.flow.blocks[0].kind, BlockKind::Cycle);
        assert_eq!(
            model.analysis.executions[0].outcome,
            ExecutionOutcome::Repeat { cycle_index: 0 }
        );
        assert!(matches!(
            end_body(&model.analysis.execution_plan),
            ExecutionPlan::Cycle { index: 0, body, .. }
                if matches!(body.as_ref(), ExecutionPlan::Continue { index: 1 })
        ));

        let model = build(&fixture!("flow/cycle", "repeat_until_done"))
            .expect("the cycle may either repeat or finish");
        assert_eq!(
            model
                .analysis
                .executions
                .iter()
                .map(|execution| execution.outcome)
                .collect::<BTreeSet<_>>(),
            BTreeSet::from([
                ExecutionOutcome::Return { block_index: 6 },
                ExecutionOutcome::Repeat { cycle_index: 1 },
            ])
        );
    }

    #[test]
    fn wildcard_is_not_a_flow_input_but_underscore_name_is() {
        let function: ItemFn = parse_quote! {
            fn discard(_: u8, _value: u8) {
                return;
            }
        };

        let model = build(&function).expect("both ignored parameter forms are valid");
        assert_eq!(model.analysis.flow.flow_inputs.len(), 1);
        assert_eq!(model.analysis.flow.flow_inputs[0], "_value");
        assert!(matches!(
            model.analysis.parameters.as_slice(),
            [FnArg::Typed(wildcard), FnArg::Typed(named)]
                if matches!(wildcard.pat.as_ref(), Pat::Wild(_))
                    && matches!(named.pat.as_ref(), Pat::Ident(binding) if binding.ident == "_value")
        ));
    }

    #[test]
    fn preserves_authored_descriptions_and_case_order() {
        let function: ItemFn = parse_quote! {
            fn choose(input: usize) -> usize {
                #[kaa::choice("  Choose a path  ")]
                #[kaa::case("Первый")]
                #[kaa::case("Second & final")]
                let (left, right) = |input| {
                    match input {
                        0 => input,
                        _ => input,
                    }
                };

                #[kaa::action("Use the first path")]
                let result = |left| { left };

                #[kaa::action("Use the second path")]
                let result = |right| { right };

                |result| return result;
            }
        };

        let model = build(&function).expect("the flow is valid");
        let choice = &model.analysis.flow.blocks[0];

        assert_eq!(model.analysis.name, "choose");
        assert_eq!(model.analysis.parameters.len(), 1);
        let FnArg::Typed(parameter) = &model.analysis.parameters[0] else {
            panic!("the parameter must be typed")
        };
        let Pat::Ident(parameter) = parameter.pat.as_ref() else {
            panic!("the parameter must retain its authored name")
        };
        assert_eq!(parameter.ident, "input");
        let ReturnType::Type(_, return_type) = &model.analysis.return_type else {
            panic!("the return type must be preserved")
        };
        let Type::Path(return_type) = return_type.as_ref() else {
            panic!("the return type must remain a path")
        };
        assert!(return_type.path.is_ident("usize"));
        assert_eq!(choice.kind, BlockKind::Choice);
        assert_eq!(choice.description.as_deref(), Some("  Choose a path  "));
        assert_eq!(choice.case_descriptions, ["Первый", "Second & final"]);
        assert!(matches!(
            end_body(&model.analysis.execution_plan),
            ExecutionPlan::Choice {
                branches,
                joins,
                ..
            } if branches.len() == 2 && joins.len() == 1
        ));
    }

    #[test]
    fn records_alternative_producers_against_each_execution() {
        let function: ItemFn = parse_quote! {
            fn choose(condition: bool) -> u32 {
                #[kaa::question("Choose a value")]
                let (yes, no) = |condition| { condition };

                #[kaa::action("Build the yes value")]
                let selected = |yes| { 1 };

                #[kaa::action("Build the no value")]
                let selected = |no| { 2 };

                |selected| return selected;
            }
        };

        let model = build(&function).expect("the alternative producers are valid");
        assert_eq!(model.analysis.flow.blocks[1].outputs[0], "selected");
        assert_eq!(model.analysis.flow.blocks[2].outputs[0], "selected");
        assert_eq!(model.analysis.flow.blocks[3].inputs[0].ident, "selected");

        let [yes, no] = model.analysis.executions.as_slice() else {
            panic!("a question has two executions")
        };
        assert_eq!(
            yes.branches,
            [BranchSelection {
                block: 0,
                branch: 0
            }]
        );
        assert_eq!(
            no.branches,
            [BranchSelection {
                block: 0,
                branch: 1
            }]
        );
        assert_eq!(yes.blocks, [0, 1, 3]);
        assert_eq!(no.blocks, [0, 2, 3]);
        let shared = CaptureId { block: 3, input: 0 };
        assert!(yes.dependencies.contains(&CaptureDependency {
            producer: ProducerId::BlockOutput {
                block: 1,
                output: 0
            },
            capture: shared,
        }));
        assert!(no.dependencies.contains(&CaptureDependency {
            producer: ProducerId::BlockOutput {
                block: 2,
                output: 0
            },
            capture: shared,
        }));
    }

    #[test]
    fn records_one_shared_consumer_and_orders_join_wires_by_producer() {
        let function: ItemFn = parse_quote! {
            fn choose(condition: bool) -> (u32, u32) {
                #[kaa::question("Choose values")]
                let (yes, no) = |condition| { condition };

                #[kaa::action("Build the yes values")]
                let (first, second) = |yes| { (1, 2) };

                #[kaa::action("Build the no values")]
                let (first, second) = |no| { (3, 4) };

                |second, first| return (first, second);
            }
        };

        let model = build(&function).expect("the alternative producers are valid");
        let ExecutionPlan::Question { joins, .. } = end_body(&model.analysis.execution_plan) else {
            panic!("the question must record its join")
        };
        let [join] = joins.as_slice() else {
            panic!("the question must record one join")
        };

        assert_eq!(join.branches, [0, 1]);
        assert_eq!(
            join.wires
                .iter()
                .map(ToString::to_string)
                .collect::<Vec<_>>(),
            ["first", "second"]
        );
        assert_eq!(count_block(&model, 3), 1);
        assert_eq!(count_block(&model, 4), 1);
    }

    #[test]
    fn blocks_sharing_no_wire_form_one_execution_in_source_order() {
        let function: ItemFn = parse_quote! {
            fn pair(input: u32) -> (u32, u32) {
                #[kaa::action("Produce the first result")]
                let first = |&input| { *input };

                #[kaa::action("Produce the second result")]
                let second = |&input| { *input + 1 };

                |first, second| return (first, second);
            }
        };

        let model = build(&function).expect("independent borrowers are valid");
        assert_eq!(model.analysis.executions.len(), 1);
        assert_eq!(model.analysis.executions[0].blocks, [0, 1, 2]);
        assert!(matches!(
            end_body(&model.analysis.execution_plan),
            ExecutionPlan::Action { index: 0, next }
                if matches!(next.as_ref(), ExecutionPlan::Action { index: 1, next }
                    if matches!(next.as_ref(), ExecutionPlan::Return { index: 2 }))
        ));
    }

    /// The second question opens its branches only once the first question's
    /// branches have merged, so both bodies are still emitted once.
    #[test]
    fn successive_questions_share_every_body() {
        let function = fixture!("flow/wire", "independent_questions");
        let model = build(&function).expect("the merged value precedes the second question");
        assert_eq!(model.analysis.executions.len(), 4);
        assert!(matches!(
            end_body(&model.analysis.execution_plan),
            ExecutionPlan::Question { index: 0, .. }
        ));
        for block in 0..model.analysis.flow.blocks.len() {
            assert_eq!(count_block(&model, block), 1);
        }
    }

    #[test]
    fn shared_computation_runs_where_it_is_written() {
        let function: ItemFn = parse_quote! {
            fn route(condition: bool, seed: u32) -> u32 {
                #[kaa::action("Prepare a shared value")]
                let prepared = |seed| { seed };

                #[kaa::question("Which way?")]
                let (yes, no) = |condition| { condition };

                #[kaa::action("Use it on the yes branch")]
                let result = |yes, &prepared| { *prepared };

                #[kaa::action("Use it on the no branch")]
                let result = |no, prepared| { prepared + 1 };

                |result| return result;
            }
        };

        let model = build(&function).expect("the flow is valid");
        assert_eq!(model.analysis.executions.len(), 2);
        assert!(matches!(
            end_body(&model.analysis.execution_plan),
            ExecutionPlan::Action { index: 0, next }
                if matches!(next.as_ref(), ExecutionPlan::Question { index: 1, joins, .. } if !joins.is_empty())
        ));
    }

    #[test]
    fn records_nested_join_topology() {
        let function: ItemFn = parse_quote! {
            fn route(condition: bool, value: usize) -> usize {
                #[kaa::question("Take the branching path?")]
                let (yes, no) = |condition, &value| { condition };

                #[kaa::choice("Which branch?")]
                #[kaa::case("First")]
                #[kaa::case("Second")]
                #[kaa::case("Third")]
                let (first, second, third) = |yes, value| {
                    match value {
                        0 => (),
                        1 => (),
                        _ => (),
                    }
                };

                #[kaa::action("Build the first value")]
                let selected = |first| { 1 };

                #[kaa::action("Build the second value")]
                let selected = |second| { 2 };

                #[kaa::action("Produce the third result")]
                let result = |third| { 3 };

                #[kaa::action("Produce the selected result")]
                let result = |selected| { selected };

                #[kaa::action("Produce the no-branch result")]
                let result = |no| { 0 };

                |result| return result;
            }
        };

        let model = build(&function).expect("the flow is valid");
        assert_eq!(model.analysis.executions.len(), 4);
        let ExecutionPlan::Question {
            index,
            branches,
            joins,
        } = end_body(&model.analysis.execution_plan)
        else {
            panic!("the root question must join its results")
        };
        let [yes, no] = branches.as_slice() else {
            panic!("a question declares two branches")
        };
        let [root_join] = joins.as_slice() else {
            panic!("the root question must record one join")
        };
        assert_eq!(*index, 0);
        assert!(matches!(
            no.as_ref(),
            ExecutionPlan::Action { index: 6, next }
                if matches!(next.as_ref(), ExecutionPlan::Yield { wires, .. } if wires == &["result"])
        ));
        assert_eq!(root_join.branches, [0, 1]);
        assert_eq!(root_join.wires, ["result"]);
        assert!(matches!(
            root_join.next.as_ref(),
            ExecutionPlan::Return { index: 7 }
        ));

        let ExecutionPlan::Choice {
            index,
            branches,
            joins,
        } = yes.as_ref()
        else {
            panic!("the yes branch must contain the choice")
        };
        assert_eq!(*index, 1);
        assert_eq!(branches.len(), 3);
        assert!(matches!(
            branches[0].as_ref(),
            ExecutionPlan::Action { index: 2, next }
                if matches!(next.as_ref(), ExecutionPlan::Yield { wires, .. } if wires == &["selected"])
        ));
        assert!(matches!(
            branches[1].as_ref(),
            ExecutionPlan::Action { index: 3, next }
                if matches!(next.as_ref(), ExecutionPlan::Yield { wires, .. } if wires == &["selected"])
        ));
        assert!(matches!(
            branches[2].as_ref(),
            ExecutionPlan::Action { index: 4, next }
                if matches!(next.as_ref(), ExecutionPlan::Yield { wires, .. } if wires == &["result"])
        ));
        let [selected_join] = joins.as_slice() else {
            panic!("the first two cases share one nested join")
        };
        assert_eq!(selected_join.branches, [0, 1]);
        assert_eq!(selected_join.wires, ["selected"]);
        assert!(matches!(
            selected_join.next.as_ref(),
            ExecutionPlan::Action { index: 5, next }
                if matches!(next.as_ref(), ExecutionPlan::Yield { wires, .. } if wires == &["result"])
        ));
        assert_eq!(count_block(&model, 8), 1);
    }

    /// The second question opens its own branches while the first question's
    /// are still separate, which is reported before the three executions that
    /// would reach the flow boundary without returning.
    #[test]
    fn rejects_a_conjunction_of_independent_branch_outputs() {
        let function: ItemFn = parse_quote! {
            fn both(left: bool, right: bool) -> u8 {
                #[kaa::question("Left?")]
                let (a, _b) = |left| { left };
                #[kaa::question("Right?")]
                let (c, _d) = |right| { right };
                #[kaa::action("Both")]
                let result = |a, c| { 1 };
                |result| return result;
            }
        };

        assert_eq!(message(&function), branch_placement("question", "Left?"));
    }

    #[test]
    fn rejects_branch_local_access_to_a_name_with_alternative_producers() {
        let function: ItemFn = parse_quote! {
            fn route(outer: bool, inner: bool) -> u8 {
                #[kaa::question("Choose the source")]
                let (yes, no) = |outer| { outer };

                #[kaa::action("Prepare the nested branch")]
                let (trigger, branch_gate) = |no| { ((), ()) };

                #[kaa::question("Choose the control output")]
                let (shared, skip) = |trigger, inner| { inner };

                #[kaa::action("Produce borrowable data")]
                let (shared, borrow_gate) = |yes| { ((), ()) };

                #[kaa::action("Consume the nested control")]
                let result = |shared, branch_gate| { 1 };

                #[kaa::action("Consume the other nested control")]
                let result = |skip, branch_gate| { 2 };

                #[kaa::action("Borrow only the action output")]
                let result = |&shared, borrow_gate| { 3 };

                |result| return result;
            }
        };

        assert_eq!(
            message(&function),
            "a kaalang wire with alternative producers merges before every capture; a branch-local value needs its own name"
        );
    }

    #[test]
    fn one_choice_may_own_disjoint_joins_inside_a_full_join() {
        let function: ItemFn = parse_quote! {
            fn route(value: u8) -> u8 {
                #[kaa::choice("Which group?")]
                #[kaa::case("First of the left group")]
                #[kaa::case("Second of the left group")]
                #[kaa::case("Direct result")]
                #[kaa::case("First of the right group")]
                #[kaa::case("Second of the right group")]
                let (a, b, done, c, d) = |value| {
                    match value {
                        0 => (),
                        1 => (),
                        2 => (),
                        3 => (),
                        _ => (),
                    }
                };

                #[kaa::action("Build the left value from a")]
                let left = |a| { 1 };

                #[kaa::action("Build the left value from b")]
                let left = |b| { 2 };

                #[kaa::action("Produce the direct result")]
                let result = |done| { 3 };

                #[kaa::action("Build the right value from c")]
                let right = |c| { 4 };

                #[kaa::action("Build the right value from d")]
                let right = |d| { 5 };

                #[kaa::action("Use the left value")]
                let result = |left| { left };

                #[kaa::action("Use the right value")]
                let result = |right| { right };

                |result| return result;
            }
        };

        let model = build(&function).expect("two disjoint joins are valid");
        assert_eq!(model.analysis.executions.len(), 5);
        let ExecutionPlan::Choice {
            branches, joins, ..
        } = end_body(&model.analysis.execution_plan)
        else {
            panic!("the root must be the choice")
        };
        assert!(matches!(
            branches[2].as_ref(),
            ExecutionPlan::Action { index: 3, next }
                if matches!(next.as_ref(), ExecutionPlan::Yield { wires, .. } if wires == &["result"])
        ));
        assert_eq!(joins.len(), 3);
        let left = joins.iter().find(|join| join.wires == ["left"]).unwrap();
        let right = joins.iter().find(|join| join.wires == ["right"]).unwrap();
        let result = joins.iter().find(|join| join.wires == ["result"]).unwrap();
        assert_eq!(left.branches, [0, 1]);
        assert_eq!(right.branches, [3, 4]);
        assert_eq!(result.branches, [0, 1, 2, 3, 4]);
        assert!(matches!(
            left.next.as_ref(),
            ExecutionPlan::Action { index: 6, .. }
        ));
        assert!(matches!(
            right.next.as_ref(),
            ExecutionPlan::Action { index: 7, .. }
        ));
        assert!(matches!(
            result.next.as_ref(),
            ExecutionPlan::Return { index: 8 }
        ));
        for block in 0..10 {
            assert_eq!(count_block(&model, block), 1, "block {block}");
        }
        assert!(
            model
                .analysis
                .executions
                .iter()
                .all(|execution| execution.blocks.contains(&0))
        );
    }

    #[test]
    fn a_partial_continuation_may_feed_a_wider_merge() {
        build(&fixture!(
            "flow/wire",
            "nested_branch_passes_a_question_join"
        ))
        .expect("all result producers meet at one valid merge");

        let source = include_str!(
            "../../kaalang/tests/flow/wire/compile_fail/nested_branch_passes_a_case_join.rs"
        )
        .replace("let (join, skip)", "let (skip, join)");
        build(&fixture(&source, "invalid"))
            .expect("an adjacent partial continuation may feed the wider ready merge");
    }

    #[test]
    fn a_shared_continuation_may_have_two_independent_entries() {
        assert_groups(
            &fixture!("flow/wire", "independent_entry_blocks"),
            &[group(0, &[0, 1], &[3, 4, 5])],
        );
    }

    #[test]
    fn one_choice_may_own_two_disjoint_groups_around_independent_cases() {
        let function: ItemFn = parse_quote! {
            fn route(value: u8) -> u8 {
                #[kaa::choice("Which group?")]
                #[kaa::case("Independent before both groups")]
                #[kaa::case("First of the left group")]
                #[kaa::case("Second of the left group")]
                #[kaa::case("Independent between the groups")]
                #[kaa::case("First of the right group")]
                #[kaa::case("Second of the right group")]
                let (first, a, b, between, c, d) = |value| {
                    match value {
                        0 => (),
                        1 => (),
                        2 => (),
                        3 => (),
                        4 => (),
                        _ => (),
                    }
                };

                #[kaa::action("Produce the first independent result")]
                let result = |first| { 0 };

                #[kaa::action("Build the left value from a")]
                let left = |a| { 1 };

                #[kaa::action("Build the left value from b")]
                let left = |b| { 2 };

                #[kaa::action("Produce the independent result between the groups")]
                let result = |between| { 3 };

                #[kaa::action("Build the right value from c")]
                let right = |c| { 4 };

                #[kaa::action("Build the right value from d")]
                let right = |d| { 5 };

                #[kaa::action("Use the left value")]
                let result = |left| { left };

                #[kaa::action("Use the right value")]
                let result = |right| { right };

                |result| return result;
            }
        };

        assert_groups(
            &function,
            &[
                group(0, &[0, 1, 2, 3, 4, 5], &[9]),
                group(0, &[1, 2], &[7]),
                group(0, &[4, 5], &[8]),
            ],
        );
    }

    #[test]
    fn nested_questions_each_own_a_group_over_the_shared_consumer() {
        assert_groups(
            &fixture!("flow/wire", "nested_convergence"),
            &[group(0, &[0, 1], &[5, 6]), group(1, &[0, 1], &[5, 6])],
        );
    }

    #[test]
    fn branches_of_unequal_depth_have_one_shared_entry() {
        assert_groups(
            &fixture!("flow/wire", "uneven_depth"),
            &[group(0, &[0, 1], &[4, 5])],
        );
    }

    /// The selected-value merge closes the outer question before its end value
    /// joins the early branch at the single return.
    #[test]
    fn nested_questions_may_share_one_result_merge() {
        assert_groups(
            &fixture!("flow/wire", "effect_before_a_nested_terminal_branch"),
            &[group(1, &[0, 1], &[6, 7]), group(2, &[0, 1], &[7])],
        );
    }

    /// The setup block feeds both branches and the shared consumer, but
    /// nothing it does depends on the question, so it stays outside the group.
    #[test]
    fn a_setup_block_stays_outside_the_continuation_it_feeds() {
        let function: ItemFn = parse_quote! {
            fn route(condition: bool, seed: u32) -> u32 {
                #[kaa::action("Prepare a shared value")]
                let prepared = |seed| { seed };

                #[kaa::question("Which way?")]
                let (yes, no) = |condition| { condition };

                #[kaa::action("Use it on the yes branch")]
                let selected = |yes, &prepared| { *prepared };

                #[kaa::action("Use it on the no branch")]
                let selected = |no, &prepared| { *prepared + 1 };

                #[kaa::action("Combine the selected and prepared values")]
                let result = |selected, prepared| { selected + prepared };
                |result| return result;
            }
        };

        assert_groups(&function, &[group(1, &[0, 1], &[4, 5])]);
    }

    #[test]
    fn a_shared_block_preceded_by_another_is_not_an_entry() {
        assert_groups(
            &fixture!("flow/wire", "staged_convergence"),
            &[group(0, &[0, 1], &[3, 4])],
        );
    }

    #[test]
    fn alternative_producers_captured_by_return_form_a_group() {
        assert_groups(
            &fixture!("flow/question", "run_question"),
            &[group(0, &[0, 1], &[3])],
        );
    }

    #[test]
    fn a_terminal_case_stays_outside_the_group_it_follows() {
        assert_groups(
            &fixture!("flow/wire", "convergence_before_a_terminal_case"),
            &[group(0, &[0, 1], &[4]), group(0, &[0, 1, 2], &[5])],
        );
    }

    #[test]
    fn gates_alternative_producers_that_no_binding_unifies() {
        let unified: ItemFn = parse_quote! {
            fn choose(condition: bool) -> u32 {
                #[kaa::question("Choose a value")]
                let (yes, no) = |condition| { condition };

                #[kaa::action("Build the yes value")]
                let (selected, _tag) = |yes| { (1, 1u8) };

                #[kaa::action("Build the no value")]
                let (selected, _tag) = |no| { (2, 2) };

                |selected| return selected;
            }
        };
        let ExecutionPlan::End { gates, .. } = build(&unified)
            .expect("the flow is valid")
            .analysis
            .execution_plan
        else {
            panic!("the plan is rooted at end")
        };
        assert!(gates.is_empty(), "the join also unifies the unused wire");

        let terminal: ItemFn = parse_quote! {
            fn choose(condition: bool) {
                #[kaa::question("Choose a value")]
                let (yes, no) = |condition| { condition };

                #[kaa::action("Build the yes value")]
                let (result, _tag) = |yes| { ((), 1u8) };

                |result| return result;

                #[kaa::action("Build the no tag before diverging")]
                let (_tag, repeat) = |no| { (2u8, ()) };

                #[kaa::cycle("Keep the other route open")]
                |repeat| loop {
                    continue;
                };
            }
        };
        let ExecutionPlan::End { gates, .. } = build(&terminal)
            .expect("the flow is valid")
            .analysis
            .execution_plan
        else {
            panic!("the plan is rooted at end")
        };
        assert_eq!(gates, ["_tag"]);
    }

    /// Outside a cycle with several outputs only its own selection decides:
    /// a selection in its body converges inside the body or not at all.
    #[test]
    fn a_body_selection_converges_only_inside_its_cycle() {
        let model =
            build(&fixture!("flow/cycle", "alternative_outputs")).expect("the flow is valid");
        let end = model.analysis.flow.blocks[0]
            .cycle_end
            .expect("the flow opens with its cycle");
        for group in &model.analysis.convergence_groups {
            if (1..end).contains(&group.branching_block) {
                assert!(
                    group.continuation.iter().all(|&block| block < end),
                    "{group:?}"
                );
            }
        }
    }

    /// The question belongs to the wider group, so it is outside the partial
    /// group's continuation, yet every execution reaching that entry block
    /// reaches the question too.
    #[test]
    fn a_question_of_a_wider_group_may_follow_a_partial_merge() {
        assert_groups(
            &fixture!("flow/wire", "question_after_a_partial_merge"),
            &[
                group(0, &[0, 1], &[3]),
                group(0, &[0, 1, 2], &[5, 6, 7, 8]),
                group(5, &[0, 1], &[8]),
            ],
        );
    }

    /// The question captures the first entry's output and implicitly waits for
    /// the second entry too, because its selected blocks consume that output.
    #[test]
    fn a_question_of_the_shared_continuation_may_follow_one_of_two_entries() {
        assert_groups(
            &fixture!("flow/wire", "question_after_one_entry_block"),
            &[
                group(0, &[0, 1], &[3, 4, 5, 6, 7, 8]),
                group(5, &[0, 1], &[8]),
            ],
        );
    }

    /// The reporting question follows the merges implicitly and becomes the
    /// shared continuation's entry. The counted amount remains ordinary data,
    /// so the quiet branch may leave it uncaptured.
    #[test]
    fn a_branch_may_capture_a_merged_value_of_a_shared_continuation() {
        assert_groups(
            &fixture!("flow/wire", "a_branch_captures_a_merged_value"),
            &[group(0, &[0, 1], &[4, 5, 6]), group(3, &[0, 1], &[6])],
        );
    }
}
