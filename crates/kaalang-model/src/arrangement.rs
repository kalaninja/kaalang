//! A checked arrangement of one topology: rows, columns and corridors.

use std::collections::BTreeMap;

use crate::{
    geometry::Point,
    topology::{ExitId, Vertex},
};

/// A checked arrangement of one topology. Ranks and columns are abstract
/// integers: a presentation assigns dimensions and spacing to them, and may not
/// reorder or re-route anything recorded here.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Arrangement {
    /// Abstract row of every vertex.
    pub rank: BTreeMap<Vertex, usize>,
    /// One past the deepest rank in use.
    pub ranks: usize,
    /// Abstract column of every vertex.
    pub column: BTreeMap<Vertex, i32>,
    /// The default branch column each exit owns, as an offset from its node's
    /// column. A select distributor may also leave by a destination case's column.
    pub exit_offset: BTreeMap<ExitId, i32>,
    /// Per connection, in `Topology::connections` order, its corridor.
    pub routes: Vec<Route>,
    /// Per rank gap, how many lanes its sideways runs occupy.
    pub gap_lanes: Vec<usize>,
    /// Per cycle, in `Topology::cycles` order, the contour of its iteration back edge.
    pub contours: Vec<Contour>,
    /// Optional sideways runs of a back edge's climb, indexed by cycle. Stored in
    /// downward order from entry to tail; a renderer reverses it. An absent
    /// route is the straight climb recorded by `Contour`.
    pub back_routes: BTreeMap<usize, Route>,
}

impl Arrangement {
    /// The default branch column the exit owns.
    #[must_use]
    pub fn exit_column(&self, exit: ExitId) -> i32 {
        self.column[&Vertex::Node(exit.node)] + self.exit_offset[&exit]
    }

    /// Every corridor: each connection's route, then each recorded back edge's.
    pub fn all_routes(&self) -> impl Iterator<Item = &Route> {
        self.routes.iter().chain(self.back_routes.values())
    }

    pub fn all_routes_mut(&mut self) -> impl Iterator<Item = &mut Route> {
        self.routes.iter_mut().chain(self.back_routes.values_mut())
    }
}

/// One connection's corridor: it leaves its exit in `departure`, reaches its
/// destination in `arrival`, and each sideways run records its horizontal line
/// and the columns it joins.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Route {
    pub departure: i32,
    pub arrival: i32,
    /// Sideways runs in drawing order, each on its recorded rank or gap lane.
    pub runs: Vec<Run>,
}

impl Route {
    /// The corridor's corners from `start` through its last run, placing its
    /// columns by `x` and its run lines by `y`. The caller finishes it at its
    /// destination; a back edge, recorded from its entry, draws it reversed.
    #[must_use]
    pub fn corners(
        &self,
        start: Point,
        x: impl Fn(i32) -> i32,
        y: impl Fn(RunLine) -> i32,
    ) -> Vec<Point> {
        let mut points = Vec::with_capacity(self.runs.len() * 2 + 4);
        points.push(start);
        points.push(Point {
            x: x(self.departure),
            y: start.y,
        });
        for run in &self.runs {
            let y = y(run.line);
            points.push(Point { x: x(run.enter), y });
            points.push(Point { x: x(run.exit), y });
        }
        points
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RunLine {
    /// The centre of a vertex row, including a visible merge's arrival rail.
    Rank(usize),
    /// A routing lane in the gap below a rank.
    Lane { gap: usize, lane: usize },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Run {
    pub line: RunLine,
    pub enter: i32,
    pub exit: i32,
}

/// The side, column boundary and lane of a straight back edge's climb, or the
/// entry end of a climb with recorded runs. The boundary may stand beyond the
/// body's outermost column. A presentation puts lane 0 outside that column's
/// boxes and each later lane one step further out.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Contour {
    pub side: Side,
    pub column: i32,
    pub lane: usize,
}

/// The side of its body an iteration back edge climbs.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Side {
    Left,
    Right,
}
