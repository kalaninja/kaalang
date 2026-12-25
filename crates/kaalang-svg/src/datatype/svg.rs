use std::fmt::Write;

use super::layout::{CardShape, NAME_FONT, Route, Text, TextBlock, TypeScene};
use crate::{
    Look,
    markup::{
        DOT_RADIUS, FONT_WEIGHT_BOLD, FONT_WEIGHT_REGULAR, FONT_WEIGHT_SEMIBOLD, MONOSPACE,
        TextAnchor, arrow_marker, arrow_path, base_styles, corners_path, markdown_colors,
        markdown_styles, needs_composed_lines, shadow, write_canvas, write_composed_lines,
        write_lines, write_svg_open, write_title,
    },
    text::{LABEL_FONT, SECONDARY_FONT, block_metrics},
};

/// The side of the square where a bus leaves its card.
const PORT: i32 = 8;
/// The most a relationship's corner is rounded, since its lines run closer
/// together than a flow's.
pub(super) const BEND: f64 = 7.0;

pub(super) fn serialize(scene: &TypeScene, look: Look) -> String {
    let mut svg = String::new();
    let focus = &scene.cards[scene.focus];
    write_svg_open(
        &mut svg,
        (scene.width, scene.height),
        "kaalang-",
        &format!("kaalang type diagram for {}", focus.name),
        &describe(scene),
    );
    emit!(
        svg,
        "  <defs>\n    <style>\n{}    </style>\n    {}\n  </defs>",
        styles(scene, look),
        arrow_marker("relationship-arrow", look, look.palette().wire)
    );
    write_canvas(&mut svg, look);
    svg.push_str("  <g class=\"cards\">\n");
    for card in &scene.cards {
        write_card(&mut svg, card, look);
    }
    svg.push_str("  </g>\n  <g class=\"relationships\">\n");
    for route in &scene.routes {
        write_route(&mut svg, scene, route, look);
    }
    // Over the routes, so that each bus passes through its port.
    for port in &scene.ports {
        emit!(
            svg,
            "    <rect class=\"port\" x=\"{}\" y=\"{}\" width=\"{PORT}\" height=\"{PORT}\"/>",
            port.x - PORT / 2,
            port.y - PORT / 2
        );
    }
    svg.push_str("  </g>\n</svg>\n");
    svg
}

fn styles(scene: &TypeScene, look: Look) -> String {
    let (style, palette) = (look.style, look.palette());
    let mut styles = base_styles(look);
    let wire_width = style.wire_width;
    emit!(
        styles,
        "      .card-shape {{ fill: {card};{shadow} }}
      .card-groove {{ fill: {groove}; }}
      .card-header {{ fill: {header}; }}
      .card-outline {{ fill: none; stroke: {card_line}; stroke-width: {card_width}; }}
      .focus .card-outline {{ stroke: {focus_line}; stroke-width: {focus_width}; }}
      .card-rules {{ fill: none; stroke: {rule}; stroke-width: 1; }}
      .type-name, .description, .field-type, .variant-name {{ fill: currentColor; }}
      .type-kind, .field-name, .target {{ fill: {muted}; font-size: {SECONDARY_FONT}px; }}
      .type-name {{ font-size: {NAME_FONT}px; font-weight: {FONT_WEIGHT_BOLD}; }}
      .description, .variant-name {{ font-size: {LABEL_FONT}px; }}
      .field-type {{ font-size: {SECONDARY_FONT}px; }}
      .field-name, .field-type, .variant-name {{ font-family: {MONOSPACE}; font-weight: {FONT_WEIGHT_SEMIBOLD}; }}
      .target .md-code {{ font-family: {MONOSPACE}; font-weight: {FONT_WEIGHT_REGULAR}; }}
      .relationship {{ fill: none; stroke: {wire}; stroke-width: {wire_width}; stroke-linejoin: round; }}
      .relationship-source {{ fill: {source}; }}
      .port {{ fill: {card}; stroke: {wire}; stroke-width: {wire_width}; }}",
        card = palette.card,
        shadow = shadow(look, 6, 14),
        groove = palette.groove,
        header = palette.card_header.unwrap_or("none"),
        card_line = palette.card_line,
        card_width = style.card_width,
        focus_line = palette.focus_line,
        focus_width = style.focus_width,
        rule = palette.card_rule,
        muted = palette.muted,
        wire = palette.wire,
        source = palette.dot,
    );
    let markdown = markdown_styles(
        look,
        scene
            .cards
            .iter()
            .flat_map(|card| &card.texts)
            .filter(|block| block.text == Text::Description)
            .flat_map(|block| &block.lines),
    );
    styles.push_str(&markdown);
    if let Some(header) = &palette.focus_header {
        emit!(
            styles,
            "      .focus .card-header {{ fill: {}; }}
      .focus .type-name, .focus .summary {{ fill: {text}; color: {text}; }}
      .focus .type-kind, .focus .type-name .md-badge {{ fill: {}; }}",
            header.fill,
            header.muted,
            text = header.text
        );
        if !markdown.is_empty() {
            styles.push_str(&markdown_colors(".focus .summary ", look.header_markdown()));
        }
    }
    styles
}

