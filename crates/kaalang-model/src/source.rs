//! Where the parts of a flow or a type stand in the text they were read from,
//! and what a drawing reports beside them. Ranges are bytes of the text as
//! given, a byte order mark and a shebang line included.

use std::{collections::BTreeMap, ops::Range};

#[cfg(doc)]
use crate::topology::Topology;
use crate::{ProducerId, topology::NodeId};

/// Where a construct starts: a 1-based line, and a 1-based column counted in
/// characters.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Position {
    pub line: usize,
    pub column: usize,
}

/// Where the drawn parts of one local flow stand in its source.
#[derive(Clone, Debug)]
pub struct Places {
    /// Where the start node's label stands: the flow's signature, or the header
    /// of the stage it draws.
    pub start: Position,
    /// Where each block starts, which a label of the block reports an invalid
    /// character at.
    pub labels: Vec<Position>,
    /// The source each drawn node stands for: where its block starts, at its
    /// kind attribute. Start stands for the flow's name, a stage's entry for its
    /// stage and a transition for the stage it selects, each at the stage's
    /// attribute, end for the `return`, a for cycle's caps for their cycle, a
    /// case for its `match` arm, and an expanded cycle's header for its cycle.
    /// End stands for nothing in a part without a `return`.
    pub nodes: BTreeMap<NodeId, Range<usize>>,
    /// Each call block's callee name: the last segment of its path.
    pub callees: BTreeMap<usize, Range<usize>>,
    /// Where each producer binds its wire: in the signature, or in an output
    /// pattern. A stage's entry is bound where the stage's header names it, and
    /// a wire a stage shares with preparation where preparation binds it.
    pub bindings: BTreeMap<ProducerId, Range<usize>>,
    /// Where the expansion binds each producer's wire to a block's own name for
    /// it: each capture the expansion copies from the source, a borrow binding a
    /// reference to the wire's value. A wire preparation shares with a stage
    /// counts the stage's captures too.
    pub captures: BTreeMap<ProducerId, Vec<Range<usize>>>,
    pub ribbons: Ribbons,
}

/// The ribbon of each drawn connection and junction of one local flow. A wire
/// stands as its producer; once alternative producers meet, the first of them
/// stands for the merged wire. A connection that carries different wires in
/// different executions carries them all.
#[derive(Clone, Debug)]
pub struct Ribbons {
    /// Per connection, in [`Topology::connections`] order, in source order.
    pub connections: Vec<Vec<ProducerId>>,
    /// Per back edge, in [`Topology::back_edges`] order, in source order.
    pub back_edges: Vec<Vec<ProducerId>>,
    /// Per junction, in [`Topology::junctions`] order, in source order: what
    /// reaches it and is captured there or further along.
    pub junctions: Vec<Vec<ProducerId>>,
}
