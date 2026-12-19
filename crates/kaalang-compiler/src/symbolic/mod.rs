//! Exact execution conditions for finite local flow histories.

use std::collections::{BTreeMap, BTreeSet};

use syn::{Error, Result};

use self::condition::{Condition, Conditions, Cuts, NEVER};
pub(crate) use self::walk::flow as histories;
use crate::{
    BranchSelection, CaptureDependency, CaptureId, ConvergenceGroup, Execution, ExecutionOutcome,
    Flow, ProducerId, WireMerge, analyze::Unconsumed,
};

mod condition;
mod cycle;
mod frame;
mod order;
mod plan;
mod projection;
mod stage;
mod validate;
mod walk;

#[cfg(test)]
mod tests;

/// Larger finite domains use execution conditions instead of enumeration.
/// Measured on 2026-12-19 over macro expansion in the dev profile, the
/// crossover depends on the flow's shape: conditions win from about 16
/// histories in a row of questions, enumeration until about 96 in generated
/// random flows. Fixture flows seldom fall in between.
pub(crate) const ENUMERATED_HISTORY_LIMIT: usize = 48;

#[derive(Clone)]
pub(crate) struct Executions {
    conditions: Conditions,
    domain: Condition,
    /// The cuts of the final domain where it falls apart into independent
    /// parts; otherwise, and before it is final, empty.
    cuts: Cuts,
    runs: Vec<Condition>,
    selected_runs: Vec<Condition>,
    produced: BTreeMap<ProducerId, Condition>,
    dependencies: BTreeMap<CaptureDependency, Condition>,
    outcomes: BTreeMap<ExecutionOutcome, Condition>,
    selectors: Vec<usize>,
}

pub(crate) fn worth_factoring(flow: &Flow) -> bool {
    flow.blocks
        .iter()
        .filter(|block| block.branch_count() > 0)
        .fold(1usize, |count, block| {
            count
                .saturating_mul(block.outputs.len())
                .min(ENUMERATED_HISTORY_LIMIT + 1)
        })
        > ENUMERATED_HISTORY_LIMIT
}

type Validated = (
    Executions,
    Vec<ConvergenceGroup>,
    Vec<WireMerge>,
    Option<Error>,
);

#[cfg(test)]
pub(crate) fn analyze(flow: &Flow, unconsumed: Unconsumed) -> Result<Validated> {
    validate(flow, unconsumed, histories(flow)?)
}

pub(crate) fn validate(
    flow: &Flow,
    unconsumed: Unconsumed,
    mut executions: Executions,
) -> Result<Validated> {
    let incomplete = executions.has(executions.runs[flow.blocks.len() - 1]);
    let completing = executions
        .outcomes
        .values()
        .fold(NEVER, |sum, &when| executions.conditions.or(sum, when));
    executions.domain = executions.conditions.and(executions.domain, completing);
    executions.simplify();
    let cuts = executions.conditions.cuts(executions.domain);
    executions.cuts = if cuts.len() > 1 { cuts } else { Vec::new() };
    let ancestry = crate::analyze::placement::ancestry(flow);
    let mut merges = crate::analyze::merge::collect(flow);
    let frames = frame::Frames::of(&mut executions, flow);
    let differences = executions.run_differences();
    let owners = executions.completion(flow, &mut merges, &frames, &differences);
    executions.placement(flow, &merges, &owners, &ancestry, &frames)?;
    if incomplete {
        return Err(crate::analyze::end::missing_return(flow));
    }
    for index in 0..flow.blocks.len() - 1 {
        if !(executions.has(executions.runs[index]) || flow.may_never_run(index)) {
            return Err(crate::analyze::unreachable(flow, index));
        }
    }
    let reported = unconsumed.check(|| executions.captured(flow))?;
    let mut rest = || {
        executions.branch_outputs(flow, &merges)?;
        let captures = executions.predecessors(flow, &[]);
        executions.participation(flow, &frames, &captures, &differences)?;
        executions.validate_merges(flow, &merges, &owners, &ancestry, &frames)?;
        cycle::output_order(&mut executions, flow, &frames)?;
        let precedence = executions.predecessors(flow, &merges);
        executions.convergence(flow, &precedence, &ancestry, &frames)
    };
    match rest() {
        Ok(groups) => Ok((executions, groups, merges, reported)),
        Err(later) => Err(reported.unwrap_or(later)),
    }
}

impl Executions {
    /// Every check reads the facts of an execution only where the domain holds,
    /// so they test only what tells executions in it apart.
    fn simplify(&mut self) {
        let mut memo = condition::Memo::default();
        let domain = self.domain;
        for slot in self
            .runs
            .iter_mut()
            .chain(&mut self.selected_runs)
            .chain(self.produced.values_mut())
            .chain(self.dependencies.values_mut())
            .chain(self.outcomes.values_mut())
        {
            *slot = self.conditions.simplify(*slot, domain, &mut memo);
        }
    }

    pub(crate) fn compact(&mut self) {
        let slots: Vec<_> = std::iter::once(&mut self.domain)
            .chain(self.cuts.iter_mut().map(|(_, node)| node))
            .chain(&mut self.runs)
            .chain(&mut self.selected_runs)
            .chain(self.produced.values_mut())
            .chain(self.dependencies.values_mut())
            .chain(self.outcomes.values_mut())
            .collect();
        let mut roots: Vec<_> = slots.iter().map(|slot| **slot).collect();
        self.conditions.retain(&mut roots);
        for (slot, root) in slots.into_iter().zip(roots) {
            *slot = root;
        }
    }

