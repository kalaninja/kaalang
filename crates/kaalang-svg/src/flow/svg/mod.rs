use std::fmt::Write;

use kaalang_model::{
    geometry::contains,
    topology::{Destination, ExitId, NodeId, NodeKind, Source},
};

pub(crate) use self::staged::serialize_staged;
use crate::{
    Look,
    flow::layout::{Label, LabelKind, NODE_LABEL_PADDING_X, Node, ParameterPanel, Point, Scene},
    markup::{
        TextAnchor, arrow_marker, arrow_path, line_path, needs_composed_lines, write_canvas,
        write_composed_lines, write_lines, write_svg_open, write_title,
    },
    text::{LABEL_FONT, LINE_HEIGHT, RichText, block_metrics},
};

mod action;
mod call;
mod choice;
mod cycle;
mod question;
mod sheet;
mod stage;
mod staged;

/// How far a painted area runs past its shape, more than half of any outline.
const ACCENT_REACH: i32 = 8;

/// A quadrilateral around a shape's center.
type Area = [(f64, f64); 4];

/// What one node is drawn with.
struct Pen {
    look: Look,
    /// The id of the node's painted areas, its own in the whole SVG.
    accent: String,
}

pub(crate) fn serialize(scene: &Scene, flow_name: &str, part: Option<usize>, look: Look) -> String {
    let mut svg = String::new();
    let part_id = part.map_or_else(String::new, |part| format!("part-{part}-"));
    let back_edge_arrow_id = part.map_or_else(
        || "back-edge-arrow".to_owned(),
        |_| format!("kaalang-{part_id}back-edge-arrow"),
    );
    write_svg_open(
        &mut svg,
        (scene.width, scene.height),
        &format!("kaalang-{part_id}"),
        &format!("kaalang diagram for {flow_name}"),
        &describe(scene),
    );
    emit!(
        svg,
        "  <defs>\n    <style>\n{}    </style>\n  </defs>",
        sheet::styles(scene, look)
    );
    if part.is_none() {
        write_canvas(&mut svg, look);
    }
    svg.push_str("  <g class=\"cycle-regions\">\n");
    for region in scene.cycle_regions.iter().filter(|region| region.drawn) {
        let holders = regions_around(scene, region.bounds());
        cycle::write(&mut svg, look, region, holders - 1);
    }
    svg.push_str("  </g>\n  <g class=\"connections\">\n");
    if !scene.topology.back_edges.is_empty() {
        emit!(
            svg,
            "    <defs>{}</defs>",
            arrow_marker(&back_edge_arrow_id, look, look.palette().back_edge)
        );
    }
    write_connections(&mut svg, scene, look, &back_edge_arrow_id);
    // After the routes, so a label's halo covers the connections it crosses.
    for label in &scene.labels {
        write_connection_label(&mut svg, scene, label, look);
    }
    svg.push_str("  </g>\n  <g class=\"nodes\">\n");
    if let Some(parameters) = &scene.parameters {
        write_parameter_panel(&mut svg, scene.node(NodeId::Start), parameters);
    }
    for junction in 0..scene.topology.junctions.len() {
        if !scene.topology.junctions[junction].merges.is_empty() {
            write_merge(&mut svg, scene, junction, look);
        }
    }
    for (index, node) in scene.nodes.iter().enumerate() {
        let pen = Pen {
            look,
            accent: format!("kaalang-{part_id}accent-{index}"),
        };
        write_node(&mut svg, &pen, scene, node);
    }
    svg.push_str("  </g>\n</svg>\n");

    svg
}

/// How many drawn cycle boundaries hold `bounds`, itself among them for one.
fn regions_around(scene: &Scene, bounds: (i32, i32, i32, i32)) -> usize {
    scene
        .cycle_regions
        .iter()
        .filter(|region| region.drawn && contains(region.bounds(), bounds))
        .count()
}

/// What fills the cycle boundary around a point, or none on the canvas.
fn ground(scene: &Scene, look: Look, Point { x, y }: Point) -> Option<&'static str> {
    look.region(regions_around(scene, (x, y, x, y)).checked_sub(1)?)
}

