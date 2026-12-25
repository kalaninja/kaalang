//! Writes the measured preparation and stage parts as one accessible SVG.

use std::fmt::Write;

use kaalang_model::{
    SemanticModel,
    topology::{NodeId, NodeKind},
};

use super::{
    arrow_marker, arrow_path, describe, line_path, serialize, write_canvas, write_svg_open,
};
use crate::{
    Look,
    flow::layout::{Point, StagedScene},
};

const RETURN_ARROW: &str = "stage-return-arrow";

pub(crate) fn serialize_staged(
    scene: &StagedScene,
    root: &SemanticModel,
    name: &str,
    look: Look,
) -> String {
    let (style, rail) = (look.style, look.palette().stage_rail);
    let mut svg = String::new();
    write_svg_open(
        &mut svg,
        (scene.width, scene.height),
        "kaalang-",
        &format!("kaalang diagram for {name}"),
        &staged_description(scene, root),
    );
    write_canvas(&mut svg, look);
    emit!(
        svg,
        "  <defs>{}</defs>\n  <g class=\"stage-connections\" fill=\"none\" stroke=\"{rail}\" stroke-width=\"{}\" stroke-linecap=\"{}\" stroke-linejoin=\"round\">",
        arrow_marker(RETURN_ARROW, look, rail),
        style.wire_width,
        style.wire_cap
    );
    let (lines, return_line) = rails(scene);
    for points in &lines {
        emit!(svg, "    <path d=\"{}\"/>", line_path(points, style.bend));
    }
    if let Some(points) = return_line {
        // It joins preparation's first line, or the rail that stands for it.
        let main_width = style.main_width.filter(|_| scene.direct_entry.is_none());
        let across = main_width.unwrap_or(style.wire_width);
        emit!(
            svg,
            "    <path d=\"{}\" marker-end=\"url(#{RETURN_ARROW})\"/>",
            arrow_path(&points, look, style.bend, across)
        );
    }
    svg.push_str("  </g>\n");
    for (part, (local, placement)) in scene.parts.iter().enumerate() {
        let (x, y) = (placement.x, placement.y);
        let nested = serialize(local, name, Some(part), look);
        let _ = writeln!(svg, "<g transform=\"translate({x} {y})\">{nested}</g>");
    }
    svg.push_str("</svg>\n");
    svg
}

/// The scene's connections and its return route, the two that meet at each end
/// of a rail joined into one line, whose corner a style may round.
fn rails(scene: &StagedScene) -> (Vec<Vec<Point>>, Option<Vec<Point>>) {
    let mut lines: Vec<Vec<Point>> = scene.connections.iter().map(|line| line.to_vec()).collect();
    let mut return_line = scene.return_route.map(|route| route.to_vec());
    if let Some(route) = &mut return_line
        && let Some(last) = lines.iter().position(|line| line[1] == route[0])
    {
        route.insert(0, lines.remove(last)[0]);
    }
    // The entry rail, the only level connection, ends above the last stage.
    if let Some(rail) = lines.iter().position(|line| line[0].y == line[1].y)
        && let Some(last) = lines.iter().position(|line| line[0] == lines[rail][1])
    {
        let entry = lines[last][1];
        lines[rail].push(entry);
        lines.remove(last);
    }
    (lines, return_line)
}

fn staged_description(scene: &StagedScene, root: &SemanticModel) -> String {
    let stages = &root.flow.stages;
    let mut description = scene.direct_entry.map_or_else(
        || "The leftmost flow selects the initial stage. Transitions return to the stage entry rail without repeating the initial flow. ".to_owned(),
        |entry| format!(
            "The flow starts directly at stage {}. Transitions return to the stage entry rail. ",
            stages[entry].alias,
        ),
    );
    for (part, (local, _)) in scene.parts.iter().enumerate() {
        if part > 0 {
            let _ = write!(description, "Stage {}. ", stages[part - 1].alias);
        }
        description.push_str(&describe(local));
        description.push(' ');
        let flow = if part == 0 {
            &root.flow
        } else {
            &root.stages[part - 1].flow
        };
        for node in &local.topology.nodes {
            if let (NodeKind::StageTransition, NodeId::Block(block)) = (node.kind, node.id)
                && let Some(destination) = flow.blocks[block].transition_target
            {
                let _ = write!(
                    description,
                    "Transition to stage {}. ",
                    stages[destination].alias,
                );
            }
        }
    }
    description.trim_end().to_owned()
}
