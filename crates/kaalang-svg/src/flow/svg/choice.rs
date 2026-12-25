//! Serializes a choice's Select node and its derived Case nodes.

use super::{ACCENT_REACH, Node, Pen, TextAnchor, polygon, rows, write_label, write_shape};
use crate::flow::layout::{CASE_TIP_HEIGHT, SELECT_SKEW};

/// The width of the painted strip along each slanted side.
const SELECT_BAND: i32 = 10;

pub(super) fn select_name(label: &str) -> String {
    format!("Select: {label}")
}

pub(super) fn case_name(label: &str) -> String {
    format!("Case: {label}")
}

/// Its slanted sides are its telling part.
pub(super) fn write_select(svg: &mut String, pen: &Pen, node: &Node) {
    let half_width = node.width / 2;
    let half_height = node.height / 2;
    let inner = half_width - SELECT_SKEW;
    let shape = polygon(&[
        (-inner, -half_height),
        (half_width, -half_height),
        (inner, half_height),
        (-half_width, half_height),
    ]);
    // The strips run on past the shape at the slant of its sides.
    let lean = f64::from(SELECT_SKEW * ACCENT_REACH) / f64::from(node.height);
    let band = pen.look.band(SELECT_BAND);
    let top = f64::from(-inner + band) + lean;
    let bottom = f64::from(-half_width + band) - lean;
    let (far, tall) = (
        f64::from(half_width + ACCENT_REACH),
        f64::from(half_height + ACCENT_REACH),
    );
    let left = [(-far, -tall), (top, -tall), (bottom, tall), (-far, tall)];
    let right = left.map(|(x, y)| (-x, -y));
    write_shape(svg, pen, &shape, &[left, right]);
    write_label(svg, node, 0, 0, TextAnchor::Middle);
}

/// A case's tip is its telling part; a stage entry, drawn alike, leaves it to
/// the stage's marker.
pub(super) fn write_case(svg: &mut String, pen: &Pen, node: &Node, tip: bool) {
    let half_width = node.width / 2;
    let half_height = node.height / 2;
    let body_bottom = half_height - CASE_TIP_HEIGHT;
    let shape = polygon(&[
        (-half_width, -half_height),
        (half_width, -half_height),
        (half_width, body_bottom),
        (0, half_height),
        (-half_width, body_bottom),
    ]);
    let accent = rows(node, body_bottom, half_height + ACCENT_REACH);
    write_shape(svg, pen, &shape, if tip { &accent } else { &[] });
    write_label(svg, node, -CASE_TIP_HEIGHT / 2, 0, TextAnchor::Middle);
}
