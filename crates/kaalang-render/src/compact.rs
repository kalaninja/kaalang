use std::collections::BTreeSet;

use kaalang_model::{
    Arrangement, Contour, Run, RunLine, SemanticModel, Side,
    topology::{Connection, Source, Topology, Vertex},
};

use crate::ArrangementVerifier;

/// Compacts `model.arrangement` in place as RFC 0003 §2.3 specifies, keeping
/// each normalized replacement only after the verifier accepts it, so a
/// failure preserves the existing witness. Each of `model.stages` needs its own
/// call. Terminates as ranks rise, then contours approach their bodies and
/// coordinates, lanes, and runs disappear.
pub fn compact_arrangement(model: &mut SemanticModel) {
    let verifier = ArrangementVerifier::new(&model.flow, &model.topology);
    arrangement(&verifier, &model.topology, &mut model.arrangement);
}

fn arrangement(verifier: &ArrangementVerifier<'_>, topology: &Topology, built: &mut Arrangement) {
    clear_nested_cycles(verifier, topology, built);
    loop {
        let mut changed = contours(verifier, topology, built);
        changed |= shortcuts(verifier, built);
        changed |= departures(verifier, topology, built);
        changed |= lanes(verifier, built);
        changed |= lift(verifier, topology, built);
        changed |= rows(verifier, topology, built);
        // Last, since a column that moves early can stand in the way of a lift.
        if !changed && !columns(verifier, built) {
            break;
        }
    }
}

/// Construction ignores the rectangles of nested cycles, and compaction cannot
/// start from a witness that they refuse. Moves all straight back edges out past
/// them at once, then each one back to its nearest lane.
fn clear_nested_cycles(
    verifier: &ArrangementVerifier<'_>,
    topology: &Topology,
    built: &mut Arrangement,
) {
    if built.contours.is_empty()
        || !built.back_routes.is_empty()
        || verifier.normalize(built.clone()).is_ok()
    {
        return;
    }
    let mut candidate = built.clone();
    for (contour, cycle) in candidate.contours.iter_mut().zip(&topology.cycles) {
        let boundary = topology
            .cycle_boundaries
            .iter()
            .find(|boundary| boundary.header == cycle.header)
            .expect("a repeating cycle has a boundary");
        let cycles = topology.cycles.iter().map(|nested| nested.header);
        let boundaries = topology.cycle_boundaries.iter().map(|nested| nested.header);
        contour.lane = cycles
            .chain(boundaries)
            .filter(|&header| boundary.encloses(header))
            .count();
    }
    if keep(verifier, built, candidate) {
        for index in (0..built.contours.len()).rev() {
            let Contour { column, lane, .. } = built.contours[index];
            nearest_lane(verifier, built, index, column, lane);
        }
    }
}

/// Join adjacent horizontal lanes when their routes can share one rail.
fn lanes(verifier: &ArrangementVerifier<'_>, built: &mut Arrangement) -> bool {
    let mut changed = false;
    for gap in 0..built.gap_lanes.len() {
        for lane in (1..built.gap_lanes[gap]).rev() {
            if lane >= built.gap_lanes[gap] {
                continue;
            }
            let mut candidate = built.clone();
            candidate.gap_lanes[gap] -= 1;
            for route in candidate.all_routes_mut() {
                for run in &mut route.runs {
                    if let RunLine::Lane {
                        gap: at,
                        lane: level,
                    } = &mut run.line
                    {
                        *level -= usize::from(*at == gap && *level >= lane);
                    }
                }
            }
            changed = keep(verifier, built, candidate) || changed;
        }
    }
    changed
}

