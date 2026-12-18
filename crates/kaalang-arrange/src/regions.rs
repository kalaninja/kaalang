//! Branch reachability and convergence regions derived from topology.
//!
//! The sweep, verifier, and test reference share these sets, but compute column
//! constraints independently. Preferred placement reads them from `selections`.

use std::collections::{BTreeMap, BTreeSet};

use kaalang_model::{
    BlockKind, Flow,
    topology::{Connection, Cycle, ExitId, NodeId, Source, Topology, Vertex},
};

/// Every drawn question, choice and collapsed cycle with several outputs, in
/// authored order. A for cycle's for-entry takes the next item without drawing
/// a branch.
pub(super) fn branchers(flow: &Flow, topology: &Topology) -> Vec<usize> {
    (0..flow.blocks.len())
        .filter(|&block| {
            flow.blocks[block].draws_branches
                && topology
                    .nodes
                    .iter()
                    .any(|node| node.id == NodeId::Block(block))
        })
        .collect()
}

/// Where a route leads from `vertex`. A for-entry also leads to its for-end: a
/// cycle over nothing skips its body, and one that never ends an iteration
/// draws no other way there.
fn successors(topology: &Topology, vertex: Vertex) -> impl Iterator<Item = Vertex> {
    let skipped = topology
        .cycle_boundaries
        .iter()
        .filter_map(|boundary| boundary.caps)
        .filter(move |caps| Vertex::Node(caps.top) == vertex)
        .map(|caps| Vertex::Node(caps.bottom));
    topology
        .outgoing(vertex)
        .map(|wire| wire.destination)
        .chain(skipped)
}

/// Transitive successors of every vertex, from one shared closure. The start
/// itself appears only when a back edge reaches it, as in [`walk`].
pub(super) fn reachable(topology: &Topology) -> BTreeMap<Vertex, BTreeSet<Vertex>> {
    let mut paths = vec![vec![false; topology.vertices.len()]; topology.vertices.len()];
    for (index, &vertex) in topology.vertices.iter().enumerate() {
        for next in successors(topology, vertex) {
            paths[index][super::index_of(topology, next)] = true;
        }
    }
    super::close_paths(&mut paths);
    topology
        .vertices
        .iter()
        .zip(paths)
        .map(|(&start, row)| {
            let reached = topology
                .vertices
                .iter()
                .zip(row)
                .filter_map(|(&vertex, reached)| reached.then_some(vertex))
                .collect();
            (start, reached)
        })
        .collect()
}

/// Every vertex a route reaches from `start` without entering `avoided`. The
/// start itself appears only when a back edge reaches it. With `precedence`,
/// also follows placement precedence, which connects iteration tails to the
/// diagram below the cycle after forward edges become back edges.
fn walk(
    topology: &Topology,
    start: Vertex,
    avoided: Option<Vertex>,
    precedence: bool,
) -> BTreeSet<Vertex> {
    let mut seen = BTreeSet::new();
    let mut frontier = vec![start];
    while let Some(vertex) = frontier.pop() {
        let carried = topology
            .order
            .iter()
            .filter(move |edge| precedence && Vertex::from(edge.source) == vertex)
            .map(|edge| edge.destination);
        for next in successors(topology, vertex).chain(carried) {
            if Some(next) != avoided && seen.insert(next) {
                frontier.push(next);
            }
        }
    }
    seen
}

/// What each branch of one brancher leads to, including the branch's own case
/// node. A vertex in two of these sets belongs to a convergence group.
fn branch_sets(
    topology: &Topology,
    flow: &Flow,
    reachable: &BTreeMap<Vertex, BTreeSet<Vertex>>,
    block: usize,
) -> Vec<BTreeSet<Vertex>> {
    (0..flow.blocks[block].branches)
        .map(|branch| {
            branch_heads(topology, flow, block, branch)
                .into_iter()
                .flat_map(|head| std::iter::once(head).chain(reachable[&head].iter().copied()))
                .collect()
        })
        .collect()
}

/// Each brancher, in authored order, with what its branches lead to.
pub(super) type Selections = Vec<(usize, Vec<BTreeSet<Vertex>>)>;

pub(super) fn selections(
    topology: &Topology,
    flow: &Flow,
    reachable: &BTreeMap<Vertex, BTreeSet<Vertex>>,
) -> Selections {
    branchers(flow, topology)
        .into_iter()
        .map(|block| (block, branch_sets(topology, flow, reachable, block)))
        .collect()
}

