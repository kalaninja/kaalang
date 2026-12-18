//! The execution checks, queried over exact conditions rather than histories.

use std::collections::{BTreeMap, BTreeSet};

use syn::{Error, Result};

use super::{
    Executions,
    condition::{ALWAYS, Condition, NEVER},
    frame::Frames,
};
use crate::{BlockKind, BranchSelection, ConvergenceGroup, Flow, ProducerId, WireMerge};

/// The wires each block captures from a block output, and the conditions
/// [`Executions::carried`] has worked out.
struct Carried {
    captures: Vec<Vec<(usize, usize, ProducerId, Condition)>>,
    known: BTreeMap<(usize, BranchSelection), Condition>,
}

impl Executions {
    pub(super) fn merged(&mut self, merge: &WireMerge) -> Condition {
        merge.producers.iter().fold(NEVER, |sum, &producer| {
            self.conditions.or(sum, self.produced(producer))
        })
    }

    /// Per block but the end, the pairs of executions of which exactly one runs
    /// it.
    pub(super) fn run_differences(&mut self) -> Vec<Condition> {
        (0..self.runs.len() - 1)
            .map(|block| {
                let other = self.conditions.partner(self.runs[block]);
                self.conditions.xor(self.runs[block], other)
            })
            .collect()
    }

    pub(super) fn completion(
        &mut self,
        flow: &Flow,
        merges: &mut [WireMerge],
        frames: &Frames,
        differences: &[Condition],
    ) -> Vec<Vec<(usize, Vec<usize>)>> {
        merges
            .iter_mut()
            .map(|merge| {
                let relations = frames.in_frame(frames.of_merge(merge));
                let present = self.merged(merge);
                let other = self.conditions.partner(present);
                let context = self.conditions.and(present, other);
                let mut different = NEVER;
                for &producer in &merge.producers {
                    let produced = self.produced(producer);
                    let other = self.conditions.partner(produced);
                    let differs = self.conditions.minus(produced, other);
                    different = self.conditions.or(different, differs);
                }
                let mut owners = Vec::new();
                let mut before = BTreeSet::new();
                for (position, &relation) in relations.iter().enumerate() {
                    let pairs = self.conditions.and(context, relation);
                    if self.conditions.and(pairs, different) == NEVER {
                        continue;
                    }
                    let owner = self.selectors[position];
                    // Only routes that run the owner take one of its branches;
                    // elsewhere a cycle's variable still holds its inactive value.
                    let runs = self.runs[owner];
                    let branches = (0..self.conditions.widths[position * 2]
                        - usize::from(flow.blocks[owner].kind != BlockKind::Cycle))
                        .filter(|&branch| {
                            let selected = self.selected(owner, branch);
                            let selected = self.conditions.and(selected, runs);
                            let produces = self.conditions.and(present, selected);
                            self.has(produces)
                        })
                        .collect();
                    owners.push((owner, branches));
                    for (block, &differs) in differences.iter().enumerate() {
                        if self.conditions.and(pairs, differs) != NEVER {
                            before.insert(block);
                        }
                    }
                }
                merge.before = before.into_iter().collect();
                owners
            })
            .collect()
    }

    pub(super) fn predecessors(
        &mut self,
        flow: &Flow,
        merges: &[WireMerge],
    ) -> Vec<Vec<Condition>> {
        let count = flow.blocks.len();
        let mut preceding = vec![vec![NEVER; count]; count];
        for (block, row) in preceding.iter_mut().enumerate() {
            for header in flow.enclosing(block) {
                row[header] = self.runs[block];
            }
        }
        for (&dependency, &when) in &self.dependencies {
            if let ProducerId::BlockOutput { block, .. } = dependency.producer {
                let row = &mut preceding[dependency.capture.block];
                row[block] = self.conditions.or(row[block], when);
            }
        }
        for merge in merges {
            let before = merge
                .producers
                .iter()
                .filter_map(|producer| match producer {
                    ProducerId::BlockOutput { block, .. } => Some(*block),
                    ProducerId::FlowInput(_) => None,
                })
                .chain(merge.before.iter().copied())
                .collect::<BTreeSet<_>>();
            for &after in &merge.after {
                for &before in &before {
                    let when = self.conditions.and(self.runs[after], self.runs[before]);
                    preceding[after][before] = self.conditions.or(preceding[after][before], when);
                }
            }
        }
        for block in 0..count {
            for before in 0..block {
                let edge = preceding[block][before];
                if edge == NEVER {
                    continue;
                }
                let (earlier, current) = preceding.split_at_mut(block);
                for (destination, &ancestor) in
                    current[0].iter_mut().zip(&earlier[before]).take(before)
                {
                    if ancestor != NEVER {
                        let inherited = self.conditions.and(edge, ancestor);
                        *destination = self.conditions.or(*destination, inherited);
                    }
                }
            }
        }
        preceding
    }