/// The points of each of the scene's connections. A back edge that goes on from
/// one line without a merge takes over that line's end, so the turn between
/// them is its own and a style can round it.
#[allow(clippy::cast_possible_truncation)] // A bend is a few pixels.
fn lines(scene: &Scene, bend: f64) -> Vec<Vec<Point>> {
    let connections = &scene.connections;
    let mut lines: Vec<_> = connections.iter().map(|line| line.points.clone()).collect();
    let reach = (2.0 * bend) as i32;
    if reach == 0 {
        return lines;
    }
    for (index, back) in connections.iter().enumerate() {
        let Source::Junction(tail) = back.source else {
            continue;
        };
        if !scene.is_back_edge(back) || !scene.topology.junctions[tail].merges.is_empty() {
            continue;
        }
        let mut arrivals = (0..lines.len())
            .filter(|&line| connections[line].destination == Destination::Junction(tail));
        let (Some(arrival), None) = (arrivals.next(), arrivals.next()) else {
            continue;
        };
        let (&[.., before, corner], &[_, after, ..]) = (&lines[arrival][..], &lines[index][..])
        else {
            continue;
        };
        if (before.x == corner.x) == (corner.x == after.x) {
            continue;
        }
        let toward = |from: i32, to: i32| from + ((to - from) / 2).clamp(-reach, reach);
        let joint = Point {
            x: toward(corner.x, before.x),
            y: toward(corner.y, before.y),
        };
        *lines[arrival].last_mut().expect("a line has two ends") = joint;
        lines[index].insert(0, joint);
    }
    lines
}

fn write_connections(svg: &mut String, scene: &Scene, look: Look, back_edge_arrow_id: &str) {
    let bend = look.style.bend;
    let column = scene.node(NodeId::Start).x;
    let is_main = |points: &[Point]| {
        look.style.main_width.is_some() && points.iter().all(|point| point.x == column)
    };
    let (back, forward): (Vec<_>, Vec<_>) = scene
        .connections
        .iter()
        .zip(lines(scene, bend))
        .partition(|(connection, _)| scene.is_back_edge(connection));
    let (main, others): (Vec<_>, Vec<_>) =
        forward.into_iter().partition(|(_, points)| is_main(points));
    // One stroke paints shared distributors and merge rails only once.
    for (class, connections) in [("connection", others), ("connection main-route", main)] {
        if class != "connection" && connections.is_empty() {
            continue;
        }
        emit!(svg, "    <path class=\"{class}\" d=\"");
        for (_, points) in connections {
            emit!(svg, "      {}", line_path(&points, bend));
        }
        svg.push_str("    \"/>\n");
    }
    for (_, points) in back {
        let entry = points.last().expect("a line has two ends");
        let main_width = look.style.main_width.filter(|_| entry.x == column);
        let across = main_width.unwrap_or(look.style.wire_width);
        emit!(
            svg,
            "    <path class=\"connection back-edge\" d=\"\n      {}\n    \" marker-end=\"url(#{back_edge_arrow_id})\"/>",
            arrow_path(&points, look, bend, across)
        );
    }
}

fn write_connection_label(svg: &mut String, scene: &Scene, label: &Label, look: Look) {
    let Point { x, y } = label.at;
    let source = source(&label.lines);
    let lines = source.as_deref().unwrap_or(&label.lines);
    let class = match (label.kind, source.is_some()) {
        (LabelKind::Wire(_), false) => "connection-label",
        (LabelKind::Wire(_), true) => "connection-label code",
        (LabelKind::Branch, false) => "connection-label branch-label",
        (LabelKind::Branch, true) => "connection-label branch-label code",
    };
    let mut style = Vec::new();
    if matches!(label.kind, LabelKind::Branch) {
        style.push(format!("font-size: {}px", label.kind.font_size()));
    }
    // The halo takes the color of the ground the label stands on.
    if let Some(ground) = ground(scene, look, label.at) {
        style.push(format!("stroke: {ground}"));
    }
    let style = (!style.is_empty()).then(|| style.join("; "));
    if needs_composed_lines(lines) {
        write_composed_lines(
            svg,
            "    ",
            class,
            style.as_deref(),
            lines,
            x,
            y,
            label.kind.font_size(),
            label.kind.line_height(),
            TextAnchor::Start,
        );
        return;
    }
    emit_inline!(svg, "    <text class=\"{class}\"");
    if let Some(style) = style {
        emit_inline!(svg, " style=\"{style}\"");
    }
    emit_inline!(svg, " x=\"{x}\" y=\"{y}\" xml:space=\"preserve\">");
    write_lines(
        svg,
        lines,
        x,
        label.kind.font_size(),
        label.kind.line_height(),
    );
}