/// Bring a straight back edge to the edge of its whole body when the gap is free.
fn contours(
    verifier: &ArrangementVerifier<'_>,
    topology: &Topology,
    built: &mut Arrangement,
) -> bool {
    let mut changed = false;
    if built.back_routes.is_empty() {
        for (index, cycle) in topology.cycles.iter().enumerate().rev() {
            let body = verifier.body_vertices(cycle.header);
            let columns = body.iter().map(|vertex| built.column[vertex]);
            let column = match built.contours[index].side {
                Side::Left => columns.min(),
                Side::Right => columns.max(),
            }
            .expect("a cycle body includes its entry and tail");
            if column == built.contours[index].column {
                continue;
            }
            changed |= nearest_lane(verifier, built, index, column, topology.cycles.len());
        }
    }
    changed
}

/// Move one back edge to the nearest of the first `lanes` lanes beside `column`.
fn nearest_lane(
    verifier: &ArrangementVerifier<'_>,
    built: &mut Arrangement,
    index: usize,
    column: i32,
    lanes: usize,
) -> bool {
    (0..lanes).any(|lane| {
        let mut candidate = built.clone();
        candidate.contours[index].column = column;
        candidate.contours[index].lane = lane;
        keep(verifier, built, candidate)
    })
}

/// Replace successive sideways runs with one of their direct shortcuts.
fn shortcuts(verifier: &ArrangementVerifier<'_>, built: &mut Arrangement) -> bool {
    let mut changed = false;
    for wire in 0..built.routes.len() {
        'shortcut: for first in 0..built.routes[wire].runs.len() {
            for last in (first + 1..built.routes[wire].runs.len()).rev() {
                for at in [first, last] {
                    let runs = &built.routes[wire].runs;
                    let mut run = runs[at];
                    run.enter = runs[first].enter;
                    run.exit = runs[last].exit;
                    let mut candidate = built.clone();
                    candidate.routes[wire]
                        .runs
                        .splice(first..=last, (run.enter != run.exit).then_some(run));
                    if keep(verifier, built, candidate) {
                        changed = true;
                        break 'shortcut;
                    }
                }
            }
        }
    }
    changed
}

/// The routes whose first run turns, right below the brancher, into the column
/// their branch owns. Construction starts such a route at the merge column;
/// that jog is a bend the route does not need.
fn steps_below<'a>(
    topology: &'a Topology,
    built: &'a Arrangement,
) -> impl Iterator<Item = usize> + 'a {
    topology
        .connections
        .iter()
        .enumerate()
        .filter_map(|(index, wire)| {
            let Source::Exit(exit) = wire.source else {
                return None;
            };
            let first = built.routes[index].runs.first()?;
            let RunLine::Lane { gap, .. } = first.line else {
                return None;
            };
            (gap == built.rank[&Vertex::Node(exit.node)] && first.exit == built.exit_column(exit))
                .then_some(index)
        })
}

/// Leave a branch in the column its route turned into right below the
/// brancher, so the route departs straight into its descent.
fn departures(
    verifier: &ArrangementVerifier<'_>,
    topology: &Topology,
    built: &mut Arrangement,
) -> bool {
    let mut changed = false;
    for index in steps_below(topology, built).collect::<Vec<_>>() {
        let mut candidate = built.clone();
        let route = &mut candidate.routes[index];
        route.departure = route.runs.remove(0).exit;
        changed = keep(verifier, built, candidate) || changed;
    }
    changed
}

/// Merge a column into one on its left where the full column and crossing rules
/// permit it.
fn columns(verifier: &ArrangementVerifier<'_>, built: &mut Arrangement) -> bool {
    let mut changed = false;
    for column in (1..=widest(built)).rev() {
        if column > widest(built) {
            continue;
        }
        for target in targets(built, column) {
            let candidate = merge_column(built, column, target);
            if keep(verifier, built, candidate) {
                changed = true;
                break;
            }
        }
    }
    changed
}

