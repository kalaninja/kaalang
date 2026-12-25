//! The stylesheet of a flow diagram: each class's typography, the same in every
//! style, and its colors and lines, the look's own.

use std::fmt::Write;

use super::markup;
use crate::{
    Look,
    flow::layout::{CONNECTION_LABEL_FONT, CONNECTION_LABEL_HALO, CYCLE_CAPTION_FONT, Scene},
    markup::{
        FONT_WEIGHT_BOLD, FONT_WEIGHT_MEDIUM, FONT_WEIGHT_REGULAR, FONT_WEIGHT_SEMIBOLD, MONOSPACE,
        base_styles, markdown_styles, shadow,
    },
    style::Paint,
    text::LABEL_FONT,
};

const LOOP_MARKER_FONT: i32 = 20;
const CYCLE_CAPTION_HALO: i32 = 4;

pub(super) fn styles(scene: &Scene, look: Look) -> String {
    let (style, palette) = (look.style, look.palette());
    let mut styles = base_styles(look);
    let wire_width = style.wire_width;
    let line = format!(
        "fill: none; stroke: {}; stroke-width: {wire_width}; stroke-linecap: {}",
        palette.wire, style.wire_cap
    );
    let caption_halo = if palette.caption_tab.is_some() {
        "none"
    } else {
        look.region(0).unwrap_or(palette.canvas)
    };
    emit!(
        styles,
        "      .connection {{ {line}; stroke-linejoin: round; }}
      .main-route {{ stroke: currentColor; stroke-width: {main_width}; }}
      .back-edge {{ stroke: {back_edge}; }}
      .connection-label {{ fill: {muted}; font-size: {CONNECTION_LABEL_FONT}px; font-weight: {FONT_WEIGHT_REGULAR}; paint-order: stroke; stroke: {canvas}; stroke-width: {CONNECTION_LABEL_HALO}px; stroke-linejoin: round; text-anchor: start; }}
      .branch-label {{ fill: currentColor; font-weight: {FONT_WEIGHT_SEMIBOLD}; }}
      .parameter-link {{ {line};{parameter_dash} }}
      .node-shape {{ stroke-width: {outline_width}; stroke-linejoin: {join};{shadow} }}
      .node-accent {{ stroke-width: {outline_width}; stroke-linejoin: {join}; }}
      .merge .node-shape {{ fill: {merge}; stroke: {canvas}; stroke-width: {merge_ring}; filter: none; }}
      .stage-marker {{ fill: {stage_marker}; }}
      .loop-marker {{ fill: {loop_marker}; font-size: {LOOP_MARKER_FONT}px; font-weight: {FONT_WEIGHT_BOLD}; text-anchor: middle; }}
      .label {{ fill: currentColor; font-size: {LABEL_FONT}px; text-anchor: middle; }}
      .start .label, .end .label {{ fill: {terminal_text}; }}
      .start .md-badge {{ fill: {terminal_muted}; }}
      .start .label, .question .label, .select .label, .case .label, .stage-entry .label, .stage-transition .label, .end .label {{ font-weight: {FONT_WEIGHT_SEMIBOLD}; }}
      .action .label, .call .label, .cycle .label, .for-entry .label, .for-end .label {{ font-weight: {FONT_WEIGHT_MEDIUM}; text-anchor: start; }}
      .parameter-panel .label {{ font-weight: {FONT_WEIGHT_REGULAR}; text-anchor: start; }}
      .code {{ font-family: {MONOSPACE}; }}
      .cycle-boundary {{ fill: {region}; stroke: {boundary}; stroke-width: {boundary_width};{boundary_dash} }}
      .caption-tab {{ fill: {caption_tab}; }}
      .cycle-caption {{ fill: {caption}; font-size: {CYCLE_CAPTION_FONT}px; font-weight: {FONT_WEIGHT_SEMIBOLD}; paint-order: stroke; stroke: {caption_halo}; stroke-width: {CYCLE_CAPTION_HALO}px; }}",
        main_width = style.main_width.unwrap_or(wire_width),
        back_edge = palette.back_edge,
        muted = palette.muted,
        canvas = palette.canvas,
        parameter_dash = dash(style.parameter_dash),
        outline_width = style.outline_width,
        join = if style.accents { "round" } else { "miter" },
        shadow = shadow(look, 5, 10),
        merge = palette.dot,
        merge_ring = style.merge_ring,
        stage_marker = palette.choice.accent,
        loop_marker = palette.loop_marker,
        terminal_text = palette.terminal_text,
        terminal_muted = palette.terminal_muted,
        region = look.region(0).unwrap_or("none"),
        boundary = palette.boundary,
        boundary_width = style.boundary_width,
        boundary_dash = dash(style.boundary_dash),
        caption_tab = palette.caption_tab.unwrap_or("none"),
        caption = palette.caption,
    );
    write_paints(&mut styles, look);
    let markdown = markdown_styles(
        look,
        scene
            .nodes
            .iter()
            .flat_map(|node| markup(&node.lines))
            .chain(scene.labels.iter().flat_map(|label| markup(&label.lines)))
            .chain(
                scene
                    .cycle_regions
                    .iter()
                    .flat_map(|region| &region.caption),
            ),
    );
    if !markdown.is_empty() {
        // Before the Markdown colors, so that an authored color still wins.
        emit!(
            styles,
            "      .cycle-caption .md-math {{ color: {}; }}",
            palette.caption
        );
        styles.push_str(&markdown);
    }
    styles
}

/// The colors of every node kind's shape and of its telling part.
fn write_paints(styles: &mut String, look: Look) {
    let (style, palette) = (look.style, look.palette());
    // Each color's nodes, and those among them with a telling part.
    for (nodes, telling, paint) in [
        (&["start", "end"][..], &[][..], palette.terminal),
        (&["parameter-panel"], &[], palette.parameters),
        (&["action", "call"], &["call"], palette.action),
        (&["question"], &["question"], palette.question),
        (
            &["select", "case", "stage-entry", "stage-transition"],
            &["select", "case"],
            palette.choice,
        ),
        (
            &["cycle", "for-entry", "for-end"],
            &["for-entry", "for-end"],
            palette.cycle,
        ),
    ] {
        let Paint { fill, line, accent } = paint;
        write_paint(styles, nodes, "node-shape", fill, line);
        if style.accents && !telling.is_empty() {
            write_paint(styles, telling, "node-accent", accent, accent);
        }
    }
    if !style.accents {
        emit!(
            styles,
            "      .call-bars {{ fill: none; stroke: {}; stroke-width: {}; }}",
            palette.action.accent,
            style.wire_width
        );
    }
}

/// Paints every `shape` of `nodes`, both classes.
fn write_paint(styles: &mut String, nodes: &[&str], shape: &str, fill: &str, line: &str) {
    let shapes: Vec<_> = nodes
        .iter()
        .map(|node| format!(".{node} .{shape}"))
        .collect();
    emit!(
        styles,
        "      {} {{ fill: {fill}; stroke: {line}; }}",
        shapes.join(", ")
    );
}

fn dash(pattern: Option<&str>) -> String {
    pattern.map_or_else(String::new, |dash| format!(" stroke-dasharray: {dash};"))
}