fn write_merge(svg: &mut String, scene: &Scene, junction: usize, look: Look) {
    let point = scene
        .junction_at(junction)
        .expect("a merge has an incident route");
    emit!(
        svg,
        "    <g class=\"node merge\" transform=\"translate({} {})\">",
        point.x,
        point.y
    );
    write_title(svg, &merge_name(scene, junction));
    let ring = ground(scene, look, point)
        .filter(|_| look.style.merge_ring > 0.0)
        .map_or_else(String::new, |ground| format!(" style=\"stroke: {ground}\""));
    emit!(
        svg,
        "      <circle class=\"node-shape\"{ring} r=\"{}\"/>",
        look.style.merge_radius
    );
    svg.push_str("    </g>\n");
}

/// Describes the diagram once: each expanded cycle with its inputs and outputs,
/// each node with the labels it and its exits own, each merge with its wires,
/// then each connection as the pair of ends it joins.
fn describe(scene: &Scene) -> String {
    let topology = &scene.topology;
    let mut nodes = topology
        .nodes
        .iter()
        .map(|node| {
            let mut described = node_name(scene, node.id);
            if node.id == NodeId::Start
                && let Some(parameters) = &scene.parameters
            {
                push_phrase(
                    &mut described,
                    " with parameters ",
                    &parameters.parameters,
                    "; ",
                );
            }
            if scene.captions.capture_label(node.id) == ["()"] {
                described.push_str(" capturing nothing");
            } else {
                // A listener hears the wires a described answer's label stands for.
                let capture = scene.captions.capture(node.id);
                push_phrase(&mut described, " capturing ", capture, ", ");
            }
            let (mut handovers, mut branches) = (Vec::new(), Vec::new());
            for exit in topology.exits.iter().filter(|exit| exit.id.node == node.id) {
                let handover = scene.captions.handover(exit.id);
                if !handover.is_empty() {
                    handovers.push(handover.join(", "));
                }
                if let Some(description) = scene.captions.branch_description(exit.id) {
                    branches.push(format!(
                        "branch {}: {}",
                        exit.id
                            .branch
                            .expect("only question branches have descriptions")
                            + 1,
                        description.as_ref()
                    ));
                }
            }
            push_phrase(&mut described, " handing over ", &handovers, " / ");
            push_phrase(&mut described, " described as ", &branches, " / ");
            described
        })
        .collect::<Vec<_>>();
    nodes.extend(
        topology
            .junctions
            .iter()
            .enumerate()
            .filter(|(_, junction)| !junction.merges.is_empty())
            .map(|(junction, _)| {
                format!(
                    "Merge: {}",
                    scene.captions.junction_wires(junction).join(", ")
                )
            }),
    );
    let nodes = nodes.join("; ");
    let connections = scene
        .connections
        .iter()
        .map(|connection| {
            format!(
                "{}{} to {}",
                if scene.is_back_edge(connection) {
                    "Repeat from "
                } else {
                    ""
                },
                source_name(scene, connection.source),
                destination_name(scene, connection.destination)
            )
        })
        .collect::<Vec<_>>()
        .join("; ");
    let cycles = scene
        .cycle_regions
        .iter()
        .map(|region| {
            format!(
                "{} with inputs {} and outputs {}",
                region.description, region.inputs, region.outputs
            )
        })
        .collect::<Vec<_>>()
        .join("; ");

    if cycles.is_empty() && connections.is_empty() {
        format!("Nodes: {nodes}.")
    } else if cycles.is_empty() {
        format!("Nodes: {nodes}. Connections: {connections}.")
    } else {
        format!("Cycles: {cycles}. Nodes: {nodes}. Connections: {connections}.")
    }
}

