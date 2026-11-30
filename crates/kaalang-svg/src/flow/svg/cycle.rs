//! Serializes a collapsed cycle node, an expanded loop cycle's boundary, and a
//! for cycle's caps.

use std::fmt::Write;

use super::{
    Node, TextAnchor, needs_composed_lines, write_composed_lines, write_label, write_lines,
    write_start_label, write_title,
};
use crate::flow::layout::{
    CAP_CHAMFER, CYCLE_CAPTION_BASELINE, CYCLE_CAPTION_FONT, CYCLE_CAPTION_LINE_HEIGHT,
    CYCLE_CAPTION_PADDING_X, CycleRegion, MARKER_INSET_X, MARKER_SPACE, NODE_LABEL_PADDING_X,
};

const NODE_CORNER_RADIUS: i32 = 8;
const BOUNDARY_CORNER_RADIUS: i32 = 12;
const MARKER_BASELINE: i32 = 7;

pub(super) fn write_node(svg: &mut String, node: &Node) {
    let half_width = node.width / 2;
    let half_height = node.height / 2;
    emit!(
        svg,
        "      <rect class=\"node-shape\" x=\"-{half_width}\" y=\"-{half_height}\" width=\"{}\" height=\"{}\" rx=\"{NODE_CORNER_RADIUS}\"/>",
        node.width,
        node.height
    );
    write_marked_label(svg, node);
}

/// The loop marker at the start of `node`, and its label after it.
fn write_marked_label(svg: &mut String, node: &Node) {
    let left = -node.width / 2;
    emit!(
        svg,
        "      <text class=\"loop-marker\" x=\"{}\" y=\"{MARKER_BASELINE}\" aria-hidden=\"true\">↻</text>",
        left + MARKER_INSET_X
    );
    let x = left + NODE_LABEL_PADDING_X + MARKER_SPACE;
    write_label(svg, node, 0, x, TextAnchor::Start);
}

pub(super) fn write(svg: &mut String, region: &CycleRegion) {
    let width = region.right - region.left;
    let height = region.bottom - region.top;
    emit!(svg, "    <g>");
    write_title(svg, &region.description);
    emit!(
        svg,
        "    <rect class=\"cycle-boundary\" x=\"{}\" y=\"{}\" width=\"{width}\" height=\"{height}\" rx=\"{BOUNDARY_CORNER_RADIUS}\"/>",
        region.left,
        region.top
    );
    if !region.caption.is_empty() {
        let x = region.right - CYCLE_CAPTION_PADDING_X;
        if needs_composed_lines(&region.caption) {
            let metrics = crate::text::block_metrics(
                &region.caption,
                CYCLE_CAPTION_FONT,
                CYCLE_CAPTION_LINE_HEIGHT,
            );
            write_composed_lines(
                svg,
                "    ",
                "cycle-caption",
                None,
                &region.caption,
                x,
                region.top + CYCLE_CAPTION_BASELINE.max(metrics.baselines[0]),
                CYCLE_CAPTION_FONT,
                CYCLE_CAPTION_LINE_HEIGHT,
                TextAnchor::End,
            );
            emit!(svg, "    </g>");
            return;
        }
        emit_inline!(
            svg,
            "    <text class=\"cycle-caption\" x=\"{x}\" y=\"{}\" text-anchor=\"end\" xml:space=\"preserve\">",
            region.top + CYCLE_CAPTION_BASELINE
        );
        write_lines(
            svg,
            &region.caption,
            x,
            CYCLE_CAPTION_FONT,
            CYCLE_CAPTION_LINE_HEIGHT,
        );
    }
    emit!(svg, "    </g>");
}

/// A for-entry cuts its two upper corners at 45° and a for-end its two lower
/// ones. Both hold the cycle's description, wrapped alike, so each for-end
/// names the for-entry it closes; the for-entry puts a loop marker before it.
pub(super) fn write_cap(svg: &mut String, node: &Node, entry: bool) {
    let (half_width, half_height) = (node.width / 2, node.height / 2);
    let inner = half_width - CAP_CHAMFER;
    let (top, bottom, shoulder) = if entry {
        (inner, half_width, CAP_CHAMFER - half_height)
    } else {
        (half_width, inner, half_height - CAP_CHAMFER)
    };
    emit!(
        svg,
        "      <polygon class=\"node-shape\" points=\"-{top},-{half_height} {top},-{half_height} {half_width},{shoulder} {bottom},{half_height} -{bottom},{half_height} -{half_width},{shoulder}\"/>"
    );
    if entry {
        write_marked_label(svg, node);
    } else {
        write_start_label(svg, node);
    }
}