/// The columns that `column` may join, best first. One with a vertex or a
/// contour tries only its neighbor, to save time.
fn targets(built: &Arrangement, column: i32) -> Vec<i32> {
    let has_vertex = |at| built.column.values().any(|&x| x == at);
    let has_contour = built
        .contours
        .iter()
        .any(|contour| contour.column == column);
    if has_vertex(column) || has_contour {
        return vec![column - 1];
    }
    // A column with a vertex or a branch is drawn as wide as a node. A branch
    // joins another such column, or else stays as far right as it can: between
    // two columns it would take its width on both sides.
    let wide = |at| {
        has_vertex(at)
            || built
                .exit_offset
                .keys()
                .any(|&exit| built.exit_column(exit) == at)
    };
    let mut targets = (0..column).collect::<Vec<_>>();
    if wide(column) {
        targets.sort_by_key(|&at| if wide(at) { (0, at) } else { (1, -at) });
    }
    targets
}

/// `built` with `column` moved into `target` on its left. The gap it leaves
/// closes in normalization.
fn merge_column(built: &Arrangement, column: i32, target: i32) -> Arrangement {
    let mut merged = built.clone();
    map_columns(&mut merged, |x| if x == column { target } else { x });
    merged
}

/// The rightmost column in use: a route, a branch or a contour may stand right
/// of every vertex.
fn widest(built: &Arrangement) -> i32 {
    let mut widest = 0;
    map_columns(&mut built.clone(), |x| {
        widest = widest.max(x);
        x
    });
    widest
}

/// Lift one vertex and its arrivals; a shared fan-out may reuse an existing lane.
fn lift(verifier: &ArrangementVerifier<'_>, topology: &Topology, built: &mut Arrangement) -> bool {
    let mut changed = false;
    let mut refused = BTreeSet::new();
    for &vertex in &topology.vertices {
        let above = |edge: &Connection| built.rank[&Vertex::from(edge.source)];
        // A connection descends unless it may run along one row. No placement
        // relation may rise — except the one that only orders a cycle's
        // completion after its body. The boundary rule decides where that may
        // stand, and `keep` checks it, so the candidates above the body are
        // worth constructing.
        let first = topology
            .incoming(vertex)
            .map(|edge| above(edge) + usize::from(!topology.same_row_junction(edge)))
            .chain(
                topology
                    .order
                    .iter()
                    .filter(|edge| {
                        edge.destination == vertex && !verifier.may_rise_beside(built, edge)
                    })
                    .map(above),
            )
            .fold(1, usize::max);
        'earlier: for rank in first..built.rank[&vertex] {
            // Placement reads no lane, so one check rules a rank out for all.
            let current = built
                .rank
                .insert(vertex, rank)
                .expect("every vertex has a rank");
            let placed = verifier.places(built);
            built.rank.insert(vertex, current);
            if !placed {
                continue;
            }
            let gap = rank - 1;
            for lane in 0..=built.gap_lanes[gap] {
                let candidate = lift_vertex(topology, built, vertex, rank, lane);
                if adopt(built, verifier.normalize_placed(candidate)) {
                    changed = true;
                    lift_chain(verifier, topology, built, vertex, &mut refused);
                    break 'earlier;
                }
            }
        }
    }
    changed
}

/// `built` with `vertex` lifted to `rank`, its arrivals turning in `lane` of the
/// gap above.
fn lift_vertex(
    topology: &Topology,
    built: &Arrangement,
    vertex: Vertex,
    rank: usize,
    lane: usize,
) -> Arrangement {
    let gap = rank - 1;
    let mut lifted = built.clone();
    lifted.rank.insert(vertex, rank);
    for (index, _) in topology
        .connections
        .iter()
        .enumerate()
        .filter(|(_, wire)| wire.destination == vertex)
    {
        let route = &mut lifted.routes[index];
        route.runs.retain(|run| match run.line {
            RunLine::Rank(at) => at < rank,
            RunLine::Lane { gap: at, .. } => at < gap,
        });
        let enter = route.runs.last().map_or(route.departure, |run| run.exit);
        if enter != route.arrival {
            route.runs.push(Run {
                line: if matches!(vertex, Vertex::Junction(_)) {
                    RunLine::Rank(rank)
                } else {
                    lifted.gap_lanes[gap] = lifted.gap_lanes[gap].max(lane + 1);
                    RunLine::Lane { gap, lane }
                },
                enter,
                exit: route.arrival,
            });
        }
    }
    lifted
}