/// Places each merge below every branch that never rejoins it, such as one
/// ending in an endless cycle, between two branches that meet there, or between
/// one and the for-end it leads to: the route from the right has to pass under it.
pub(super) fn below_enclosed(
    topology: &Topology,
    selections: &Selections,
    reachable: &BTreeMap<Vertex, BTreeSet<Vertex>>,
) -> Vec<Connection> {
    let mut order = Vec::new();
    for junction in (0..topology.junctions.len()).map(Vertex::Junction) {
        if topology.incoming(junction).count() < 2 {
            continue;
        }
        for (block, branches) in selections {
            let brancher = Vertex::Node(NodeId::Block(*block));
            if !branches.iter().any(|set| set.contains(&junction)) {
                continue;
            }
            let meets = |sets: &[BTreeSet<Vertex>]| {
                sets.iter()
                    .any(|set| set.contains(&junction) && !set.contains(&brancher))
            };
            // The branches of an enclosing selection beside the one leading here.
            let beside = |right: bool| {
                selections.iter().any(|(_, outer)| {
                    let here = outer.iter().position(|set| set.contains(&brancher));
                    here.is_some_and(|here| {
                        meets(if right {
                            &outer[here + 1..]
                        } else {
                            &outer[..here]
                        })
                    })
                })
            };
            // A for-end keeps the column of its for-entry, left of every branch.
            let closes = topology.outgoing(junction).any(|edge| {
                matches!(edge.destination, Vertex::Node(node)
                if topology.for_entry(node).is_some_and(|top| {
                    reachable[&Vertex::Node(top)].contains(&brancher)
                }))
            });
            for (branch, set) in branches.iter().enumerate() {
                if set.contains(&junction)
                    || !set.is_disjoint(&reachable[&junction])
                    || !(closes || meets(&branches[..branch]) || beside(false))
                    || !(meets(&branches[branch + 1..]) || beside(true))
                {
                    continue;
                }
                order.extend(
                    set.iter()
                        .filter(|&&vertex| topology.outgoing(vertex).next().is_none())
                        .map(|&vertex| Connection {
                            source: match vertex {
                                Vertex::Node(node) => Source::Exit(ExitId::of(node)),
                                Vertex::Junction(junction) => Source::Junction(junction),
                            },
                            destination: junction,
                        }),
                );
            }
        }
    }
    order
}

/// Places the tail an exit of a nested cycle reaches below that cycle: the
/// nested body may be wider than the exit's own column. Compaction lifts the
/// tail beside the body where it fits. The cycle ends with the tails of its own
/// and nested cycles and with the routes that end inside it, such as an endless
/// cycle in one that never repeats.
pub(super) fn below_nested(topology: &Topology) -> Vec<Connection> {
    let mut order = Vec::new();
    for boundary in &topology.cycle_boundaries {
        let leaves = |edge: &Connection| {
            matches!(edge.source, Source::Exit(ExitId { node: NodeId::Block(block), .. })
                if boundary.encloses(block))
        };
        let inside =
            |cycle: &&Cycle| cycle.header == boundary.header || boundary.encloses(cycle.header);
        let ends = topology
            .cycles
            .iter()
            .filter(inside)
            .map(|cycle| Source::Junction(cycle.tail))
            .chain(
                topology
                    .body_vertices(boundary.header)
                    .into_iter()
                    .filter(|&vertex| topology.outgoing(vertex).next().is_none())
                    .map(|vertex| match vertex {
                        Vertex::Node(node) => Source::Exit(ExitId::of(node)),
                        Vertex::Junction(junction) => Source::Junction(junction),
                    }),
            )
            .collect::<Vec<_>>();
        for outer in topology.cycles.iter().filter(|cycle| !inside(cycle)) {
            let tail = Vertex::Junction(outer.tail);
            if topology.incoming(tail).any(leaves) {
                order.extend(ends.iter().map(|&source| Connection {
                    source,
                    destination: tail,
                }));
            }
        }
    }
    order
}