    pub(super) fn participation(
        &mut self,
        flow: &Flow,
        frames: &Frames,
        preceding: &[Vec<Condition>],
        differences: &[Condition],
    ) -> Result<()> {
        for (block, &differs) in differences.iter().enumerate() {
            let reaching = self.reaching(flow, block);
            let context = self.conditions.or(reaching, self.runs[block]);
            let other_context = self.conditions.partner(context);
            let context = self.conditions.and(context, other_context);
            let differs = self.conditions.and(context, differs);
            let deciders: Vec<_> = frames
                .at(block)
                .iter()
                .enumerate()
                .filter_map(|(position, &relation)| {
                    self.conditions
                        .meet([relation, differs, ALWAYS])
                        .then_some(self.selectors[position])
                })
                .collect();
            for (position, &first) in deciders.iter().enumerate() {
                for &second in &deciders[position + 1..] {
                    let dependent = self
                        .conditions
                        .or(preceding[first][second], preceding[second][first]);
                    let exit_order = crate::analyze::cycle::closed_before(flow, first, second)
                        || crate::analyze::cycle::closed_before(flow, second, first);
                    let together = self.conditions.and(self.runs[first], self.runs[second]);
                    if !(self.has(dependent) || exit_order && self.has(together)) {
                        return Err(crate::analyze::participation::violation(flow, block));
                    }
                }
            }
        }
        Ok(())
    }