/// Bring the serial chain below a lifted vertex up behind it with one check of
/// the flow instead of one for each node. `refused` holds the last node of each
/// refused chain, so that the nodes above it do not try the chain again.
fn lift_chain(
    verifier: &ArrangementVerifier<'_>,
    topology: &Topology,
    built: &mut Arrangement,
    vertex: Vertex,
    refused: &mut BTreeSet<Vertex>,
) {
    // Junctions rise after every node, so `rows` folds the chain below one first.
    if matches!(vertex, Vertex::Junction(_)) {
        return;
    }
    let mut candidate = built.clone();
    let (mut last, mut rank) = (vertex, built.rank[&vertex]);
    while let Some(edge) = topology.outgoing(last).next()
        && topology.outgoing(last).count() == 1
        && let Vertex::Node(next) = edge.destination
        && topology.single_arrival(next)
        // An end or a stage transition may wait for nodes outside the chain.
        && topology.outgoing(edge.destination).next().is_some()
        // A sideways run would stay below the node it enters.
        && built.column[&edge.destination] == built.column[&last]
        && rank + 1 < built.rank[&edge.destination]
    {
        (last, rank) = (edge.destination, rank + 1);
        candidate.rank.insert(last, rank);
    }
    // One node costs the same check when it rises on its own.
    if rank > built.rank[&vertex] + 1
        && !refused.contains(&last)
        && !keep(verifier, built, candidate)
    {
        refused.insert(last);
    }
}

/// Fold consecutive ranks where no connection holds them apart.
fn rows(verifier: &ArrangementVerifier<'_>, topology: &Topology, built: &mut Arrangement) -> bool {
    // A fold moves no row above it, so these stay held for the rest of the pass.
    let held = topology
        .connections
        .iter()
        .filter(|edge| !topology.same_row_junction(edge))
        .map(|edge| {
            (
                built.rank[&Vertex::from(edge.source)],
                built.rank[&edge.destination],
            )
        })
        .filter_map(|(from, to)| (from + 1 == to).then_some(to))
        .collect::<BTreeSet<_>>();
    let mut changed = false;
    for rank in (2..built.ranks).rev() {
        if !held.contains(&rank) {
            let candidate = fold_row(built, rank);
            changed = keep(verifier, built, candidate) || changed;
        }
    }
    changed
}

/// `built` with `rank` folded into the one above it, preserving the order of
/// their routing lanes.
fn fold_row(built: &Arrangement, rank: usize) -> Arrangement {
    let mut folded = built.clone();
    for row in folded.rank.values_mut() {
        *row -= usize::from(*row >= rank);
    }
    let lanes = folded.gap_lanes[rank - 2];
    for route in folded.all_routes_mut() {
        for run in &mut route.runs {
            match &mut run.line {
                RunLine::Rank(row) => *row -= usize::from(*row >= rank),
                RunLine::Lane { gap, lane } => {
                    if *gap == rank - 1 {
                        *lane += lanes;
                    }
                    *gap -= usize::from(*gap >= rank - 1);
                }
            }
        }
    }
    folded.gap_lanes[rank - 2] += folded.gap_lanes.remove(rank - 1);
    folded.ranks -= 1;
    folded
}

fn keep(
    verifier: &ArrangementVerifier<'_>,
    built: &mut Arrangement,
    candidate: Arrangement,
) -> bool {
    adopt(built, verifier.normalize(candidate))
}

fn adopt(built: &mut Arrangement, normalized: Result<Arrangement, String>) -> bool {
    let Ok(candidate) = normalized else {
        return false;
    };
    *built = candidate;
    true
}

