//! Plain data the kaalang compiler hands its renderers: a flow as its diagram
//! reads it, the topology it projects to, its checked arrangement, and the
//! geometry both are checked with. It holds no syntax trees and no spans.
//!
//! Its API may change in any minor release.

pub use self::{
    arrangement::{Arrangement, Contour, Route, Run, RunLine, Side},
    flow::{Block, BlockKind, Flow, Input, Output, ProducerId, QuestionBranch, Stage},
    source::{Places, Position, Ribbons},
};

mod arrangement;
mod flow;
pub mod geometry;
mod source;
pub mod topology;
