//! Constructs and independently verifies a diagram arrangement.
//!
//! `preferred` seeks readable diagrams by varying sunk tails, contour sides,
//! and corridor shapes. Conflicts guide a finite search with no repeated states
//! or resource cutoff; all other placement and routing choices are derived.
//! If it exhausts its candidates or verification fails, `sweep` decides
//! realizability. Only sweep exhaustion proves the topology impossible.
//!
//! `kaalang-render` may compact the verified arrangement; macro compilation skips it.

use std::collections::{BTreeMap, BTreeSet};

use kaalang_model::{
    Arrangement, Contour, Flow, Route, Run, RunLine, Side,
    topology::{Connection, Destination, NodeId, Topology, Vertex},
};

pub use self::verify::ArrangementGeometry;

mod choice;
mod cycle;
mod end;
mod normalize;
mod place;
mod regions;
mod route;
mod stage;
mod sweep;
mod verify;

/// The sole arrival that keeps an ordinary vertex in its predecessor's
/// column. A case may be reached by a distributor detour, an iteration
/// tail may finish at either end of its incoming rail, and a for-end keeps
/// its for-entry's column instead.
fn serial_arrival(topology: &Topology, vertex: Vertex) -> Option<&Connection> {
    if matches!(vertex, Vertex::Node(NodeId::Case { .. }))
        || matches!(vertex, Vertex::Node(node) if topology.for_entry(node).is_some())
        || topology
            .cycles
            .iter()
            .any(|cycle| vertex == Vertex::Junction(cycle.tail))
    {
        return None;
    }
    let mut arrivals = topology.incoming(vertex);
    let first = arrivals.next()?;
    arrivals.next().is_none().then_some(first)
}

/// The index of one vertex in `Topology::vertices`.
///
/// # Panics
///
/// Panics if the vertex is not projected.
fn index_of(topology: &Topology, vertex: Vertex) -> usize {
    topology
        .vertices
        .binary_search(&vertex)
        .expect("a projected vertex")
}

/// Transitive closure of an adjacency matrix over `Topology::vertices`.
/// Reachability has no distances: one machine word propagates 64 vertices.
///
/// A vertex reaches itself only through a cycle; a caller wanting a reflexive
/// relation sets the diagonal itself.
fn close_paths(paths: &mut [Vec<bool>]) {
    let words = paths.len().div_ceil(u64::BITS as usize);
    let mut packed = paths
        .iter()
        .map(|row| {
            let mut bits = vec![0_u64; words];
            for (v, &reachable) in row.iter().enumerate() {
                if reachable {
                    bits[v / u64::BITS as usize] |= 1 << (v % u64::BITS as usize);
                }
            }
            bits
        })
        .collect::<Vec<_>>();
    for k in 0..paths.len() {
        let through = packed[k].clone();
        for row in &mut packed {
            if row[k / u64::BITS as usize] & (1 << (k % u64::BITS as usize)) != 0 {
                for (word, next) in row.iter_mut().zip(&through) {
                    *word |= next;
                }
            }
        }
    }
    for (row, bits) in paths.iter_mut().zip(packed) {
        for (v, reachable) in row.iter_mut().enumerate() {
            *reachable = bits[v / u64::BITS as usize] & (1 << (v % u64::BITS as usize)) != 0;
        }
    }
}

/// Reusable checks for arrangements of one analyzed and projected flow.
///
/// The flow and topology must come from the same compiler analysis and
/// projection. Construction caches the topology facts shared by every check.
pub struct ArrangementChecks<'a> {
    flow: &'a Flow,
    topology: &'a Topology,
    shape: verify::Shape,
}

impl<'a> ArrangementChecks<'a> {
    #[must_use]
    pub fn new(flow: &'a Flow, topology: &'a Topology) -> Self {
        Self {
            flow,
            topology,
            shape: verify::Shape::of(flow, topology),
        }
    }

    /// Checks a complete construction result against the diagram rules.
    ///
    /// Missing or inconsistent arrangement references produce an error rather
    /// than being indexed.
    ///
    /// # Errors
    ///
    /// Returns the first spatial rule the arrangement breaks.
    pub fn verify(&self, arrangement: &Arrangement) -> Result<(), String> {
        verify::arrangement_with_shape(self.flow, self.topology, arrangement, &self.shape)
    }