fn map_columns(built: &mut Arrangement, mut map: impl FnMut(i32) -> i32) {
    for (exit, offset) in &mut built.exit_offset {
        let column = built.column[&Vertex::Node(exit.node)];
        *offset = map(column + *offset) - map(column);
    }
    for column in built.column.values_mut() {
        *column = map(*column);
    }
    for contour in &mut built.contours {
        contour.column = map(contour.column);
    }
    for route in built.all_routes_mut() {
        route.departure = map(route.departure);
        route.arrival = map(route.arrival);
        for run in &mut route.runs {
            run.enter = map(run.enter);
            run.exit = map(run.exit);
        }
    }
}

#[cfg(test)]
mod tests {
    use kaalang_model::topology::{NodeId, NodeKind};
    use kaalang_testing::{
        corpus::{Suite, corpus, flow_named as fixture},
        shapes,
    };

    use super::*;

    /// The flow declared by `crates/kaalang/tests/<dir>/<stem>.rs`, named after the file.
    macro_rules! fixture {
        ($dir:literal, $stem:literal) => {
            fixture(
                include_str!(concat!("../../kaalang/tests/", $dir, "/", $stem, ".rs")),
                $stem,
            )
        };
    }

    fn transitions(topology: &Topology) -> Vec<Vertex> {
        topology
            .nodes
            .iter()
            .filter(|node| node.kind == NodeKind::StageTransition)
            .map(|node| Vertex::Node(node.id))
            .collect()
    }

    #[test]
    fn stage_transitions_keep_their_final_row_through_compaction() {
        let function = fixture!("flow/stage", "stage_cycle_alternative_outputs");
        let mut model = kaalang_compiler::build(&function).unwrap();
        let mut stages = std::mem::take(&mut model.stages);
        for part in std::iter::once(&mut model).chain(stages.iter_mut()) {
            compact_arrangement(part);
            let transitions = transitions(&part.topology);
            let Some(first) = transitions.first() else {
                continue;
            };
            let row = part.arrangement.rank[first];
            assert!(
                transitions
                    .iter()
                    .all(|transition| part.arrangement.rank[transition] == row)
            );
            assert!(
                part.topology
                    .vertices
                    .iter()
                    .filter(|vertex| !transitions.contains(vertex))
                    .all(|vertex| part.arrangement.rank[vertex] < row)
            );
            let mut broken = part.arrangement.clone();
            *broken.rank.get_mut(first).unwrap() -= 1;
            assert!(
                ArrangementVerifier::new(&part.flow, &part.topology)
                    .normalize(broken)
                    .is_err()
            );
        }
    }

    #[test]
    fn a_stage_with_a_cycle_compacts_both_transition_routes() {
        let function = fixture!("flow/stage", "stage_cycle_alternative_outputs");
        let mut model = kaalang_compiler::build(&function).unwrap();
        let stage = &mut model.stages[0];
        assert!(!stage.topology.cycles.is_empty());
        let transitions = transitions(&stage.topology);
        assert!(transitions.len() >= 2);
        compact_arrangement(stage);
        ArrangementVerifier::new(&stage.flow, &stage.topology)
            .normalize(stage.arrangement.clone())
            .unwrap();
        let row = stage.arrangement.rank[&transitions[0]];
        assert!(
            transitions
                .iter()
                .all(|node| stage.arrangement.rank[node] == row)
        );
    }

