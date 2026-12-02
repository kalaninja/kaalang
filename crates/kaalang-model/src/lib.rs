//! Plain data the kaalang compiler hands its renderers: a flow as its diagram
//! reads it, the topology it projects to, its checked arrangement, and the
//! geometry both are checked with; where its parts stand in its source; and a
//! type as its card reads it. It holds no syntax trees and no spans.
//!
//! Its API may change in any minor release.

use self::topology::Topology;
pub use self::{
    arrangement::{Arrangement, Contour, Route, Run, RunLine, Side},
    flow::{Block, BlockKind, Flow, Input, Output, ProducerId, QuestionBranch, Stage},
    source::{
        Field, NamedPath, Places, Position, Ribbons, SourceField, SourceFlow, SourceRelationship,
        SourceType, TypeForm, Variant, Visibility,
    },
};

mod arrangement;
mod flow;
pub mod geometry;
mod source;
pub mod topology;

/// A flow's diagram, decided: the flow as the diagram reads it, the topology it
/// projects to and its verified arrangement, and the same for each stage.
pub struct SemanticModel {
    pub flow: Flow,
    pub topology: Topology,
    /// Verified arrangement for the renderer to realize.
    pub arrangement: Arrangement,
    /// Locally checked stage diagrams, in declaration order.
    pub stages: Vec<SemanticModel>,
}
