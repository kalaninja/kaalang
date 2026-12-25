//! The transition node mirrors a stage's case-shaped entry vertically.

use std::fmt::Write;

use kaalang_model::topology::NodeKind;

use super::{Node, Pen, TextAnchor, polygon, write_label, write_shape};
use crate::{Look, flow::layout::CASE_TIP_HEIGHT};

const MARKER_WIDTH_DIVISOR: i32 = 4;

pub(super) fn write_transition(svg: &mut String, pen: &Pen, node: &Node) {
    let half_width = node.width / 2;
    let half_height = node.height / 2;
    let body_top = -half_height + CASE_TIP_HEIGHT;
    let shape = polygon(&[
        (0, -half_height),
        (half_width, body_top),
        (half_width, half_height),
        (-half_width, half_height),
        (-half_width, body_top),
    ]);
    write_shape(svg, pen, &shape, &[]);
    write_label(svg, node, CASE_TIP_HEIGHT / 2, 0, TextAnchor::Middle);
}

pub(super) fn write_marker(svg: &mut String, look: Look, node: &Node, kind: NodeKind) {
    let half_width = node.width / MARKER_WIDTH_DIVISOR;
    // The apex the reader sees is the outline's.
    let tip = node.height / 2 + look.overhang();
    let base = tip - CASE_TIP_HEIGHT / 2;
    match kind {
        NodeKind::StageEntry => emit!(
            svg,
            "      <polygon class=\"stage-marker\" points=\"0,{tip} -{half_width},{base} {half_width},{base}\"/>"
        ),
        NodeKind::StageTransition => emit!(
            svg,
            "      <polygon class=\"stage-marker\" points=\"0,-{tip} -{half_width},-{base} {half_width},-{base}\"/>"
        ),
        _ => unreachable!("only stage entries and transitions carry markers"),
    }
}