    /// The verifier decides this on its own: the boundary rule reads the
    /// rectangle each cycle draws, not just the vertices and routes in it.
    #[test]
    fn an_outer_tail_cannot_join_a_column_inside_a_nested_frame() {
        let mut model =
            kaalang_compiler::build(&fixture!("flow/cycle", "nested_side_returns")).unwrap();
        compact_arrangement(&mut model);
        let tail = Vertex::Junction(model.topology.cycles[0].tail);
        let column = model.arrangement.column[&tail];
        let mut candidate = model.arrangement.clone();
        map_columns(&mut candidate, |x| x - i32::from(x >= column));
        let verifier = ArrangementVerifier::new(&model.flow, &model.topology);
        let original = model.arrangement.clone();
        let refused = verifier
            .normalize(candidate.clone())
            .expect_err("the outer return would cross the nested frame");
        assert!(refused.contains("cycle"), "{refused}");
        assert!(
            !keep(&verifier, &mut model.arrangement, candidate),
            "compaction refuses what the verifier refuses"
        );
        assert_eq!(model.arrangement, original);
    }

    /// A completion outside the cycle boundary may share its body's rows.
    #[test]
    fn a_completion_stands_beside_the_cycle_it_leaves() {
        for function in [
            fixture!("flow/cycle", "nested_side_returns"),
            fixture!("flow/cycle", "collect_steps"),
        ] {
            let name = &function.sig.ident;
            let mut model = kaalang_compiler::build(&function).unwrap();
            compact_arrangement(&mut model);
            let built = &model.arrangement;
            let beside = model.topology.cycle_boundaries.iter().any(|boundary| {
                let body = model.topology.body_vertices(boundary.header);
                let rows = body.iter().map(|vertex| built.rank[vertex]);
                let columns = body.iter().map(|vertex| built.column[vertex]);
                let (top, bottom) = (rows.clone().min(), rows.max());
                let (left, right) = (columns.clone().min(), columns.max());
                model
                    .topology
                    .connections
                    .iter()
                    .filter(|edge| boundary.results.contains(&edge.source))
                    .any(|edge| {
                        let (rank, column) = (
                            built.rank[&edge.destination],
                            built.column[&edge.destination],
                        );
                        Some(rank) >= top
                            && Some(rank) <= bottom
                            && (Some(column) < left || Some(column) > right)
                    })
            });
            assert!(
                beside,
                "{name}: every completion still waits out the body it leaves"
            );
        }
    }

    #[test]
    fn a_branch_that_stepped_sideways_below_its_brancher_departs_straight() {
        let function = fixture!("flow/wire", "early_branch_rejoins_below_a_side_branch");
        let mut model = kaalang_compiler::build(&function).unwrap();
        let stepping = steps_below(&model.topology, &model.arrangement).collect::<Vec<_>>();
        assert!(
            !stepping.is_empty(),
            "the fixture constructs a stepping departure"
        );
        let runs = stepping
            .iter()
            .map(|&index| model.arrangement.routes[index].runs.len())
            .collect::<Vec<_>>();
        compact_arrangement(&mut model);
        for (&index, &before) in stepping.iter().zip(&runs) {
            let Source::Exit(exit) = model.topology.connections[index].source else {
                unreachable!("only exits step below their brancher");
            };
            let route = &model.arrangement.routes[index];
            assert_eq!(route.departure, model.arrangement.exit_column(exit));
            assert!(route.runs.len() < before, "the step is gone");
        }
        assert_eq!(steps_below(&model.topology, &model.arrangement).count(), 0);
    }

    #[test]
    fn unused_lanes_can_disappear_together_during_compaction() {
        let source = kaalang_testing::shapes::cycle_routes(&["repeat", "repeat", "leave"]);
        let mut model =
            kaalang_compiler::build(&kaalang_testing::function(&source).unwrap()).unwrap();
        for lanes in &mut model.arrangement.gap_lanes {
            *lanes += 4;
        }
        let verifier = ArrangementVerifier::new(&model.flow, &model.topology);
        verifier.normalize(model.arrangement.clone()).unwrap();
        compact_arrangement(&mut model);
        ArrangementVerifier::new(&model.flow, &model.topology)
            .normalize(model.arrangement.clone())
            .unwrap();
    }

