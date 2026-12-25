use std::rc::Rc;

use kaalang_model::{BlockKind, Flow, Places, SourceFlow, Visibility};

use crate::{Hotspot, Look, RenderError, validate_description, validate_label, with_visibility};

mod captions;
pub(crate) mod layout;
mod navigation;
mod svg;

pub(crate) fn render(flow: SourceFlow, look: Look) -> Result<(String, Vec<Hotspot>), RenderError> {
    let SourceFlow {
        path,
        name,
        mut model,
        header,
        parameters,
        parameter_paths,
        return_type,
        places,
        parameter_positions,
        return_type_position,
        visibility,
        ..
    } = flow;
    kaalang_render::compact_arrangement(&mut model);
    for stage in &mut model.stages {
        kaalang_render::compact_arrangement(stage);
    }
    let direct_entry = kaalang_render::keep_header(&mut model);
    let mut hotspots = Vec::new();
    let start = start_text(visibility, &header);
    validate_labels(&model.flow, &places[0])?;
    validate_label(&start, places[0].start, "flow header")?;
    for (index, (text, &at)) in parameters.iter().zip(&parameter_positions).enumerate() {
        validate_label(text, at, format!("parameter {}", index + 1))?;
    }
    if let Some(at) = return_type_position {
        validate_label(&return_type, at, "return type")?;
    }
    let unroutable = |reason| RenderError::UnroutableTopology {
        name: path.clone(),
        reason,
    };
    if !model.stages.is_empty() {
        let headers = model.flow.stages.iter().zip(&model.stages);
        for ((header, stage), places) in headers.zip(&places[1..]) {
            validate_description(&header.description, places.start, "stage description")?;
            validate_labels(&stage.flow, places)?;
        }
        let scene = layout::layout_staged(&model, direct_entry, &start, &parameters, &return_type)
            .map_err(unroutable)?;
        let parts = std::iter::once(&model).chain(&model.stages).zip(&places);
        for ((local, placement), (part, places)) in scene.parts.iter().zip(parts) {
            navigation::collect(
                local,
                part,
                places,
                &parameter_paths,
                *placement,
                &mut hotspots,
            );
        }
        return Ok((svg::serialize_staged(&scene, &model, &name, look), hotspots));
    }
    // Each formula is laid out once, here rather than per layout attempt.
    // Validation above has already parsed the same descriptions, without their
    // math, to read the characters a reader would see.
    let captions = Rc::new(captions::derive(&model, &start, &return_type));
    let scene = layout::layout(&model, &captions, &parameters).map_err(unroutable)?;
    let origin = layout::Point { x: 0, y: 0 };
    navigation::collect(
        &scene,
        &model,
        &places[0],
        &parameter_paths,
        origin,
        &mut hotspots,
    );

    Ok((svg::serialize(&scene, &name, None, look), hotspots))
}

/// The start node's text: the authored header, behind its marker when the
/// function has a visibility of its own.
pub(crate) fn start_text(visibility: Option<Visibility>, header: &str) -> String {
    visibility.map_or_else(
        || header.to_owned(),
        |visibility| with_visibility(visibility, header),
    )
}

/// Checks a local flow's authored descriptions and call labels for invalid XML
/// characters.
fn validate_labels(flow: &Flow, places: &Places) -> Result<(), RenderError> {
    for (block, &at) in flow.blocks.iter().zip(&places.labels) {
        if block.kind == BlockKind::Call && block.description.is_none() {
            let callee = block.callee.as_deref().expect("a call names its callee");
            validate_label(callee, at, "call label")?;
        }
        let description = block
            .description
            .as_deref()
            .map(|text| (text, "block description".to_owned()));
        let cases = block
            .case_descriptions
            .iter()
            .enumerate()
            .map(|(case, text)| (text.as_str(), format!("case {} description", case + 1)));
        let branches = block
            .question_branches
            .iter()
            .enumerate()
            .filter_map(|(branch, answer)| {
                answer
                    .description
                    .as_deref()
                    .map(|text| (text, format!("question branch {} description", branch + 1)))
            });
        for (label, context) in description.into_iter().chain(cases).chain(branches) {
            validate_description(label, at, context)?;
        }
    }
    Ok(())
}