    /// The part of the domain that alone decides whether `operands` meet in it.
    fn within(&self, operands: &[Condition]) -> Condition {
        if self.cuts.is_empty() {
            self.domain
        } else {
            self.conditions.below(&self.cuts, operands)
        }
    }

    fn has(&mut self, condition: Condition) -> bool {
        let within = self.within(&[condition]);
        self.conditions.and(within, condition) != NEVER
    }

    fn produced(&self, producer: ProducerId) -> Condition {
        self.produced.get(&producer).copied().unwrap_or(NEVER)
    }

    fn repeats(&self, cycle_index: usize) -> Condition {
        let repeat = ExecutionOutcome::Repeat { cycle_index };
        self.outcomes.get(&repeat).copied().unwrap_or(NEVER)
    }

    fn any_run(&mut self, blocks: impl IntoIterator<Item = usize>) -> Condition {
        blocks.into_iter().fold(NEVER, |sum, block| {
            self.conditions.or(sum, self.runs[block])
        })
    }

    fn selected(&mut self, block: usize, branch: usize) -> Condition {
        let variable = self
            .selectors
            .binary_search(&block)
            .expect("a selector has a variable")
            * 2;
        self.conditions.selected(variable, branch)
    }

    fn expression(&self, assignment: &[usize]) -> Execution {
        Execution {
            branches: self
                .selectors
                .iter()
                .enumerate()
                .filter_map(|(position, &block)| {
                    self.conditions
                        .matches(self.selected_runs[block], assignment)
                        .then_some(BranchSelection {
                            block,
                            branch: assignment[position * 2],
                        })
                })
                .collect(),
            blocks: self.runs[..self.runs.len() - 1]
                .iter()
                .enumerate()
                .filter_map(|(block, &when)| {
                    self.conditions.matches(when, assignment).then_some(block)
                })
                .collect(),
            dependencies: self
                .dependencies
                .iter()
                .filter_map(|(&dependency, &when)| {
                    self.conditions
                        .matches(when, assignment)
                        .then_some(dependency)
                })
                .collect(),
            outcome: self
                .outcomes
                .iter()
                .find_map(|(&outcome, &when)| {
                    self.conditions.matches(when, assignment).then_some(outcome)
                })
                .expect("a validated execution returns"),
        }
    }

    pub(crate) fn exceeds(&self, limit: usize) -> bool {
        self.conditions.count_up_to(self.domain, Some(limit + 1)) > limit
    }

    pub(crate) fn len(&self) -> usize {
        self.conditions.count(self.domain)
    }

    pub(crate) fn enumerate(&self) -> Vec<Execution> {
        fn visit(
            executions: &mut Executions,
            domain: Condition,
            variable: usize,
            assignment: &mut [usize],
            result: &mut BTreeSet<Execution>,
        ) {
            if domain == NEVER {
                return;
            }
            if variable == assignment.len() {
                result.insert(executions.expression(assignment));
                return;
            }
            for branch in 0..executions.conditions.widths[variable] {
                assignment[variable] = branch;
                let restricted = executions.conditions.restrict(domain, variable, branch);
                visit(executions, restricted, variable + 2, assignment, result);
            }
        }
        let mut copy = self.clone();
        let mut result = BTreeSet::new();
        let mut assignment = vec![0; self.conditions.widths.len()];
        visit(&mut copy, self.domain, 0, &mut assignment, &mut result);
        result.into_iter().collect()
    }

    fn captured(&mut self, flow: &Flow) -> Result<()> {
        let mut consumed = BTreeMap::new();
        for (&dependency, &when) in &self.dependencies {
            let entry = consumed.entry(dependency.producer).or_insert(NEVER);
            *entry = self.conditions.or(*entry, when);
        }
        crate::analyze::captured(flow, |producer| {
            self.has(consumed.get(&producer).copied().unwrap_or(NEVER))
        })
    }

    fn branch_outputs(&mut self, flow: &Flow, merges: &[WireMerge]) -> Result<()> {
        let mut first = BTreeMap::<ProducerId, (CaptureId, Condition)>::new();
        for (&dependency, &when) in &self.dependencies {
            if let ProducerId::BlockOutput { block, output } = dependency.producer
                && flow.blocks[block].branch_count() > 0
                // A for cycle's item is an ordinary body-local wire.
                && !flow.takes_next_item(block)
                && !merges
                    .iter()
                    .any(|merge| merge.wire == flow.blocks[block].outputs[output])
            {
                first
                    .entry(dependency.producer)
                    .or_insert((dependency.capture, when));
            }
        }
        let missing = first
            .into_iter()
            .filter_map(|(producer, (capture, when))| {
                let absent = self.conditions.minus(self.produced(producer), when);
                self.has(absent).then_some(capture)
            })
            .min();
        if let Some(capture) = missing {
            return Err(Error::new(
                flow.blocks[capture.block].inputs[capture.input]
                    .ident
                    .span(),
                "a kaalang branch output must reach its first consumer whenever that output is selected",
            ));
        }
        Ok(())
    }
}