    /// Checks terminal rows, precedence and serial columns before normalization.
    ///
    /// `allow_order_exception` is consulted only for placement-only edges in
    /// [`Topology::order`], never for drawn connections. This is a partial
    /// check; call [`Self::normalize_geometry`] for the remaining rules.
    ///
    /// # Errors
    ///
    /// Returns the first placement rule the arrangement breaks.
    pub fn verify_placement(
        &self,
        arrangement: &Arrangement,
        allow_order_exception: impl FnMut(&Connection) -> bool,
    ) -> Result<(), String> {
        verify::placement(self.topology, arrangement, allow_order_exception)
    }

    /// Normalizes coordinates, then checks choices and abstract geometry.
    ///
    /// Taking ownership lets a caller retain its current arrangement until this
    /// returns `Ok`. This is a partial check; call [`Self::verify_placement`]
    /// before normalization.
    ///
    /// # Errors
    ///
    /// Returns the first coverage, common geometry or additional rule the
    /// arrangement breaks.
    pub fn normalize_geometry(
        &self,
        mut arrangement: Arrangement,
        additional: impl FnOnce(&ArrangementGeometry) -> Result<(), String>,
    ) -> Result<Arrangement, String> {
        verify::coverage(self.topology, &arrangement)?;
        normalize::arrangement(&mut arrangement);
        verify::geometry_after_coverage(
            self.flow,
            self.topology,
            &arrangement,
            &self.shape,
            additional,
        )?;
        Ok(arrangement)
    }
}

/// Alternative corridor shapes, tried in this order.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Shape {
    /// Turn sideways in the gap below the source and descend the rest of the
    /// way in the destination's column.
    #[default]
    Direct,
    /// Descend in the source's column and turn sideways in the gap above the
    /// destination.
    Deferred,
    /// Leave the diagram on the side it is heading and come back, clear of
    /// everything in between.
    Aside,
}

impl Shape {
    const ALL: [Self; 3] = [Self::Direct, Self::Deferred, Self::Aside];
}

/// Deduplicates equivalent shapes: junction arrivals keep separate descents
/// until the merge rail, making `Direct` and `Deferred` identical.
fn normalize(topology: &Topology, shapes: &mut [Shape]) {
    for (index, shape) in shapes.iter_mut().enumerate() {
        if *shape == Shape::Deferred
            && matches!(
                topology.connections[index].destination,
                Destination::Junction(_)
            )
        {
            *shape = Shape::Direct;
        }
    }
}

/// Why construction returned no arrangement.
#[derive(Debug)]
pub enum Refusal {
    /// No arrangement of the topology conforms.
    Impossible(Reason),
    /// The topology contradicts itself, or the sweep's arrangement fails its
    /// own check: a compiler defect.
    Internal(String),
}

/// What keeps a topology from being drawn, by the parts in the way: blocks by
/// position, connections in `Topology::connections` order and cycles in
/// `Topology::cycles` order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reason {
    /// The results of the cycle `header` heads cannot leave it in declaration
    /// order.
    OutputsOutOfOrder { header: usize },
    /// A sideways run of `connection` crosses `other`, which passes straight
    /// through the same row gap.
    RunsAcross { connection: usize, other: usize },
    /// A sideways run of `connection` covers both ends of one of `other`'s.
    RunsAcrossBothEnds { connection: usize, other: usize },
    /// `connection` cannot share a row gap with the routes it meets there.
    SharesRow { connection: usize },
    /// `connection` crosses `other`.
    Crosses { connection: usize, other: usize },
    /// The back edge of `cycle` cannot climb `side` of its body. The preferred
    /// search changes that cycle's rank or contour next.
    BackEdge {
        cycle: usize,
        side: Side,
        climb: Climb,
    },
    /// The sweep ran out of alternatives; `vertex` is the deepest it placed.
    Exhausted { vertex: Vertex },
    /// No conforming arrangement, and no part to blame.
    Unarrangeable,
}