    #[test]
    fn compaction_is_deterministic_and_idempotent() {
        let source = kaalang_testing::shapes::cycle_routes(&["repeat", "repeat", "leave"]);
        let function = kaalang_testing::function(&source).unwrap();
        let mut first = kaalang_compiler::build(&function).unwrap();
        let mut second = kaalang_compiler::build(&function).unwrap();
        compact_arrangement(&mut first);
        compact_arrangement(&mut second);
        assert_eq!(first.arrangement, second.arrangement);

        let compacted = first.arrangement.clone();
        compact_arrangement(&mut first);
        assert_eq!(first.arrangement, compacted);
    }

    #[test]
    fn junction_arrivals_keep_their_rank_through_compaction() {
        let function = fixture!("flow/wire", "two_merges_reach_one_consumer");
        let mut model = kaalang_compiler::build(&function).unwrap();
        compact_arrangement(&mut model);
        ArrangementVerifier::new(&model.flow, &model.topology)
            .normalize(model.arrangement.clone())
            .unwrap();

        let arrivals = model
            .topology
            .connections
            .iter()
            .enumerate()
            .filter(|(_, wire)| matches!(wire.destination, Vertex::Junction(_)))
            .filter(|(index, wire)| {
                model.arrangement.routes[*index]
                    .runs
                    .last()
                    .is_some_and(|run| {
                        run.line == RunLine::Rank(model.arrangement.rank[&wire.destination])
                    })
            })
            .count();
        assert!(arrivals >= 2, "the fixture exercises sideways arrivals");
    }

    /// The vertex of the block with this description.
    fn block(model: &SemanticModel, description: &str) -> Vertex {
        let block = model
            .flow
            .blocks
            .iter()
            .position(|block| block.description.as_deref() == Some(description))
            .expect("the fixture has the block");
        Vertex::Node(NodeId::Block(block))
    }

    /// Construction leaves the lane's skipping branch right of every vertex,
    /// and only a jump past the column of the pause brings it beside its
    /// brancher.
    #[test]
    fn a_branch_jumps_past_a_column_that_refuses_it() {
        let mut model =
            kaalang_compiler::build(&fixture!("flow/cycle", "nested_for_side_branches")).unwrap();
        let question = block(&model, "Does the lane submit on this tick?");
        let wait = block(&model, "Wait out the pause.");
        let skipping = model
            .topology
            .connections
            .iter()
            .position(|wire| {
                matches!(wire.source, Source::Exit(exit) if Vertex::Node(exit.node) == question)
                    && matches!(wire.destination, Vertex::Junction(_))
            })
            .expect("the lane's question skips to the end of the body");
        let built = &model.arrangement;
        assert!(built.routes[skipping].departure > built.column.values().copied().max().unwrap());

        compact_arrangement(&mut model);
        let built = &model.arrangement;
        assert_eq!(built.routes[skipping].departure, 1);
        assert!(built.column[&wait] > 1, "the branch passed the pause");
    }

    /// Both columns then take less room than with the branch in the middle.
    #[test]
    fn a_branch_stays_right_of_a_route_that_passes_it() {
        let function = kaalang_testing::function(
            r#"
            #[kaa]
            fn probe(n: u32) {
                #[kaa::question("Go on?")]
                let (_on, _aside) = |&n| *n > 1;
                #[kaa::question("Go further?")]
                let (_further, _end) = |_on, &n| *n > 2;
                #[kaa::question("Finish early?")]
                let (_end, _late) = |_further, &n| *n > 3;
                #[kaa::action("Finish late.")]
                let _end = |_late| ();
                #[kaa::question("Step aside?")]
                let (_step, _end) = |_aside, &n| *n > 4;
                #[kaa::action("Step.")]
                let _end = |_step| ();
                || return;
            }
            "#,
        )
        .unwrap();
        let mut model = kaalang_compiler::build(&function).unwrap();
        compact_arrangement(&mut model);
        let question = block(&model, "Step aside?");
        let built = &model.arrangement;
        let (branch, _) = built
            .exit_offset
            .iter()
            .find(|&(exit, &offset)| Vertex::Node(exit.node) == question && offset > 0)
            .expect("the question has a side branch");
        assert!(built.exit_column(*branch) > built.column[&question] + 1);
        assert_eq!(built.exit_column(*branch), widest(built));
    }