fn push_phrase(described: &mut String, lead: &str, items: &[String], separator: &str) {
    if items.is_empty() {
        return;
    }
    described.push_str(lead);
    described.push_str(&items.join(separator));
}

fn write_parameter_panel(svg: &mut String, start: &Node, parameters: &ParameterPanel) {
    let left = parameters.x - parameters.width / 2;
    let right = start.x + start.width / 2;
    emit!(
        svg,
        "    <path class=\"parameter-link\" d=\"M {right} {} L {left} {}\"/>",
        start.y,
        parameters.y
    );
    emit!(
        svg,
        "    <g class=\"parameter-panel\" transform=\"translate({} {})\">",
        parameters.x,
        parameters.y
    );
    emit!(
        svg,
        "      <rect class=\"node-shape\" x=\"-{}\" y=\"-{}\" width=\"{}\" height=\"{}\"/>",
        parameters.width / 2,
        parameters.height / 2,
        parameters.width,
        parameters.height
    );
    let Point { x, y: first_y } = parameters.text_offset();
    let source = source(&parameters.lines);
    let (class, lines) = match &source {
        Some(lines) => ("label code", lines.as_slice()),
        None => ("label", parameters.lines.as_slice()),
    };
    emit_inline!(
        svg,
        "      <text class=\"{class}\" x=\"{x}\" y=\"{first_y}\" xml:space=\"preserve\">"
    );
    write_lines(svg, lines, x, LABEL_FONT, LINE_HEIGHT);
    svg.push_str("    </g>\n");
}

fn source_name(scene: &Scene, source: Source) -> String {
    match source {
        // A collapsed cycle's branch exits are its declared outputs.
        Source::Exit(ExitId {
            node: node @ NodeId::Block(block),
            branch: Some(output),
        }) if scene.topology.node(node).kind == NodeKind::Cycle => format!(
            "{} output {}",
            node_name(scene, node),
            scene.captions.cycle_output(block, output)
        ),
        Source::Exit(ExitId {
            node,
            branch: Some(branch),
        }) => format!("{} branch {}", node_name(scene, node), branch + 1),
        Source::Exit(exit) => node_name(scene, exit.node),
        Source::Junction(junction) => merge_name(scene, junction),
    }
}

fn destination_name(scene: &Scene, destination: Destination) -> String {
    match destination {
        Destination::Node(node) => node_name(scene, node),
        Destination::Junction(junction) => merge_name(scene, junction),
    }
}

fn merge_name(scene: &Scene, junction: usize) -> String {
    let wires = scene.captions.junction_wires(junction);
    if let Some(cycle) = scene
        .topology
        .cycles
        .iter()
        .find(|cycle| cycle.tail == junction || cycle.entry == junction)
    {
        let owner = if scene
            .topology
            .nodes
            .iter()
            .any(|node| node.id == NodeId::Block(cycle.header))
        {
            node_name(scene, NodeId::Block(cycle.header))
        } else {
            "the cycle".to_owned()
        };
        return if cycle.tail != junction {
            format!("the entry of {owner}")
        } else if wires.is_empty() {
            format!("the iteration tail of {owner}")
        } else {
            // A merge that feeds only the continue is drawn as the tail.
            format!(
                "the {} merge at the iteration tail of {owner}",
                wires.join(" and ")
            )
        };
    }
    // A cycle with several outputs names the one each result hands over.
    if let Some((boundary, output)) = scene.topology.cycle_boundaries.iter().find_map(|boundary| {
        let output = boundary
            .results
            .iter()
            .position(|&result| result == Source::Junction(junction))?;
        (boundary.results.len() > 1).then_some((boundary, output))
    }) {
        let name = scene.captions.cycle_output(boundary.header, output);
        return if wires.is_empty() {
            format!("the {name} result of the cycle")
        } else {
            format!(
                "the {} merge at the {name} result of the cycle",
                wires.join(" and ")
            )
        };
    }
    let junction = &scene.topology.junctions[junction];
    if junction.is_cycle_result && !wires.is_empty() {
        format!("the {} merge at the cycle result", wires.join(" and "))
    } else if junction.is_cycle_result {
        "the cycle result".to_owned()
    } else if junction.is_cycle_entry {
        "the cycle entry".to_owned()
    } else if wires.is_empty() {
        "a structural junction".to_owned()
    } else {
        format!("the {} merge", wires.join(" and "))
    }
}