/// Why the outermost lane a back edge tried is taken.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Climb {
    /// It would climb inside the body it leaves.
    Inside,
    /// It would cross this connection, which the preferred search gives a
    /// longer corridor next.
    Crosses(usize),
    /// It would cross the back edge of a nested cycle.
    CrossesNested,
}

/// Why the preferred search returned no arrangement.
enum Preferred {
    /// Every arrangement of this shape was tried, and none conforms.
    Exhausted,
    /// The topology contradicts itself, so no shape can draw it.
    Inconsistent(String),
}

/// Runs the preferred search, falling back to the complete sweep.
///
/// # Errors
///
/// Refuses as impossible when the sweep is exhausted; as internal on
/// contradictory projection or a failed sweep verification.
///
/// # Panics
///
/// May panic if the inputs are not corresponding analyzed parts of one valid
/// flow, for example if the implicit end block or referenced vertices are absent.
pub fn construct(flow: &Flow, topology: &Topology) -> Result<Arrangement, Refusal> {
    match preferred(flow, topology) {
        Ok(arrangement) => match ArrangementChecks::new(flow, topology).verify(&arrangement) {
            Ok(()) => return Ok(arrangement),
            Err(reason) => disagreed(&reason),
        },
        Err(Preferred::Inconsistent(reason)) => return Err(Refusal::Internal(reason)),
        Err(Preferred::Exhausted) => {}
    }
    // The sweep verifies its completed witness before returning it.
    sweep::search(flow, topology)
}

/// Fails unit tests on a preferred-search defect; other builds fall back to the sweep.
fn disagreed(reason: &str) {
    #[cfg(test)]
    panic!("the preferred search returned an arrangement the check rejects: {reason}");
    #[cfg(not(test))]
    let _ = reason;
}

/// Conflict-guided search of the preferred shapes. Inconsistency indicates a
/// projection defect.
fn preferred(flow: &Flow, topology: &Topology) -> Result<Arrangement, Preferred> {
    // Branch widths depend on topology, not the ranks or contours tried below.
    let footprints = place::footprints(topology, flow);
    let tails = topology
        .cycles
        .iter()
        .map(|cycle| Vertex::Junction(cycle.tail))
        .collect::<Vec<_>>();
    let sides = topology
        .cycles
        .iter()
        .map(|cycle| {
            if cycle.prefer_left {
                Side::Left
            } else {
                Side::Right
            }
        })
        .collect::<Vec<_>>();

    let every_tail = tails.iter().copied().collect::<BTreeSet<_>>();
    let mut pending = vec![(BTreeSet::new(), sides)];
    let mut seen = BTreeSet::new();
    while let Some((sunk, sides)) = pending.pop() {
        if !seen.insert((sunk.clone(), sides.clone())) {
            continue;
        }
        match corridors(flow, topology, &footprints, &sunk, &sides) {
            Ok(arrangement) => return Ok(arrangement),
            Err(Refusal::Internal(reason)) => return Err(Preferred::Inconsistent(reason)),
            Err(Refusal::Impossible(reason)) => {
                // Lowering every tail is the last resort, blamed or not: a
                // route crossing a nested body can pass below it instead.
                pending.push((every_tail.clone(), sides.clone()));
                if let Reason::BackEdge { cycle: index, .. } = reason {
                    // Pushed in reverse order of preference: flipping one
                    // contour is tried before lowering one tail.
                    let mut lowered = sunk.clone();
                    lowered.insert(tails[index]);
                    pending.push((lowered, sides.clone()));
                    let mut flipped = sides.clone();
                    flipped[index] = match sides[index] {
                        Side::Left => Side::Right,
                        Side::Right => Side::Left,
                    };
                    pending.push((sunk.clone(), flipped));
                }
            }
        }
    }
    Err(Preferred::Exhausted)
}

/// Queues wider shapes in reverse order so the stack tries the nearest first.
fn widen(pending: &mut Vec<Vec<Shape>>, shapes: &[Shape], connection: usize) {
    for later in Shape::ALL
        .into_iter()
        .filter(|shape| *shape > shapes[connection])
        .rev()
    {
        let mut next = shapes.to_vec();
        next[connection] = later;
        pending.push(next);
    }
}

