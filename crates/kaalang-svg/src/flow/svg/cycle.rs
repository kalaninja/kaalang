//! Serializes a collapsed cycle node, an expanded loop cycle's boundary, and a
//! for cycle's caps.

use std::fmt::Write;

use super::{
    ACCENT_REACH, Node, Pen, TextAnchor, block, needs_composed_lines, polygon, rows,
    write_composed_lines, write_label, write_lines, write_shape, write_start_label, write_title,
};
use crate::{
    Look,
    flow::layout::{
        CAP_CHAMFER, CYCLE_CAPTION_BASELINE, CYCLE_CAPTION_FONT, CYCLE_CAPTION_LINE_HEIGHT,
        CYCLE_CAPTION_PADDING_X, CYCLE_CAPTION_ROOM, CycleRegion, MARKER_INSET_X, MARKER_SPACE,
        NODE_LABEL_PADDING_X,
    },
    markup::corners_path,
    text::{block_metrics, text_width},
};

const NODE_CORNER_RADIUS: i32 = 8;
const MARKER_BASELINE: i32 = 7;
/// The height of the painted band along the cut edge of a cap.
const CAP_BAND: i32 = 7;
const TAB_PADDING_Y: i32 = 5;
const TAB_CORNER_RADIUS: i32 = 10;

pub(super) fn write_node(svg: &mut String, pen: &Pen, node: &Node) {
    write_shape(svg, pen, &block(node, NODE_CORNER_RADIUS), &[]);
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

/// Draws an expanded cycle's boundary, which `outer` others hold.
pub(super) fn write(svg: &mut String, look: Look, region: &CycleRegion, outer: usize) {
    let corner = look.style.boundary_corner;
    let fill = match look.region(outer) {
        // The stylesheet fills an outermost one.
        Some(fill) if outer > 0 => format!(" style=\"fill: {fill}\""),
        _ => String::new(),
    };
    emit!(svg, "    <g>");
    write_title(svg, &region.description);
    emit!(
        svg,
        "    <rect class=\"cycle-boundary\"{fill} x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\" rx=\"{corner}\"/>",
        region.left,
        region.top,
        region.right - region.left,
        region.bottom - region.top
    );
    if !region.caption.is_empty() {
        write_caption(svg, look, region, outer);
    }
    emit!(svg, "    </g>");
}

fn write_caption(svg: &mut String, look: Look, region: &CycleRegion, outer: usize) {
    let x = region.right - CYCLE_CAPTION_PADDING_X;
    let metrics = block_metrics(
        &region.caption,
        CYCLE_CAPTION_FONT,
        CYCLE_CAPTION_LINE_HEIGHT,
    );
    let mut halo = None;
    let y = if look.palette().caption_tab.is_some() {
        let room = CYCLE_CAPTION_ROOM - look.overhang() - metrics.height;
        let padding = TAB_PADDING_Y.min(room / 2).max(0);
        let width = region
            .caption
            .iter()
            .map(|line| text_width(line, CYCLE_CAPTION_FONT))
            .max()
            .unwrap_or_default();
        let corner = look.style.boundary_corner;
        let bounds = (
            (x - width - CYCLE_CAPTION_PADDING_X).max(region.left + corner),
            region.top,
            region.right,
            region.top + metrics.height + 2 * padding,
        );
        emit!(
            svg,
            "    <path class=\"caption-tab\" d=\"{}\"/>",
            corners_path(bounds, [0, corner, 0, TAB_CORNER_RADIUS])
        );
        region.top + padding + metrics.baselines[0]
    } else {
        // The stylesheet's halo is an outermost one's.
        if outer > 0 {
            halo = look.region(outer).map(|fill| format!("stroke: {fill}"));
        }
        region.top + CYCLE_CAPTION_BASELINE.max(metrics.baselines[0])
    };
    if needs_composed_lines(&region.caption) {
        write_composed_lines(
            svg,
            "    ",
            "cycle-caption",
            halo.as_deref(),
            &region.caption,
            x,
            y,
            CYCLE_CAPTION_FONT,
            CYCLE_CAPTION_LINE_HEIGHT,
            TextAnchor::End,
        );
        return;
    }
    let halo = halo.map_or_else(String::new, |halo| format!(" style=\"{halo}\""));
    emit_inline!(
        svg,
        "    <text class=\"cycle-caption\"{halo} x=\"{x}\" y=\"{y}\" text-anchor=\"end\" xml:space=\"preserve\">"
    );
    write_lines(
        svg,
        &region.caption,
        x,
        CYCLE_CAPTION_FONT,
        CYCLE_CAPTION_LINE_HEIGHT,
    );
}

/// A for-entry cuts its two upper corners at 45° and a for-end its two lower
/// ones. Both hold the cycle's description, wrapped alike, so each for-end
/// names the for-entry it closes; the for-entry puts a loop marker before it.
/// The cut edge is a cap's telling part.
pub(super) fn write_cap(svg: &mut String, pen: &Pen, node: &Node, entry: bool) {
    let (half_width, half_height) = (node.width / 2, node.height / 2);
    let inner = half_width - CAP_CHAMFER;
    let band = half_height - pen.look.band(CAP_BAND);
    let edge = half_height + ACCENT_REACH;
    let (top, bottom, shoulder, accent) = if entry {
        let accent = rows(node, -edge, -band);
        (inner, half_width, CAP_CHAMFER - half_height, accent)
    } else {
        let accent = rows(node, band, edge);
        (half_width, inner, half_height - CAP_CHAMFER, accent)
    };
    let shape = polygon(&[
        (-top, -half_height),
        (top, -half_height),
        (half_width, shoulder),
        (bottom, half_height),
        (-bottom, half_height),
        (-half_width, shoulder),
    ]);
    write_shape(svg, pen, &shape, &accent);
    if entry {
        write_marked_label(svg, node);
    } else {
        write_start_label(svg, node);
    }
}
