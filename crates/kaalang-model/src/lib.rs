//! Plain data the kaalang compiler hands its renderers: the topology a flow
//! projects to, its checked arrangement, and the geometry both are checked
//! with. It holds no syntax trees and no spans.
//!
//! Its API may change in any minor release.

pub use self::{
    arrangement::{Arrangement, Contour, Route, Run, RunLine, Side},
    flow::ProducerId,
};

mod arrangement;
mod flow;
pub mod geometry;
pub mod topology;