/// Resolves corridors for fixed ranks and contour sides, widening a conflicting
/// route at each step. Each shape assignment is visited at most once.
fn corridors(
    flow: &Flow,
    topology: &Topology,
    footprints: &place::Footprints,
    sunk: &BTreeSet<Vertex>,
    sides: &[Side],
) -> Result<Arrangement, Refusal> {
    let placement = place::place(topology, footprints, sunk, sides).map_err(Refusal::Internal)?;
    // No corridor shape moves a column, so results placed out of declaration
    // order leave nothing to try here.
    if let Some(boundary) = topology.cycle_boundaries.iter().find(|boundary| {
        !boundary.results.windows(2).all(|pair| {
            placement.column[&Vertex::from(pair[0])] < placement.column[&Vertex::from(pair[1])]
        })
    }) {
        return Err(Refusal::Impossible(Reason::OutputsOutOfOrder {
            header: boundary.header,
        }));
    }
    let count = topology.connections.len();
    let mut pending = vec![vec![Shape::default(); count]];
    let mut seen = BTreeSet::new();
    let mut blocked = None;
    while let Some(mut shapes) = pending.pop() {
        normalize(topology, &mut shapes);
        if !seen.insert(shapes.clone()) {
            continue;
        }
        let plan = match route::plan(topology, &placement, &shapes) {
            Ok(plan) => plan,
            Err(route::Blocked { connection, reason }) => {
                blocked.get_or_insert(reason);
                widen(&mut pending, &shapes, connection);
                continue;
            }
        };
        let mut arrangement = assemble(topology, placement.clone(), &plan);
        // Crossings that gap ordering alone cannot see, over the complete
        // polylines including side departures on node rows. Shared
        // destinations allow collinear bundles, not arbitrary crossings.
        let (_, lines) = verify::drawing(topology, &arrangement);
        if let Some((left, right)) = verify::crossing(topology, &lines) {
            blocked.get_or_insert(Reason::Crosses {
                connection: left,
                other: right,
            });
            // Either participant may move.
            for connection in [right, left] {
                widen(&mut pending, &shapes, connection);
            }
            continue;
        }
        match cycle::contours(flow, topology, &arrangement, sides) {
            Ok(contours) => {
                arrangement.contours = contours;
                return Ok(arrangement);
            }
            Err(reason) => {
                // Widening the blocking route may free the contour.
                if let Reason::BackEdge {
                    climb: Climb::Crosses(connection),
                    ..
                } = reason
                {
                    widen(&mut pending, &shapes, connection);
                }
                blocked.get_or_insert(reason);
            }
        }
    }

    Err(Refusal::Impossible(
        blocked.unwrap_or(Reason::Unarrangeable),
    ))
}

/// Collects the chosen placement and corridors into one record. The contours
/// are decided against it and filled in afterwards.
fn assemble(topology: &Topology, placement: place::Placement, plan: &route::Plan) -> Arrangement {
    let routes = topology
        .connections
        .iter()
        .enumerate()
        .map(|(index, wire)| Route {
            departure: route::departure_column(&placement, wire.source, wire.destination),
            arrival: placement.column[&wire.destination],
            runs: plan.crossings[index]
                .iter()
                .filter(|(_, crossing)| crossing.sideways())
                .map(|(gap, crossing)| Run {
                    line: RunLine::Lane {
                        gap: *gap,
                        lane: plan.lanes[&(index, *gap)],
                    },
                    enter: crossing.enter,
                    exit: crossing.exit,
                })
                .chain(plan.arrivals.get(&index).copied())
                .collect(),
        })
        .collect();
    let exit_offset = topology
        .exits
        .iter()
        .map(|exit| (exit.id, placement.footprints.offset(exit.id)))
        .collect();
    Arrangement {
        rank: placement.rank,
        ranks: placement.ranks,
        column: placement.column,
        exit_offset,
        routes,
        gap_lanes: plan.gap_lanes.clone(),
        contours: Vec::new(),
        back_routes: BTreeMap::new(),
    }
}

#[cfg(test)]
mod tests;
