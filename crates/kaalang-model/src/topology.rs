//! The nodes, exits, junctions and connections one flow projects to, and the
//! queries an arrangement and a renderer ask of them.

use std::{
    cmp::Ordering,
    collections::{BTreeMap, BTreeSet},
};

use crate::ProducerId;

/// One drawn unit: the synthetic start node, one block of the flow, or one case
/// derived from a choice. `Flow::blocks` carries the implicit end block last, so
/// end needs no variant of its own.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum NodeId {
    Start,
    Block(usize),
    Case { choice: usize, branch: usize },
}

impl NodeId {
    /// Orders start first, then each block followed by its cases.
    /// Derived enum order would put all cases after all blocks.
    const fn key(self) -> (usize, usize, usize) {
        match self {
            Self::Start => (0, 0, 0),
            Self::Block(block) => (block + 1, 0, 0),
            Self::Case { choice, branch } => (choice + 1, 1, branch),
        }
    }
}

impl Ord for NodeId {
    fn cmp(&self, other: &Self) -> Ordering {
        self.key().cmp(&other.key())
    }
}

impl PartialOrd for NodeId {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

/// The visual role of a node, which decides its shape and its accessible name.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NodeKind {
    Start,
    StageEntry,
    Action,
    Call,
    Cycle,
    Question,
    Select,
    Case,
    End,
    StageTransition,
    ForEntry,
    ForEnd,
}

/// One outgoing attachment point. A question, or a collapsed cycle with several
/// outputs, has one exit per branch, so `branch` names the output that exit
/// carries; every other exit leaves it unset, a select's distributor and a
/// case's own exit included.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ExitId {
    pub node: NodeId,
    pub branch: Option<usize>,
}

impl ExitId {
    #[must_use]
    pub const fn of(node: NodeId) -> Self {
        Self { node, branch: None }
    }
}

/// Where a connection starts: an exit or an implicit junction.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Source {
    Exit(ExitId),
    Junction(usize),
}

/// Where a connection ends: a node, or the junction a producer branch enters.
pub type Destination = Vertex;

/// Connections leaving distinct exits of one node stay distinct even when they
/// join the same pair of nodes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Connection {
    pub source: Source,
    pub destination: Destination,
}

/// Captions and captures are not stored: they derive from the flow.
#[derive(Clone)]
pub struct Node {
    pub id: NodeId,
    pub kind: NodeKind,
}

/// Exit and newly provided producers, including those with no outgoing connection.
#[derive(Clone)]
pub struct Exit {
    pub id: ExitId,
    /// In declaration order.
    pub provides: Vec<ProducerId>,
}

/// A cycle result may reuse the merge feeding its output; other structural
/// junctions merge no wires.
#[derive(Clone, Default)]
pub struct Junction {
    /// The positions in `Flow::merges` of the merges that meet here.
    pub merges: Vec<usize>,
    pub is_cycle_entry: bool,
    pub is_cycle_result: bool,
}

#[derive(Clone, Default)]
pub struct Topology {
    pub nodes: Vec<Node>,
    pub exits: Vec<Exit>,
    pub junctions: Vec<Junction>,
    pub connections: Vec<Connection>,
    /// Every node and junction, sorted in authored order, so a lookup is a
    /// binary search.
    pub vertices: Vec<Vertex>,
    /// Placement-only precedence, never drawn as execution.
    pub order: Vec<Connection>,
    pub back_edges: Vec<Connection>,
    pub cycle_boundaries: Vec<CycleBoundary>,
    /// Repeating loop cycles only, in header order, so an enclosing cycle comes
    /// before those nested in it. A for cycle has no back edge and is not listed.
    pub cycles: Vec<Cycle>,
    /// Connection positions by destination and by source, so a neighbour
    /// lookup is an index rather than a scan of every connection.
    arrivals: BTreeMap<Vertex, Vec<usize>>,
    departures: BTreeMap<Vertex, Vec<usize>>,
}

impl Topology {
    /// A topology of these parts with no placement-only precedence and no back
    /// edges yet, its connections indexed.
    #[must_use]
    pub fn new(
        nodes: Vec<Node>,
        exits: Vec<Exit>,
        junctions: Vec<Junction>,
        connections: Vec<Connection>,
        vertices: Vec<Vertex>,
        cycle_boundaries: Vec<CycleBoundary>,
        cycles: Vec<Cycle>,
    ) -> Self {
        let mut topology = Self {
            nodes,
            exits,
            junctions,
            connections,
            vertices,
            order: Vec::new(),
            back_edges: Vec::new(),
            cycle_boundaries,
            cycles,
            arrivals: BTreeMap::new(),
            departures: BTreeMap::new(),
        };
        topology.index();
        topology
    }