fn write_card(svg: &mut String, card: &CardShape, look: Look) {
    let (class, header) = if card.focus {
        let header = look.palette().focus_header.as_ref();
        ("card focus", header.map(|header| header.fill))
    } else {
        ("card", look.palette().card_header)
    };
    emit!(svg, "    <g class=\"{class}\">");
    write_title(svg, &card.name);
    let corner = look.style.card_corner;
    let bounds = format!(
        "x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\" rx=\"{corner}\"",
        card.x, card.y, card.width, card.height
    );
    emit!(svg, "      <rect class=\"card-shape\" {bounds}/>");
    let bottom = card.y + card.height;
    // What fills the card to its bottom edge shares its corners.
    let below = |edge: i32| if edge == bottom { corner } else { 0 };
    if header.is_some() {
        let around = (card.x, card.y, card.x + card.width, card.header_bottom);
        let below = below(card.header_bottom);
        emit!(
            svg,
            "      <path class=\"card-header\" d=\"{}\"/>",
            corners_path(around, [corner, corner, below, below])
        );
    }
    for &groove in &card.grooves {
        let below = below(groove.3);
        emit!(
            svg,
            "      <path class=\"card-groove\" d=\"{}\"/>",
            corners_path(groove, [0, 0, below, below])
        );
    }
    if !card.rules.is_empty() {
        let rules: Vec<String> = card
            .rules
            .iter()
            .map(|[from, to]| format!("M {} {} L {} {}", from.x, from.y, to.x, to.y))
            .collect();
        emit!(
            svg,
            "      <path class=\"card-rules\" d=\"{}\"/>",
            rules.join(" ")
        );
    }
    // Over the rules, so that none lightens the outline where it meets it.
    emit!(svg, "      <rect class=\"card-outline\" {bounds}/>");
    for block in &card.texts {
        write_text(svg, block, card);
    }
    svg.push_str("    </g>\n");
}

fn write_text(svg: &mut String, block: &TextBlock, card: &CardShape) {
    let (font, line_height) = (block.text.font(), block.text.line_height());
    let first_y = block.top + block_metrics(&block.lines, font, line_height).baselines[0];
    let class = match block.text {
        Text::Name => "type-name",
        Text::Kind => "type-kind",
        // The card's own, on its header.
        Text::Description if block.top < card.header_bottom => "description summary",
        Text::Description => "description",
        Text::Field => "field-name",
        Text::Type => "field-type",
        Text::Variant => "variant-name",
        Text::Target => "target",
    };
    let end = block.text.right_aligned();
    if needs_composed_lines(&block.lines) {
        write_composed_lines(
            svg,
            "      ",
            class,
            None,
            &block.lines,
            block.x,
            first_y,
            font,
            line_height,
            if end {
                TextAnchor::End
            } else {
                TextAnchor::Start
            },
        );
        return;
    }
    let anchor = if end { " text-anchor=\"end\"" } else { "" };
    emit_inline!(
        svg,
        "      <text class=\"{class}\"{anchor} y=\"{first_y}\" xml:space=\"preserve\">"
    );
    write_lines(svg, &block.lines, block.x, font, line_height);
}

fn write_route(svg: &mut String, scene: &TypeScene, route: &Route, look: Look) {
    let source = &scene.cards[route.card];
    let focus = &scene.cards[scene.focus];
    svg.push_str("    <g class=\"relationship-route\">\n");
    write_title(svg, &format!("{} → {}", source.name, focus.name));
    emit!(
        svg,
        "      <path class=\"relationship\" d=\"{}\" marker-end=\"url(#relationship-arrow)\"/>",
        arrow_path(
            &route.points,
            look,
            look.style.bend.min(BEND),
            look.style.focus_width
        )
    );
    let start = route.points[0];
    emit!(
        svg,
        "      <circle class=\"relationship-source\" cx=\"{}\" cy=\"{}\" r=\"{DOT_RADIUS}\"/>",
        start.x,
        start.y
    );
    svg.push_str("    </g>\n");
}

/// Names the focus, then each incoming type with the number of its lines.
fn describe(scene: &TypeScene) -> String {
    let focus = scene.focus;
    let lines = |card: usize| {
        scene
            .routes
            .iter()
            .filter(|route| route.card == card)
            .count()
    };
    let mut described = format!("Type {}", scene.cards[focus].name);
    let incoming: Vec<String> = scene.cards[..focus]
        .iter()
        .enumerate()
        .map(|(index, card)| match lines(index) {
            0 | 1 => card.name.clone(),
            count => format!("{} ({count} relationships)", card.name),
        })
        .collect();
    if !incoming.is_empty() {
        described.push_str(" with incoming types ");
        described.push_str(&incoming.join(", "));
    }
    match lines(focus) {
        0 => {}
        1 => described.push_str("; it refers to itself once"),
        count => write!(described, "; it refers to itself {count} times")
            .expect("writing to a String cannot fail"),
    }
    described.push('.');
    described
}