    #[allow(clippy::too_many_lines)] // Keeps carried selections and their closing junctions together.
    pub(super) fn placement(
        &mut self,
        flow: &Flow,
        merges: &[WireMerge],
        owners: &[Vec<(usize, Vec<usize>)>],
        ancestry: &[BTreeSet<BranchSelection>],
        frames: &Frames,
    ) -> Result<()> {
        // Per merge, its last producer and where it supplies nothing.
        let closing: Vec<_> = merges
            .iter()
            .map(|merge| {
                let last = merge
                    .producers
                    .iter()
                    .filter_map(|producer| match producer {
                        ProducerId::BlockOutput { block, .. } => Some(*block),
                        ProducerId::FlowInput(_) => None,
                    })
                    .max()
                    .unwrap_or(0);
                let provided = self.merged(merge);
                (last, self.conditions.not(provided))
            })
            .collect();
        // Per selector, the merges it owns first: they close most routes.
        let orders: Vec<Vec<usize>> = self
            .selectors
            .iter()
            .map(|&selector| {
                let owns =
                    |index: &usize| owners[*index].iter().any(|&(owner, _)| owner == selector);
                let (mut own, others): (Vec<_>, Vec<_>) = (0..merges.len()).partition(owns);
                own.extend(others);
                own
            })
            .collect();
        let mut captures = vec![Vec::new(); flow.blocks.len()];
        for (&dependency, &when) in &self.dependencies {
            if let ProducerId::BlockOutput { block, output } = dependency.producer {
                captures[dependency.capture.block].push((block, output, dependency.producer, when));
            }
        }
        let mut carried = Carried {
            captures,
            known: BTreeMap::new(),
        };
        for block in 0..flow.blocks.len() - 1 {
            for position in 0..self.selectors.len() {
                let selector = self.selectors[position];
                if selector >= block {
                    break;
                }
                if !frames.visible(frames.frame(block), selector)
                    || crate::analyze::cycle::closed_before(flow, selector, block)
                {
                    continue;
                }
                // The end of a for body belongs to whichever branch arrives,
                // as `analyze::placement` explains.
                if flow.ends_iteration(block) {
                    let mut arriving = 0;
                    for branch in 0..flow.blocks[selector].outputs.len() {
                        let selected = self.selected(selector, branch);
                        let reaches = self.conditions.and(self.runs[block], selected);
                        arriving += usize::from(self.has(reaches));
                    }
                    if arriving < 2 {
                        continue;
                    }
                }
                // A merge closes a branch only where it supplies every route
                // that runs both the block and the selector.
                let shared = self.conditions.and(self.runs[block], self.runs[selector]);
                for branch in 0..flow.blocks[selector].outputs.len() {
                    let selection = BranchSelection {
                        block: selector,
                        branch,
                    };
                    if ancestry[block].contains(&selection) {
                        continue;
                    }
                    let selected = self.selected(selector, branch);
                    let mut offending = self.conditions.and(self.runs[block], selected);
                    offending = self.conditions.and(offending, self.selected_runs[selector]);
                    for &index in &orders[position] {
                        let (last, missing) = closing[index];
                        if last >= block || self.conditions.meet([self.domain, shared, missing]) {
                            continue;
                        }
                        if !self.has(offending) {
                            break;
                        }
                        let (merge, owners) = (&merges[index], &owners[index]);
                        let mut closes = NEVER;
                        let owns = owners.iter().any(|&(owner, _)| owner == selector);
                        for &producer in &merge.producers {
                            let ProducerId::BlockOutput {
                                block: source,
                                output,
                            } = producer
                            else {
                                continue;
                            };
                            let occurs = |source: usize, output: usize| {
                                ancestry[source].contains(&selection)
                                    || (source == selector && output == branch)
                            };
                            let another = merge.producers.iter().any(|producer| match *producer {
                                ProducerId::BlockOutput { block, output } => !occurs(block, output),
                                ProducerId::FlowInput(_) => false,
                            });
                            if !owns && !another {
                                continue;
                            }
                            let closes_here = if owns {
                                self.produced(producer)
                            } else {
                                let reached = if occurs(source, output) {
                                    ALWAYS
                                } else if selector < source {
                                    self.carried(flow, &mut carried, source, selection)
                                } else {
                                    NEVER
                                };
                                self.conditions.and(self.produced(producer), reached)
                            };
                            closes = self.conditions.or(closes, closes_here);
                        }
                        if !merge.after.contains(&block) {
                            for &before in merge.before.iter().filter(|&&before| before >= block) {
                                closes = self.conditions.minus(closes, self.runs[before]);
                            }
                        }
                        offending = self.conditions.minus(offending, closes);
                    }
                    if self.has(offending) {
                        return Err(crate::analyze::placement::violation(flow, block, selector));
                    }
                }
            }
        }
        Ok(())
    }

    /// When `block` runs on a route that took `selection`, through its parent
    /// or the wires it captures. Placement asks for few of these pairs.
    fn carried(
        &mut self,
        flow: &Flow,
        carried: &mut Carried,
        block: usize,
        selection: BranchSelection,
    ) -> Condition {
        if let Some(&known) = carried.known.get(&(block, selection)) {
            return known;
        }
        let mut when = if crate::analyze::placement::item_case(flow, block) == Some(selection) {
            self.runs[block]
        } else if let Some(parent) = flow.blocks[block].parent {
            let inherited = self.carried(flow, carried, parent, selection);
            self.conditions.and(inherited, self.runs[block])
        } else {
            NEVER
        };
        for index in 0..carried.captures[block].len() {
            let (source, output, producer, captured) = carried.captures[block][index];
            let own = BranchSelection {
                block: source,
                branch: output,
            };
            let inherited = if flow.blocks[source].branch_count() > 0 && selection == own {
                self.produced(producer)
            } else {
                self.carried(flow, carried, source, selection)
            };
            let inherited = self.conditions.and(captured, inherited);
            when = self.conditions.or(when, inherited);
        }
        carried.known.insert((block, selection), when);
        when
    }

