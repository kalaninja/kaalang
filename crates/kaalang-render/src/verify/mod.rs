use std::collections::{BTreeMap, BTreeSet};

use kaalang_arrange::ArrangementChecks;
use kaalang_model::{
    Arrangement, Flow,
    topology::{Connection, Topology, Vertex},
};

mod cycle;

/// Verifies renderer-proposed arrangements for one flow, caching the facts
/// every candidate shares.
///
/// The flow and topology must come from the same compiler analysis and
/// projection.
pub struct ArrangementVerifier<'a> {
    checks: ArrangementChecks<'a>,
    topology: &'a Topology,
    bodies: cycle::Bodies,
    body_vertices: BTreeMap<usize, BTreeSet<Vertex>>,
}

impl<'a> ArrangementVerifier<'a> {
    #[must_use]
    pub fn new(flow: &'a Flow, topology: &'a Topology) -> Self {
        let body_vertices = topology
            .cycles
            .iter()
            .map(|cycle| (cycle.header, topology.body_vertices(cycle.header)))
            .collect();
        Self {
            checks: ArrangementChecks::new(flow, topology),
            topology,
            bodies: cycle::Bodies::of(topology),
            body_vertices,
        }
    }

    /// Normalizes and verifies one renderer candidate.
    ///
    /// Taking ownership lets a caller retain its current arrangement until this
    /// returns `Ok`, so a rejected candidate cannot change the fallback.
    ///
    /// # Errors
    ///
    /// Returns the first placement, boundary or common geometry rule the
    /// candidate breaks.
    pub fn normalize(&self, arrangement: Arrangement) -> Result<Arrangement, String> {
        self.checks
            .verify_placement(&arrangement, |edge| self.bodies.completes_a_boundary(edge))?;
        self.normalize_placed(arrangement)
    }

    /// [`Self::normalize`] for a candidate [`Self::places`] has accepted.
    pub(crate) fn normalize_placed(&self, arrangement: Arrangement) -> Result<Arrangement, String> {
        self.checks.normalize_geometry(arrangement, |geometry| {
            self.bodies.verify(self.topology, geometry)
        })
    }

    /// Whether `arrangement` keeps the placement rules [`Self::normalize`]
    /// checks first. They read ranks, columns and branch offsets, never routes
    /// or lanes.
    pub(crate) fn places(&self, arrangement: &Arrangement) -> bool {
        self.checks
            .verify_placement(arrangement, |edge| self.bodies.completes_a_boundary(edge))
            .is_ok()
    }

    /// Whether this relation may rise beside a cycle whose boundary it leaves.
    pub(crate) fn may_rise_beside(&self, arrangement: &Arrangement, edge: &Connection) -> bool {
        self.bodies.may_rise_beside(arrangement, edge)
    }

    /// Vertices drawn inside the body of the cycle repeating at `header`.
    pub(crate) fn body_vertices(&self, header: usize) -> &BTreeSet<Vertex> {
        &self.body_vertices[&header]
    }
}