    /// Every vertex a cycle boundary holds: its body's, the cycles nested in
    /// it included, its entry, and its results.
    ///
    /// # Panics
    ///
    /// Panics if `boundary` is not one of this topology's.
    #[must_use]
    pub fn boundary_vertices(&self, boundary: &CycleBoundary) -> BTreeSet<Vertex> {
        let mut vertices = self.body_vertices(boundary.header);
        vertices.extend(boundary.results.iter().map(|&result| Vertex::from(result)));
        vertices
    }

    /// Vertices drawn inside the cycle body beginning at `header`: its own
    /// blocks and their cases, together with its entry and tail and those of the
    /// cycles nested in it.
    ///
    /// # Panics
    ///
    /// Panics if `header` heads no expanded cycle of this topology.
    #[must_use]
    pub fn body_vertices(&self, header: usize) -> BTreeSet<Vertex> {
        let own = self
            .cycle_boundaries
            .iter()
            .find(|boundary| boundary.header == header)
            .expect("an expanded cycle has a boundary");
        let body = header + 1..own.end;
        let results = own.results.as_slice();
        let mut vertices = BTreeSet::new();
        for node in &self.nodes {
            let block = match node.id {
                NodeId::Block(block) => block,
                NodeId::Case { choice, .. } => choice,
                NodeId::Start => continue,
            };
            if body.contains(&block) {
                vertices.insert(Vertex::Node(node.id));
            }
        }
        for cycle in &self.cycles {
            if cycle.header == header || body.contains(&cycle.header) {
                vertices.insert(Vertex::Junction(cycle.entry));
                vertices.insert(Vertex::Junction(cycle.tail));
            }
        }
        for boundary in &self.cycle_boundaries {
            if boundary.header == header {
                vertices.insert(boundary.entry);
                vertices.extend(
                    boundary
                        .results
                        .iter()
                        .map(|&result| Vertex::from(result))
                        .filter(|result| {
                            matches!(result, Vertex::Junction(junction)
                                if !self.junctions[*junction].merges.is_empty())
                        }),
                );
            } else if body.contains(&boundary.header) {
                vertices.insert(boundary.entry);
                vertices.extend(boundary.results.iter().map(|&result| Vertex::from(result)));
            }
        }
        // A wire merge or an export inside the body draws a junction and no node, so
        // the blocks alone miss it. Everything reaching such a junction comes from
        // the body, and a chain of them needs more than one pass.
        let mut settled = false;
        while !settled {
            settled = true;
            for junction in 0..self.junctions.len() {
                let vertex = Vertex::Junction(junction);
                if vertices.contains(&vertex) {
                    continue;
                }
                // Cycle interfaces and tails belong to their own lexical cycle.
                // Those of this body were inserted above; reaching an enclosing
                // boundary or a following cycle does not make that continuation
                // part of the body.
                if self
                    .cycles
                    .iter()
                    .any(|cycle| junction == cycle.entry || junction == cycle.tail)
                    || self.junctions[junction].is_cycle_result
                {
                    continue;
                }
                let mut arrivals = self.incoming(vertex).peekable();
                if arrivals.peek().is_some()
                    && arrivals.all(|edge| {
                        !results.contains(&edge.source)
                            && vertices.contains(&Vertex::from(edge.source))
                    })
                {
                    vertices.insert(vertex);
                    settled = false;
                }
            }
        }
        vertices
    }

    /// The for-entry of the for cycle a for-end closes, in its column.
    #[must_use]
    pub fn for_entry(&self, bottom: NodeId) -> Option<NodeId> {
        self.cycle_boundaries
            .iter()
            .find_map(|boundary| boundary.caps.filter(|caps| caps.bottom == bottom))
            .map(|caps| caps.top)
    }

    /// The node one id addresses.
    ///
    /// # Panics
    ///
    /// Panics if the id names no projected node.
    #[must_use]
    pub fn node(&self, id: NodeId) -> &Node {
        self.nodes
            .iter()
            .find(|node| node.id == id)
            .expect("every drawn node is projected")
    }

    /// Rebuilds the connection index. Every change to `connections` has to be
    /// followed by this.
    pub fn index(&mut self) {
        self.arrivals.clear();
        self.departures.clear();
        for (position, connection) in self.connections.iter().enumerate() {
            self.arrivals
                .entry(connection.destination)
                .or_default()
                .push(position);
            self.departures
                .entry(Vertex::from(connection.source))
                .or_default()
                .push(position);
        }
    }

    fn at(&self, positions: Option<&Vec<usize>>) -> impl Iterator<Item = &Connection> {
        positions
            .into_iter()
            .flatten()
            .map(|&position| &self.connections[position])
    }

    /// The connections leaving one exit, which decide whether its hand-over may
    /// share a label with the capture at the other end.
    pub fn leaving(&self, exit: ExitId) -> impl Iterator<Item = &Connection> {
        self.at(self.departures.get(&Vertex::Node(exit.node)))
            .filter(move |connection| connection.source == Source::Exit(exit))
    }