fn node_name(scene: &Scene, id: NodeId) -> String {
    let label = scene.captions.label(id).unmarked();
    match scene.topology.node(id).kind {
        NodeKind::Start => format!("Start: {label}"),
        NodeKind::StageEntry => format!("Stage: {label}"),
        NodeKind::Action => action::name(label),
        NodeKind::Call => call::name(label),
        NodeKind::Cycle => format!("Cycle: {label}"),
        NodeKind::Question => question::name(label),
        NodeKind::Select => choice::select_name(label),
        NodeKind::Case => choice::case_name(label),
        NodeKind::End => format!("End: {label}"),
        NodeKind::StageTransition => format!("Stage transition: {label}"),
        NodeKind::ForEntry => format!("For entry: {label}"),
        NodeKind::ForEnd => format!("For end: {label}"),
    }
}

fn write_node(svg: &mut String, pen: &Pen, scene: &Scene, node: &Node) {
    let projected = scene.topology.node(node.id);
    let class = node_class(projected.kind);
    emit!(
        svg,
        "    <g class=\"node {class}\" transform=\"translate({} {})\">",
        node.x,
        node.y
    );
    if !matches!(projected.kind, NodeKind::Start | NodeKind::End) {
        write_title(svg, scene.captions.label(node.id).as_ref());
    }
    match projected.kind {
        // Start and end are the two ends of one flow, drawn alike.
        NodeKind::Start | NodeKind::End => {
            write_shape(svg, pen, &block(node, node.height / 2), &[]);
            write_label(svg, node, 0, 0, TextAnchor::Middle);
        }
        NodeKind::Action => action::write(svg, pen, node),
        NodeKind::Call => call::write(svg, pen, node),
        NodeKind::Cycle => cycle::write_node(svg, pen, node),
        NodeKind::Question => question::write(svg, pen, node),
        NodeKind::Select => choice::write_select(svg, pen, node),
        NodeKind::Case => choice::write_case(svg, pen, node, true),
        NodeKind::StageEntry => choice::write_case(svg, pen, node, false),
        NodeKind::StageTransition => stage::write_transition(svg, pen, node),
        NodeKind::ForEntry => cycle::write_cap(svg, pen, node, true),
        NodeKind::ForEnd => cycle::write_cap(svg, pen, node, false),
    }
    if scene.captions.back_marker(node.id) {
        stage::write_marker(svg, pen.look, node, projected.kind);
    }
    svg.push_str("    </g>\n");
}

/// Writes a node's `shape`, a tag and its geometry, and over it the part
/// inside `areas`, painted, in a style that paints one. A clipped copy of the
/// shape keeps the corners and the outline.
fn write_shape(svg: &mut String, pen: &Pen, (tag, shape): &(&str, String), areas: &[Area]) {
    emit!(svg, "      <{tag} class=\"node-shape\" {shape}/>");
    if areas.is_empty() || !pen.look.style.accents {
        return;
    }
    let id = &pen.accent;
    let mut path = String::new();
    for [a, b, c, d] in areas {
        emit_inline!(
            path,
            "M {} {} L {} {} L {} {} L {} {} Z",
            a.0,
            a.1,
            b.0,
            b.1,
            c.0,
            c.1,
            d.0,
            d.1
        );
    }
    emit!(
        svg,
        "      <clipPath id=\"{id}\"><path d=\"{path}\"/></clipPath>\n      <{tag} class=\"node-accent\" {shape} clip-path=\"url(#{id})\"/>"
    );
}

