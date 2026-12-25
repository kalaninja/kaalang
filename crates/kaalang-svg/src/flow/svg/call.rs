use std::fmt::Write;

use super::{Node, Pen, TextAnchor, block, sides, write_label, write_shape};
use crate::flow::layout::{CALL_BAR_INSET, NODE_LABEL_PADDING_X};

pub(super) fn name(label: &str) -> String {
    format!("Call: {label}")
}

/// The bars at both sides are what separates a call from an action.
pub(super) fn write(svg: &mut String, pen: &Pen, node: &Node) {
    let half_width = node.width / 2;
    let half_height = node.height / 2;
    let style = pen.look.style;
    let bar = half_width - pen.look.band(CALL_BAR_INSET);
    write_shape(
        svg,
        pen,
        &block(node, style.block_corner),
        &sides(node, bar),
    );
    if !style.accents {
        emit!(
            svg,
            "      <path class=\"call-bars\" d=\"M -{bar} -{half_height} V {half_height} M {bar} -{half_height} V {half_height}\"/>"
        );
    }
    let label = CALL_BAR_INSET + NODE_LABEL_PADDING_X - half_width;
    write_label(svg, node, 0, label, TextAnchor::Start);
}