    /// The exit one id addresses.
    ///
    /// # Panics
    ///
    /// Panics if the id names no projected exit.
    #[must_use]
    pub fn exit(&self, exit: ExitId) -> &Exit {
        self.exits
            .iter()
            .find(|owner| owner.id == exit)
            .expect("every addressed exit is projected")
    }

    pub fn incoming(&self, vertex: Vertex) -> impl Iterator<Item = &Connection> {
        self.at(self.arrivals.get(&vertex))
    }

    /// The connections leaving one vertex, from any of its exits.
    pub fn outgoing(&self, vertex: Vertex) -> impl Iterator<Item = &Connection> {
        self.at(self.departures.get(&vertex))
    }

    /// Whether one forward connection enters the node.
    #[must_use]
    pub fn single_arrival(&self, node: NodeId) -> bool {
        self.incoming(Vertex::Node(node)).count() == 1
    }

    /// A side exit may meet a visible merge or its sole iteration tail on its row.
    /// A tail with no other arrivals needs no empty row before turning upward.
    /// A tail stays a tail when a merge serves as it: other arrivals still keep
    /// it below the body.
    #[must_use]
    pub fn same_row_junction(&self, connection: &Connection) -> bool {
        let (Source::Exit(exit), Destination::Junction(junction)) =
            (connection.source, connection.destination)
        else {
            return false;
        };
        if exit.branch.is_none_or(|branch| branch == 0) {
            return false;
        }
        if self.cycles.iter().any(|cycle| cycle.tail == junction) {
            return self.incoming(connection.destination).count() == 1;
        }
        self.junctions
            .get(junction)
            .is_some_and(|junction| !junction.merges.is_empty())
    }
}

/// A vertex of the precedence graph. Junctions take part so that a route
/// through one suppresses the direct producer-to-consumer connection it
/// replaces. Structural entries and exits also use junctions instead of nodes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Vertex {
    Node(NodeId),
    Junction(usize),
}

impl Source {
    /// Whether two sources are side exits of one node, which leave it along
    /// one row.
    #[must_use]
    pub fn is_side_exit_beside(self, other: Self) -> bool {
        matches!((self, other), (Self::Exit(left), Self::Exit(right))
            if left.node == right.node
                && left.branch.is_some_and(|branch| branch > 0)
                && right.branch.is_some_and(|branch| branch > 0))
    }
}

/// Whether the routes of two connections may share a run, and split or join
/// where they touch: they leave one exit, reach one destination, or leave side
/// exits of one node, which fan out along one row.
#[must_use]
pub fn may_share_run(left: (Source, Destination), right: (Source, Destination)) -> bool {
    left.0 == right.0 || left.1 == right.1 || left.0.is_side_exit_beside(right.0)
}

impl From<Source> for Vertex {
    fn from(source: Source) -> Self {
        match source {
            Source::Exit(exit) => Self::Node(exit.node),
            Source::Junction(junction) => Self::Junction(junction),
        }
    }
}

/// A repeating loop cycle.
#[derive(Clone, Copy)]
pub struct Cycle {
    pub header: usize,
    pub entry: usize,
    pub tail: usize,
    /// The preferred contour of RFC 0002 §8, not a requirement.
    pub prefer_left: bool,
}

/// The visible interface of one expanded cycle.
#[derive(Clone)]
pub struct CycleBoundary {
    pub header: usize,
    pub end: usize,
    /// A junction when routes meet here, or the first body node otherwise.
    pub entry: Vertex,
    /// Per declared output, in declaration order, the junction or body exit
    /// that supplies it, including its branch. Empty when the cycle never
    /// completes.
    pub results: Vec<Source>,
    /// A for cycle's for-entry and for-end, which stand in for the boundary. It
    /// stays undrawn while still keeping everything else out of the body.
    pub caps: Option<Caps>,
}

#[derive(Clone, Copy)]
pub struct Caps {
    pub top: NodeId,
    pub bottom: NodeId,
    /// The junction several iteration endings meet on before entering the
    /// for-end. A merge may serve as it, and coalescing folds a sole ending
    /// into the for-end.
    pub rail: Option<usize>,
}

impl CycleBoundary {
    /// Whether `block`, such as a nested cycle's header, lies inside this cycle.
    #[must_use]
    pub fn encloses(&self, block: usize) -> bool {
        (self.header + 1..self.end).contains(&block)
    }

    /// Whether a connection from `source` to `destination` crosses this
    /// boundary through its interface: into its entry, or out of a result.
    #[must_use]
    pub fn crosses_interface(&self, source: Source, destination: Destination) -> bool {
        destination == self.entry || self.results.contains(&source)
    }
}