/// The rectangle of `node`.
fn block(node: &Node, corner: i32) -> (&'static str, String) {
    let mut shape = format!(
        "x=\"-{}\" y=\"-{}\" width=\"{}\" height=\"{}\"",
        node.width / 2,
        node.height / 2,
        node.width,
        node.height
    );
    if corner > 0 {
        emit_inline!(shape, " rx=\"{corner}\"");
    }
    ("rect", shape)
}

fn polygon(points: &[(i32, i32)]) -> (&'static str, String) {
    let points: Vec<_> = points.iter().map(|(x, y)| format!("{x},{y}")).collect();
    ("polygon", format!("points=\"{}\"", points.join(" ")))
}

/// What of `node` lies more than `inner` from its center line, at both sides.
fn sides(node: &Node, inner: i32) -> [Area; 2] {
    let far = f64::from(node.width / 2 + ACCENT_REACH);
    let tall = f64::from(node.height / 2 + ACCENT_REACH);
    let inner = f64::from(inner);
    let right = [(inner, -tall), (far, -tall), (far, tall), (inner, tall)];
    [right.map(|(x, y)| (-x, y)), right]
}

/// What of `node` lies between two heights.
fn rows(node: &Node, top: i32, bottom: i32) -> [Area; 1] {
    let far = f64::from(node.width / 2 + ACCENT_REACH);
    let (top, bottom) = (f64::from(top), f64::from(bottom));
    [[(-far, top), (far, top), (far, bottom), (-far, bottom)]]
}

/// Draws a node's caption from its left padding, as rectangular nodes do.
fn write_start_label(svg: &mut String, node: &Node) {
    let x = NODE_LABEL_PADDING_X - node.width / 2;
    write_label(svg, node, 0, x, TextAnchor::Start);
}

/// Draws one node's caption. The anchor matches the `text-anchor` the node's
/// class carries in the stylesheet; the composed path positions runs itself and
/// cannot read it from the CSS.
fn write_label(svg: &mut String, node: &Node, center_y: i32, x: i32, anchor: TextAnchor) {
    let metrics = block_metrics(&node.lines, LABEL_FONT, LINE_HEIGHT);
    let first_y = center_y - metrics.height / 2 + metrics.baselines[0];
    let source = source(&node.lines);
    let (class, lines) = match &source {
        Some(lines) => ("label code", lines.as_slice()),
        None => ("label", node.lines.as_slice()),
    };
    if needs_composed_lines(lines) {
        write_composed_lines(
            svg,
            "      ",
            class,
            None,
            lines,
            x,
            first_y,
            LABEL_FONT,
            LINE_HEIGHT,
            anchor,
        );
        return;
    }
    emit_inline!(
        svg,
        "      <text class=\"{class}\" y=\"{first_y}\" xml:space=\"preserve\">"
    );
    write_lines(svg, lines, x, LABEL_FONT, LINE_HEIGHT);
}

/// Rust source as plain lines, for a `code` element whose rule sets it in
/// code, or `None` for text that keeps its Markdown spans.
fn source(lines: &[RichText]) -> Option<Vec<RichText>> {
    lines.iter().all(RichText::is_code).then(|| {
        // A badge composes the block, which places each run by the width it
        // was measured at, so the lines keep the style their rule renders.
        if lines
            .iter()
            .flat_map(RichText::spans)
            .any(|span| span.style.badge)
        {
            lines.to_vec()
        } else {
            lines
                .iter()
                .map(|line| RichText::literal(line.as_ref()))
                .collect()
        }
    })
}

/// The lines whose Markdown spans are written: all but Rust source.
fn markup(lines: &[RichText]) -> &[RichText] {
    if lines.iter().all(RichText::is_code) {
        &[]
    } else {
        lines
    }
}

const fn node_class(kind: NodeKind) -> &'static str {
    match kind {
        NodeKind::Start => "start",
        NodeKind::StageEntry => "stage-entry",
        NodeKind::Action => "action",
        NodeKind::Call => "call",
        NodeKind::Cycle => "cycle",
        NodeKind::Question => "question",
        NodeKind::Select => "select",
        NodeKind::Case => "case",
        NodeKind::End => "end",
        NodeKind::StageTransition => "stage-transition",
        NodeKind::ForEntry => "for-entry",
        NodeKind::ForEnd => "for-end",
    }
}