    /// A choice route retains only its own selection and nested selections.
    fn routes(
        &mut self,
        flow: &Flow,
        ancestry: &[BTreeSet<BranchSelection>],
        owner: usize,
        context: Condition,
        frames: &Frames,
    ) -> Condition {
        let frame = frames.frame(owner);
        let mut routes = NEVER;
        for branch in 0..flow.blocks[owner].outputs.len() {
            let selection = BranchSelection {
                block: owner,
                branch,
            };
            let selected = self.selected(owner, branch);
            let selected = self.conditions.and(selected, context);
            let selected = self.conditions.and(selected, self.domain);
            let visible: Vec<_> = self
                .selectors
                .iter()
                .enumerate()
                .filter_map(|(position, &block)| {
                    (frames.visible(frame, block)
                        && (block == owner || ancestry[block].contains(&selection)))
                    .then_some(position)
                })
                .collect();
            // A visible cycle selection also identifies its entire body route.
            let retained: Vec<_> = self
                .selectors
                .iter()
                .enumerate()
                .filter_map(|(position, &block)| {
                    (visible.contains(&position)
                        || visible.iter().any(|&outer| {
                            let header = self.selectors[outer];
                            flow.blocks[header]
                                .cycle_end
                                .is_some_and(|end| (header + 1..end).contains(&block))
                        }))
                    .then_some(position * 2)
                })
                .collect();
            let mut route = self.conditions.project(selected, &retained);
            for position in 0..self.selectors.len() {
                let variable = position * 2;
                if !retained.contains(&variable) {
                    let inactive = self
                        .conditions
                        .selected(variable, self.conditions.widths[variable] - 1);
                    route = self.conditions.and(route, inactive);
                }
            }
            routes = self.conditions.or(routes, route);
        }
        routes
    }

    fn groups(
        &mut self,
        flow: &Flow,
        ancestry: &[BTreeSet<BranchSelection>],
        owner: usize,
        groups: &[(Vec<usize>, Condition, Condition)],
        frames: &Frames,
    ) -> Result<()> {
        let recorded: Vec<_> = groups
            .iter()
            .map(|(_, context, _)| self.routes(flow, ancestry, owner, *context, frames))
            .collect();
        let reaching: Vec<_> = groups
            .iter()
            .map(|(_, _, context)| self.routes(flow, ancestry, owner, *context, frames))
            .collect();
        let (noun, members) = if flow.blocks[owner].kind == BlockKind::Cycle {
            ("cycle", "outputs")
        } else {
            ("choice", "branches")
        };
        let mut offending: Option<(usize, String)> = None;
        let mut report = |case, message| {
            if offending.as_ref().is_none_or(|(old, _)| case < *old) {
                offending = Some((case, message));
            }
        };
        for (position, (branches, _, _)) in groups.iter().enumerate() {
            if let (Some(&first), Some(&last)) = (branches.first(), branches.last()) {
                for case in first..=last {
                    if branches.contains(&case) {
                        continue;
                    }
                    let selected = self.selected(owner, case);
                    if self.conditions.meet([reaching[position], selected, ALWAYS]) {
                        report(
                            case,
                            format!(
                                "{members} in a kaalang {noun} convergence group must be adjacent"
                            ),
                        );
                        break;
                    }
                }
            }
            let routes = recorded[position];
            for (other_position, &other) in recorded.iter().enumerate().skip(position + 1) {
                let shared = self.conditions.and(routes, other);
                let apart = self.conditions.minus(routes, other);
                let apart = self.conditions.and(apart, reaching[other_position]);
                let other_apart = self.conditions.minus(other, routes);
                let other_apart = self.conditions.and(other_apart, reaching[position]);
                if shared == NEVER || apart == NEVER || other_apart == NEVER {
                    continue;
                }
                let assignment = self
                    .conditions
                    .witness(shared)
                    .expect("shared routes have a witness");
                let variable = self
                    .selectors
                    .binary_search(&owner)
                    .expect("a choice is a selector")
                    * 2;
                report(
                    assignment[variable],
                    format!("kaalang {noun} convergence groups must be disjoint or nested"),
                );
            }
        }
        if let Some((case, message)) = offending {
            return Err(Error::new(flow.blocks[owner].outputs[case].span(), message));
        }
        Ok(())
    }

