//! The hotspots of a drawn flow: its nodes, its cycle boundaries, the wire
//! names in its labels and its parameters, each with the source it stands
//! for, and its connections and merges, each with its ribbon.

use std::{collections::BTreeMap, ops::Range};

use kaalang_model::{
    Places, ProducerId, SemanticModel,
    topology::{NodeId, NodeKind, Source, Vertex},
};

use super::layout::{LabelKind, MARKER_INSET_X, NODE_LABEL_PADDING_Y, Point, Scene, name_rects};
use crate::{Hotspot, HotspotKind, RibbonWire, text::LINE_HEIGHT};

/// How far a connection's strip reaches either side of its line, and a merge's
/// square from its centre: a pointer target 24 px across at the diagram's own
/// size. Neighbouring strips overlap, as horizontal routes may run 20 apart.
const REACH: i32 = 12;

/// Appends the hotspots of one scene drawn at `origin` on the canvas: the local
/// flow `model`, whose parts stand at `places`, and the flow input each of its
/// panel's parameters provides.
pub(crate) fn collect(
    scene: &Scene,
    model: &SemanticModel,
    places: &Places,
    parameter_producers: &[Option<ProducerId>],
    origin: Point,
    hotspots: &mut Vec<Hotspot>,
) {
    let mut push =
        |kind, (left, top, right, bottom): (i32, i32, i32, i32), range: Option<Range<usize>>| {
            hotspots.push(Hotspot {
                kind,
                left: origin.x + left,
                top: origin.y + top,
                right: origin.x + right,
                bottom: origin.y + bottom,
                range,
                field_text: None,
            });
        };
    for node in &scene.nodes {
        let drawn = scene.topology.node(node.id);
        let Some(range) = places.nodes.get(&node.id) else {
            continue;
        };
        let (left, top, _, bottom) = Scene::bounds(node);
        // Where a collapsed cycle or a for-entry centres its loop marker.
        let marker = Some((
            origin.x + left + MARKER_INSET_X,
            origin.y + i32::midpoint(top, bottom),
        ));
        let kind = match (drawn.kind, node.id) {
            (NodeKind::Call, NodeId::Block(block)) => HotspotKind::Call {
                callee: places.callees[&block].clone(),
            },
            (NodeKind::Cycle, _) => HotspotKind::Cycle {
                collapsed: true,
                marker,
            },
            (NodeKind::ForEntry, _) => HotspotKind::Cycle {
                collapsed: false,
                marker,
            },
            _ => HotspotKind::Node,
        };
        push(kind, Scene::bounds(node), Some(range.clone()));
    }
    let boundaries = scene.topology.cycle_boundaries.iter();
    for (boundary, region) in boundaries.zip(&scene.cycle_regions) {
        if region.drawn
            && let Some(range) = places.nodes.get(&NodeId::Block(boundary.header))
        {
            push(
                HotspotKind::Cycle {
                    collapsed: false,
                    marker: None,
                },
                region.bounds(),
                Some(range.clone()),
            );
        }
    }
    for label in &scene.labels {
        let LabelKind::Wire(list) = label.kind else {
            continue;
        };
        let producers = scene.captions.producers(list);
        for (position, rect) in name_rects(label, scene.captions.names(list)) {
            if let Some(producer) = producers[position] {
                push(
                    HotspotKind::Wire,
                    rect,
                    Some(places.bindings[&producer].clone()),
                );
            }
        }
    }

    // Each parameter's lines stand for its wire, as a wire name does.
    if let Some(panel) = &scene.parameters {
        let (left, top, right, _) = Scene::parameter_bounds(panel);
        let line_top = |line: usize| top + NODE_LABEL_PADDING_Y + line as i32 * LINE_HEIGHT;
        let mut line = 0;
        for (&rows, producer) in panel.rows.iter().zip(parameter_producers) {
            let bounds = (left, line_top(line), right, line_top(line + rows));
            line += rows;
            if let Some(producer) = producer {
                push(
                    HotspotKind::Wire,
                    bounds,
                    Some(places.bindings[producer].clone()),
                );
            }
        }
    }

    push_ribbons(scene, model, places, &mut push);
}

/// Hands `push` a strip along each segment of each drawn connection and a square
/// on each merge, each with its ribbon: the local flow `model`, whose parts
/// stand at `places`.
fn push_ribbons(
    scene: &Scene,
    model: &SemanticModel,
    places: &Places,
    push: &mut impl FnMut(HotspotKind, (i32, i32, i32, i32), Option<Range<usize>>),
) {
    let flow = &model.flow;
    let ribbons = &places.ribbons;
    // Each wire is named and bound once, however many ribbons list it.
    let mut named = BTreeMap::<ProducerId, RibbonWire>::new();
    let mut ribbon = |producers: &[ProducerId]| -> Vec<RibbonWire> {
        producers
            .iter()
            .map(|&producer| {
                named
                    .entry(producer)
                    .or_insert_with(|| RibbonWire {
                        name: flow.wire_name(producer),
                        binding: places.bindings[&producer].clone(),
                    })
                    .clone()
            })
            .collect()
    };
    let around = |from: Point, to: Point| {
        (
            from.x.min(to.x) - REACH,
            from.y.min(to.y) - REACH,
            from.x.max(to.x) + REACH,
            from.y.max(to.y) + REACH,
        )
    };
    // The ribbon of each drawn connection, by its two ends, which no two share.
    let by_ends: BTreeMap<_, _> = model
        .topology
        .connections
        .iter()
        .zip(&ribbons.connections)
        .chain(model.topology.back_edges.iter().zip(&ribbons.back_edges))
        .map(|(edge, producers)| ((edge.source, edge.destination), producers.as_slice()))
        .collect();
    for connection in &scene.connections {
        let Some(&producers) = by_ends.get(&(connection.source, connection.destination)) else {
            continue;
        };
        let ribbon = ribbon(producers);
        // A route may repeat a point where it bends, which draws nothing.
        let mut points = connection.points.clone();
        points.dedup();
        let last = points.len().saturating_sub(2);
        for (index, segment) in points.windows(2).enumerate() {
            let (from, to) = (segment[0], segment[1]);
            // A strip reaches past a corner or a junction, but stops where its
            // connection meets a node.
            let mut bounds = around(from, to);
            if index == 0 && matches!(connection.source, Source::Exit(_)) {
                stop(&mut bounds, from, to);
            }
            if index == last && matches!(connection.destination, Vertex::Node(_)) {
                stop(&mut bounds, to, from);
            }
            push(
                HotspotKind::Connection {
                    ribbon: ribbon.clone(),
                },
                bounds,
                None,
            );
        }
    }
    let junctions = model.topology.junctions.iter().zip(&ribbons.junctions);
    for (junction, (merged, producers)) in junctions.enumerate() {
        if merged.merges.is_empty() {
            continue;
        }
        let Some(point) = scene.junction_at(junction) else {
            continue;
        };
        push(
            HotspotKind::Merge {
                ribbon: ribbon(producers),
            },
            around(point, point),
            None,
        );
    }
}

/// Moves the side of a segment's strip beyond `end` back to `end`, the other
/// end being `other`.
fn stop(bounds: &mut (i32, i32, i32, i32), end: Point, other: Point) {
    if end.x < other.x {
        bounds.0 = end.x;
    } else if end.x > other.x {
        bounds.2 = end.x;
    } else if end.y < other.y {
        bounds.1 = end.y;
    } else {
        bounds.3 = end.y;
    }
}
