use super::{Node, Pen, TextAnchor, polygon, sides, write_label, write_shape};
use crate::flow::layout::QUESTION_POINT;

pub(super) fn name(label: &str) -> String {
    format!("Question: {label}")
}

/// Its points are its telling part.
pub(super) fn write(svg: &mut String, pen: &Pen, node: &Node) {
    let half_width = node.width / 2;
    let half_height = node.height / 2;
    let inner = half_width - QUESTION_POINT;
    let shape = polygon(&[
        (-inner, -half_height),
        (inner, -half_height),
        (half_width, 0),
        (inner, half_height),
        (-inner, half_height),
        (-half_width, 0),
    ]);
    write_shape(svg, pen, &shape, &sides(node, inner));
    write_label(svg, node, 0, 0, TextAnchor::Middle);
}