    pub(super) fn validate_merges(
        &mut self,
        flow: &Flow,
        merges: &[WireMerge],
        owners: &[Vec<(usize, Vec<usize>)>],
        ancestry: &[BTreeSet<BranchSelection>],
        frames: &Frames,
    ) -> Result<()> {
        let mut successors = vec![BTreeSet::new(); flow.blocks.len() + merges.len()];
        for (&dependency, &when) in &self.dependencies.clone() {
            if self.has(when)
                && let ProducerId::BlockOutput { block, .. } = dependency.producer
            {
                successors[block].insert(dependency.capture.block);
            }
        }
        let mut groups = vec![Vec::new(); flow.blocks.len()];
        for (merge, owners) in merges.iter().zip(owners) {
            let provided = self.merged(merge);
            for (owner, branches) in owners {
                if matches!(
                    flow.blocks[*owner].kind,
                    BlockKind::Choice | BlockKind::Cycle
                ) {
                    let reaching = self.merge_reaching(flow, merge);
                    groups[*owner].push((branches.clone(), provided, reaching));
                }
            }
        }
        for (owner, groups) in groups.iter().enumerate() {
            self.groups(flow, ancestry, owner, groups, frames)?;
        }
        crate::analyze::merge::validate_order(flow, merges, successors)?;
        for merge in merges {
            let present = self.merged(merge);
            let context = self.merge_reaching(flow, merge);
            let absent = self.conditions.minus(context, present);
            let mut outcomes = vec![absent];
            for &producer in &merge.producers {
                let when = self.conditions.and(context, self.produced(producer));
                outcomes.push(when);
            }
            let relations = frames.in_frame(frames.of_merge(merge));
            let selectors = self.outcome_selectors(&outcomes, relations, context);
            // Passing over repeated branches only ever closes a gap.
            let gapped = |this: &mut Self, once| {
                this.ordered(&outcomes, &selectors, once)
                    .gap_outputs
                    .is_some()
            };
            if gapped(self, false) && gapped(self, true) {
                return Err(crate::analyze::merge::gap(flow, merge));
            }
        }
        Ok(())
    }

    pub(super) fn outcome_selectors(
        &mut self,
        outcomes: &[Condition],
        relations: &[Condition],
        context: Condition,
    ) -> Vec<usize> {
        let other = self.conditions.partner(context);
        let context = self.conditions.and(context, other);
        let mut different = NEVER;
        for &when in outcomes {
            let other = self.conditions.partner(when);
            let differs = self.conditions.minus(when, other);
            different = self.conditions.or(different, differs);
        }
        relations
            .iter()
            .enumerate()
            .filter_map(|(position, &relation)| {
                self.conditions
                    .meet([relation, context, different])
                    .then_some(position)
            })
            .collect()
    }

    pub(super) fn convergence(
        &mut self,
        flow: &Flow,
        preceding: &[Vec<Condition>],
        ancestry: &[BTreeSet<BranchSelection>],
        frames: &Frames,
    ) -> Result<Vec<ConvergenceGroup>> {
        let mut recorded = Vec::new();
        for &owner in &self.selectors.clone() {
            let mut groups = BTreeMap::<Vec<usize>, Vec<usize>>::new();
            let mut continued = Vec::new();
            for (block, row) in preceding.iter().enumerate().take(flow.blocks.len() - 1) {
                if flow.blocks[owner].cycle_end.is_some_and(|end| block < end)
                    || !frames.visible(frames.frame(block), owner)
                {
                    continue;
                }
                let context = self.conditions.and(row[owner], self.runs[owner]);
                let branches: Vec<_> = (0..flow.blocks[owner].outputs.len())
                    .filter(|&branch| {
                        let selected = self.selected(owner, branch);
                        let selected = self.conditions.and(context, selected);
                        self.has(selected)
                    })
                    .collect();
                if branches.len() >= 2 {
                    groups.entry(branches.clone()).or_default().push(block);
                    let reaching = self.reaching(flow, block);
                    continued.push((branches, context, reaching));
                }
            }
            if matches!(
                flow.blocks[owner].kind,
                BlockKind::Choice | BlockKind::Cycle
            ) {
                self.groups(flow, ancestry, owner, &continued, frames)?;
            }
            recorded.extend(
                groups
                    .into_iter()
                    .map(|(branches, continuation)| ConvergenceGroup {
                        branching_block: owner,
                        branches,
                        continuation,
                    }),
            );
        }
        Ok(recorded)
    }
}