fn branch_heads(topology: &Topology, flow: &Flow, block: usize, branch: usize) -> Vec<Vertex> {
    match flow.blocks[block].kind {
        BlockKind::Choice => vec![Vertex::Node(NodeId::Case {
            choice: block,
            branch,
        })],
        _ => topology
            .leaving(ExitId {
                node: NodeId::Block(block),
                branch: Some(branch),
            })
            .map(|connection| connection.destination)
            .collect(),
    }
}

/// Vertices dominated by this brancher but not shared by every branch.
/// Includes partial merges; excludes full convergence and enclosing continuations.
fn footprint_vertices(
    flow: &Flow,
    topology: &Topology,
    block: usize,
    branches: &[BTreeSet<Vertex>],
    bypassing: &BTreeSet<Vertex>,
) -> BTreeSet<Vertex> {
    let mut owned = BTreeSet::new();
    for set in branches {
        owned.extend(set.iter().copied());
    }
    // Include tail precedence so flow below a cycle is not mistaken for a
    // private continuation of only the branches that exit it.
    let converged = (0..flow.blocks[block].branches)
        .map(|branch| {
            branch_heads(topology, flow, block, branch)
                .into_iter()
                .flat_map(|head| std::iter::once(head).chain(walk(topology, head, None, true)))
                .collect::<BTreeSet<_>>()
        })
        .reduce(|common, set| common.intersection(&set).copied().collect())
        .unwrap_or_default();
    owned
        .difference(&converged)
        .copied()
        .filter(|vertex| !bypassing.contains(vertex))
        .collect()
}

/// One convergence group of a brancher.
pub(super) struct Group {
    /// The branches that reach a common vertex, in authored order.
    pub(super) members: BTreeSet<usize>,
    /// Every vertex they draw, the shared continuation included.
    pub(super) area: BTreeSet<Vertex>,
}

/// Groups branches that share an owned vertex, once per distinct member set.
/// Full convergence and enclosing groups lie outside `own`.
fn groups(branches: &[BTreeSet<Vertex>], own: &BTreeSet<Vertex>) -> Vec<Group> {
    let mut meeting = BTreeMap::<Vertex, BTreeSet<usize>>::new();
    for (branch, vertices) in branches.iter().enumerate() {
        for vertex in vertices.intersection(own) {
            meeting.entry(*vertex).or_default().insert(branch);
        }
    }
    meeting
        .into_values()
        .filter(|members| members.len() >= 2)
        .collect::<BTreeSet<_>>()
        .into_iter()
        .map(|members| Group {
            area: members
                .iter()
                .flat_map(|&branch| branches[branch].intersection(own).copied())
                .collect(),
            members,
        })
        .collect()
}

/// What one selection carves out of the topology.
pub(super) struct Regions {
    /// What each branch leads to, in authored order.
    pub(super) branches: Vec<BTreeSet<Vertex>>,
    /// What the selection draws: dominated by it, not shared by every branch.
    pub(super) own: BTreeSet<Vertex>,
    pub(super) groups: Vec<Group>,
    /// Shared continuations, each with its group's first branch.
    pub(super) continuations: BTreeMap<Vertex, usize>,
    /// The iteration tails of the cycles around the selection.
    tails: BTreeSet<Vertex>,
}

impl Regions {
    /// Branch vertices no group member reaches. Continuations shared with this
    /// branch's other co-members still need to clear the group.
    pub(super) fn outside(&self, group: &Group, branch: usize) -> BTreeSet<Vertex> {
        self.branches[branch]
            .intersection(&self.own)
            .filter(|vertex| {
                !group
                    .members
                    .iter()
                    .any(|&member| self.branches[member].contains(vertex))
            })
            .copied()
            .collect()
    }

    /// Group area excluding vertices shared with the later sibling, and the
    /// tails of enclosing cycles a branch past it reaches: their back edges
    /// leave on the outer side. Does not constrain earlier or enclosed siblings.
    pub(super) fn reserved(&self, group: &Group, branch: usize) -> BTreeSet<Vertex> {
        let beyond = |vertex: &Vertex| {
            self.tails.contains(vertex)
                && self.branches[branch + 1..]
                    .iter()
                    .any(|set| set.contains(vertex))
        };
        group
            .area
            .difference(&self.branches[branch])
            .filter(|vertex| !beyond(vertex))
            .copied()
            .collect()
    }

