//! Resolves stage interfaces and checks each local sequence and their finite graph.

use std::collections::{BTreeSet, VecDeque};

use proc_macro2::Ident;
use syn::{Error, FnArg, ItemFn, Pat, Result};

use crate::{
    ProducerId,
    analyze::Unconsumed,
    analyze_local,
    model::{Analysis, Execution, ExecutionOutcome, ExecutionPlan, Flow, StageAnalysis},
    parse::ParsedStaged,
    plan, resolve, scope,
};

pub(crate) fn available(flow: &Flow, route: &Execution, name: &Ident) -> bool {
    flow.flow_inputs.contains(name)
        || flow.blocks.iter().enumerate().any(|(block, declaration)| {
            declaration.parent.is_none()
                && declaration
                    .outputs
                    .iter()
                    .enumerate()
                    .any(|(output, wire)| {
                        wire == name
                            && flow.produces(route, ProducerId::BlockOutput { block, output })
                    })
        })
}

/// Wires retained by preparation's outer scope, and the block where initial
/// transitions begin. A transition bypassing a join keeps that join's locals
/// inside preparation; only the common prefix can surround the dispatcher.
pub(crate) fn preparation_scope(flow: &Flow, mut plan: &ExecutionPlan) -> (BTreeSet<Ident>, usize) {
    let mut wires = flow.flow_inputs.iter().cloned().collect::<BTreeSet<_>>();
    loop {
        match plan {
            ExecutionPlan::End { body, .. } => plan = body,
            ExecutionPlan::Action { index, next } | ExecutionPlan::Call { index, next } => {
                wires.extend(flow.blocks[*index].outputs.iter().cloned());
                plan = next;
            }
            ExecutionPlan::Cycle {
                index, branches, ..
            } if flow.blocks[*index].branch_count() == 0 => {
                wires.extend(flow.blocks[*index].outputs.iter().cloned());
                let Some(branch) = branches.first() else {
                    return (wires, *index);
                };
                plan = branch;
            }
            ExecutionPlan::Question {
                index,
                branches,
                joins,
            }
            | ExecutionPlan::Choice {
                index,
                branches,
                joins,
            }
            | ExecutionPlan::Cycle {
                index,
                branches,
                joins,
                ..
            } => {
                let Some((join, earlier)) = joins.split_last() else {
                    return (wires, *index);
                };
                let mut before_join = Vec::new();
                for branch in branches {
                    plan::serial_order(branch, &mut before_join);
                }
                for join in earlier {
                    plan::serial_order(&join.next, &mut before_join);
                }
                if before_join
                    .iter()
                    .any(|&block| flow.blocks[block].transition_target.is_some())
                {
                    return (wires, *index);
                }
                wires.extend(join.wires.iter().cloned());
                plan = &join.next;
            }
            ExecutionPlan::Return { index }
            | ExecutionPlan::Continue { index }
            | ExecutionPlan::Export { index, .. } => return (wires, *index),
            ExecutionPlan::Yield { .. } => {
                unreachable!("preparation's outer scope does not yield to another join")
            }
        }
    }
}

fn targets(analysis: &Analysis) -> impl Iterator<Item = usize> + '_ {
    analysis.executions.summaries().iter().filter_map(|route| {
        let ExecutionOutcome::Return { block_index } = route.outcome else {
            return None;
        };
        analysis.flow.blocks[block_index].transition_target
    })
}

/// Stages in the order preparation's transitions first visit them; a stage
/// missing from it is unreachable. Rust infers an entry's type from the first
/// constructor it checks, and a stage's first constructor is in preparation or
/// an earlier visited stage, so the dispatcher emits its arms in this order.
pub(crate) fn visit_order(preparation: &Analysis, stages: &[StageAnalysis]) -> Vec<usize> {
    let mut visited = vec![false; stages.len()];
    let mut order = Vec::new();
    let mut queue = targets(preparation).collect::<VecDeque<_>>();
    while let Some(stage) = queue.pop_front() {
        if std::mem::replace(&mut visited[stage], true) {
            continue;
        }
        order.push(stage);
        queue.extend(targets(&stages[stage].analysis));
    }
    order
}

fn mutable_outer(function: &ItemFn, preparation: &Flow, name: &Ident) -> bool {
    match preparation.producer(name) {
        Some(ProducerId::BlockOutput { block, output }) => {
            preparation.blocks[block].output_binding(output).mutability.is_some()
        }
        // Same-named parameters under `cfg` provide one wire; rustc rejects
        // the `&mut` under a `cfg` whose parameter is not `mut`.
        Some(ProducerId::FlowInput(_)) => function
            .sig
            .inputs
            .iter()
            .filter(|argument| crate::parse::flow_input(argument).is_ok_and(|input| input == *name))
            .any(|argument| match argument {
                FnArg::Typed(argument) => matches!(argument.pat.as_ref(), Pat::Ident(binding) if binding.mutability.is_some()),
                FnArg::Receiver(receiver) => crate::parse::receiver_capture(receiver).2,
            }),
        None => false,
    }
}

/// Analyzes preparation and every stage. The first producer no block consumes
/// is reported before any error found after it.
pub(crate) fn analyze(
    function: &ItemFn,
    parsed: ParsedStaged,
    unconsumed: Unconsumed,
) -> Result<(Analysis, Option<Error>)> {
    let mut reported = None;
    match parts(function, parsed, unconsumed, &mut reported) {
        Ok(analysis) => Ok((analysis, reported)),
        Err(later) => Err(reported.unwrap_or(later)),
    }
}