    /// A column of routes that moves first takes the place a block would rise
    /// into, and the flow keeps a row more than its longest path.
    #[test]
    fn blocks_rise_before_a_column_of_routes_moves() {
        let function = kaalang_testing::function(
            r#"
            #[kaa]
            fn probe(n: u32) {
                #[kaa::question("Skip everything?")]
                let (_end, _go) = |&n| *n > 1;
                #[kaa::question("Go on?")]
                let (_on, _aside) = |_go, &n| *n > 2;
                #[kaa::question("Go further?")]
                let (_further, _end) = |_on, &n| *n > 3;
                #[kaa::action("Finish.")]
                let _end = |_further| ();
                #[kaa::action("Step aside.")]
                let _end = |_aside| ();
                || return;
            }
            "#,
        )
        .unwrap();
        let mut model = kaalang_compiler::build(&function).unwrap();
        compact_arrangement(&mut model);
        // The start, three questions, an action and the end.
        assert_eq!(model.arrangement.ranks, 6);
    }

    /// Every fixture and pair of questions, compacted, expanded and collapsed.
    fn for_each_compacted(check: impl Fn(&str, &ArrangementVerifier<'_>, &Topology, &Arrangement)) {
        let fixtures = corpus(Suite::All)
            .into_iter()
            .map(|(name, function, _)| (name, function));
        let generated = shapes::question_pairs().into_iter().map(|source| {
            let function = kaalang_testing::function(&source).unwrap();
            (source, function)
        });
        for ((name, function), collapsed) in fixtures
            .chain(generated)
            .flat_map(|flow| [(flow.clone(), false), (flow, true)])
        {
            let mut model =
                kaalang_compiler::build_with_options(&function, &|_| collapsed).unwrap();
            let mut stages = std::mem::take(&mut model.stages);
            for part in std::iter::once(&mut model).chain(&mut stages) {
                compact_arrangement(part);
                let verifier = ArrangementVerifier::new(&part.flow, &part.topology);
                let built = &part.arrangement;
                assert!(verifier.normalize(built.clone()).is_ok(), "{name}");
                check(&name, &verifier, &part.topology, built);
            }
        }
    }

    /// The diagrams pin the width they were drawn with, not that it is needed.
    #[test]
    fn compaction_leaves_no_column_that_could_join_one_on_its_left() {
        for_each_compacted(|name, verifier, _, built| {
            for column in (1..).take_while(|&x| merge_column(built, x, x - 1) != *built) {
                for target in 0..column {
                    assert!(
                        verifier
                            .normalize(merge_column(built, column, target))
                            .is_err(),
                        "column {column} could join {target}: {name}"
                    );
                }
            }
        });
    }

    #[test]
    fn compaction_leaves_no_row_that_could_fold_into_the_one_above() {
        for_each_compacted(|name, verifier, _, built| {
            for rank in 2..built.ranks {
                assert!(
                    verifier.normalize(fold_row(built, rank)).is_err(),
                    "row {rank} could fold into the one above: {name}"
                );
            }
        });
    }

    #[test]
    fn compaction_leaves_no_block_that_could_rise() {
        for_each_compacted(|name, verifier, topology, built| {
            for (&vertex, &current) in &built.rank {
                for rank in 1..current {
                    for lane in 0..=built.gap_lanes[rank - 1] {
                        assert!(
                            verifier
                                .normalize(lift_vertex(topology, built, vertex, rank, lane))
                                .is_err(),
                            "{vertex:?} in row {current} could rise to {rank}: {name}"
                        );
                    }
                }
            }
        });
    }
}