    /// The siblings written after every member of one group: the branches kept
    /// to the right of what the group draws.
    pub(super) fn later_siblings(&self, group: &Group) -> std::ops::Range<usize> {
        let after = group
            .members
            .iter()
            .next_back()
            .map_or(self.branches.len(), |&last| last + 1);
        after..self.branches.len()
    }
}

/// Reads one selection's regions once. Every caller needs all of them, and
/// each costs a walk of the topology.
pub(super) fn regions(
    flow: &Flow,
    topology: &Topology,
    reachable: &BTreeMap<Vertex, BTreeSet<Vertex>>,
    block: usize,
) -> Regions {
    let branches = branch_sets(topology, flow, reachable, block);
    let bypassing = bypassing(topology, Vertex::Node(NodeId::Block(block)));
    let own = footprint_vertices(flow, topology, block, &branches, &bypassing);
    Regions {
        groups: groups(&branches, &own),
        continuations: continuations(topology, &branches, &bypassing),
        branches,
        own,
        tails: topology
            .cycle_boundaries
            .iter()
            .filter(|boundary| boundary.encloses(block))
            .flat_map(|boundary| {
                topology
                    .cycles
                    .iter()
                    .filter(move |cycle| cycle.header == boundary.header)
            })
            .map(|cycle| Vertex::Junction(cycle.tail))
            .collect(),
    }
}

/// Shared computational continuations, paired with each group's first branch.
/// Their incoming exits determine the current column, including any intervening
/// nested selection. Wider, enclosing continuations are excluded, and so is a
/// for-end: it keeps its for-entry's column.
fn continuations(
    topology: &Topology,
    branches: &[BTreeSet<Vertex>],
    bypassing: &BTreeSet<Vertex>,
) -> BTreeMap<Vertex, usize> {
    let mut members = BTreeMap::<Vertex, Vec<usize>>::new();
    for (branch, vertices) in branches.iter().enumerate() {
        for &vertex in vertices {
            members.entry(vertex).or_default().push(branch);
        }
    }
    members
        .into_iter()
        .filter_map(|(vertex, group)| {
            (group.len() >= 2
                && matches!(vertex, Vertex::Node(node @ NodeId::Block(_))
                    if topology.for_entry(node).is_none())
                && !bypassing.contains(&vertex))
            .then(|| (vertex, group[0]))
        })
        .collect()
}

/// The exits of `block`'s branch `first` that reach the shared continuation
/// `entry`, read back through the junctions before it. A continuation follows
/// the first branch's actual approach, which may have moved through a nested
/// selection since leaving the brancher.
pub(super) fn first_branch_approaches(
    topology: &Topology,
    branches: &[BTreeSet<Vertex>],
    block: usize,
    first: usize,
    entry: Vertex,
) -> BTreeSet<ExitId> {
    let mut pending = vec![entry];
    let mut approaches = BTreeSet::new();
    while let Some(vertex) = pending.pop() {
        for wire in topology.incoming(vertex) {
            match wire.source {
                Source::Junction(junction) => pending.push(Vertex::Junction(junction)),
                Source::Exit(exit)
                    if branches[first].contains(&Vertex::Node(exit.node))
                        || (exit.node == NodeId::Block(block) && exit.branch == Some(first)) =>
                {
                    approaches.insert(exit);
                }
                Source::Exit(_) => {}
            }
        }
    }
    approaches
}

/// Every vertex a route reaches from the start node without passing `avoided`.
fn bypassing(topology: &Topology, avoided: Vertex) -> BTreeSet<Vertex> {
    let start = Vertex::Node(NodeId::Start);
    let mut seen = walk(topology, start, Some(avoided), false);
    seen.insert(start);
    seen
}

/// The column one branch of a brancher starts in: its case node's column for a
/// choice, and the branch column its exit leaves by for a question.
pub(super) fn branch_column(
    arrangement: &super::Arrangement,
    flow: &Flow,
    block: usize,
    branch: usize,
) -> Option<i32> {
    if flow.blocks[block].kind == BlockKind::Choice {
        return arrangement
            .column
            .get(&Vertex::Node(NodeId::Case {
                choice: block,
                branch,
            }))
            .copied();
    }
    let exit = ExitId {
        node: NodeId::Block(block),
        branch: Some(branch),
    };
    Some(
        arrangement
            .column
            .get(&Vertex::Node(NodeId::Block(block)))?
            + arrangement.exit_offset.get(&exit)?,
    )
}