#[allow(clippy::too_many_lines)] // Coordinates local analyses with the shared preparation boundary.
fn parts(
    function: &ItemFn,
    mut parsed: ParsedStaged,
    unconsumed: Unconsumed,
    reported: &mut Option<Error>,
) -> Result<Analysis> {
    scope::resolve(&mut parsed.preparation)?;
    resolve::flow(&parsed.preparation)?;
    let (preliminary, _) = analyze_local(function, parsed.preparation, Unconsumed::Accept)?;
    let (outer, _) = preparation_scope(&preliminary.flow, &preliminary.execution_plan);
    let mut preparation = preliminary.flow;
    let candidates = preparation
        .flow_inputs
        .iter()
        .cloned()
        .chain(
            preparation
                .blocks
                .iter()
                .filter(|block| block.parent.is_none())
                .flat_map(|block| block.outputs.iter().cloned()),
        )
        .collect::<BTreeSet<_>>();
    let entry_names = parsed
        .stages
        .iter()
        .map(|stage| stage.entry.clone())
        .collect::<BTreeSet<_>>();
    let provided = preliminary.executions.common_on_completion(
        &preparation,
        candidates.difference(&entry_names).cloned().collect(),
    );
    let common = provided
        .intersection(&outer)
        .cloned()
        .collect::<BTreeSet<_>>();

    let mut stages = Vec::new();
    let mut used_common = BTreeSet::new();
    for mut stage in parsed.stages.drain(..) {
        stage
            .flow
            .flow_inputs
            .retain(|name| name == &stage.entry || common.contains(name));
        scope::resolve(&mut stage.flow)?;
        for input in stage.flow.blocks.iter().flat_map(|block| &block.inputs) {
            if candidates.contains(&input.ident)
                && !entry_names.contains(&input.ident)
                && !common.contains(&input.ident)
                && stage.flow.producer(&input.ident).is_none()
            {
                return Err(Error::new(
                    input.alias.span(),
                    if provided.contains(&input.ident) {
                        "a branch-local preparation wire must be merged before a kaalang stage can capture it"
                    } else {
                        "a common outer wire used by a kaalang stage must be available on every preparation route"
                    },
                ));
            }
            if input.borrowed
                && input.mutable
                && common.contains(&input.ident)
                && !mutable_outer(function, &preparation, &input.ident)
            {
                return Err(Error::new(
                    input.alias.span(),
                    "a mutable capture requires the outer wire to be declared with `mut`",
                ));
            }
        }
        resolve::flow(&stage.flow)?;
        used_common.extend(
            stage
                .flow
                .blocks
                .iter()
                .flat_map(|block| &block.inputs)
                .map(|input| &input.ident)
                .filter(|name| common.contains(*name))
                .cloned(),
        );
        let (analysis, here) = analyze_local(function, stage.flow, unconsumed)?;
        *reported = reported.take().or(here);
        stages.push(StageAnalysis {
            description: stage.description,
            entry: stage.entry,
            entry_alias: stage.entry_alias,
            analysis: Box::new(analysis),
            span: stage.span,
        });
    }

    for block in preparation
        .blocks
        .iter_mut()
        .filter(|block| block.transition_target.is_some())
    {
        for wire in &used_common {
            block.inputs.push(crate::Input {
                borrowed: false,
                mutable: false,
                ident: wire.clone(),
                alias: wire.clone(),
                derived: true,
            });
        }
    }
    resolve::flow(&preparation)?;
    let (mut preparation, here) = analyze_local(function, preparation, unconsumed)?;
    *reported = reported.take().or(here);
    let order = visit_order(&preparation, &stages);
    if let Some(index) = (0..stages.len()).find(|stage| !order.contains(stage)) {
        return Err(Error::new(
            stages[index].span,
            "this kaalang stage is unreachable from preparation",
        ));
    }
    preparation.stages = stages;
    preparation.common_wires = used_common.into_iter().collect();
    Ok(preparation)
}

#[cfg(test)]
mod tests {
    use syn::{ItemFn, parse_quote};

    #[test]
    fn resolves_a_self_transition_and_terminal_stage() {
        let function = crate::tests::fixture(
            include_str!("../../kaalang/tests/flow/stage/count_to.rs"),
            "count_to",
        );
        let analysis = crate::analyze(&function).expect("staged flow analyzes");
        assert_eq!(analysis.stages.len(), 2);
        assert_eq!(analysis.stages[0].entry, "count");
        assert_eq!(analysis.stages[1].entry, "finish");
        crate::expand(function).expect("the staged flow lowers");
    }

    #[test]
    fn terminal_stage_must_be_declared_last() {
        let function = crate::tests::fixture(
            include_str!("../../kaalang/tests/flow/stage/is_even.rs"),
            "is_even",
        );
        for position in 1..=3 {
            let mut function = function.clone();
            let terminal = function.block.stmts.remove(3);
            function.block.stmts.insert(position, terminal);
            let result = crate::analyze(&function);
            if position < 3 {
                assert_eq!(
                    result.err().unwrap().to_string(),
                    "a terminal kaalang stage must be declared last"
                );
            } else {
                result.expect("a final terminal stage is valid");
            }
        }
    }

    #[test]
    fn accepts_a_stage_that_diverges_in_a_nested_cycle() {
        let function: ItemFn = parse_quote! {
            fn diverge() {
                #[kaa::action("Enter the only stage.")]
                let go = || ();

                #[kaa::stage("Repeat forever.")]
                |go| {
                    #[kaa::cycle("Stay in this stage.")]
                    loop {
                        continue;
                    };
                };
            }
        };
        let model = crate::tests::build(&function).expect("the divergent stage has a diagram");
        assert_eq!(model.model.stages.len(), 1);
        assert!(
            model.model.stages[0]
                .topology
                .nodes
                .iter()
                .all(|node| node.kind != crate::topology::NodeKind::End)
        );
        crate::expand(function).expect("the dispatcher can diverge");
    }
}
