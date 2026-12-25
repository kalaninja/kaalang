//! The SVG markup every diagram shares.

use std::fmt::Write;

use kaalang_model::geometry::Point;
use latex_rust::Dim;
use unicode_segmentation::UnicodeSegmentation;

use crate::{
    Look,
    style::Markdown,
    text::{
        BADGE_CENTER, BADGE_GLYPH_DROP, Color, FORMULA_STRIKETHROUGH_OFFSET,
        FORMULA_UNDERLINE_OFFSET, FORMULA_UNDERLINE_PADDING, Formula, RichText, SCRIPT_FONT_SCALE,
        SUBSCRIPT_SHIFT, SUPERSCRIPT_SHIFT, Script, Style, StyledSpan, TEXT_ADVANCE_SCALE,
        block_metrics, line_ink, shaping_spans, svg_dimension,
    },
};

/// The margin around a flow or type diagram; a staged flow's composition keeps
/// its own.
pub(crate) const MARGIN: i32 = 32;
/// The dot where a relationship leaves its tile, and the room for a merge's.
pub(crate) const DOT_RADIUS: i32 = 4;
pub(crate) const FONT_WEIGHT_REGULAR: i32 = 400;
pub(crate) const FONT_WEIGHT_MEDIUM: i32 = 500;
pub(crate) const FONT_WEIGHT_SEMIBOLD: i32 = 600;
pub(crate) const FONT_WEIGHT_BOLD: i32 = 700;
/// Markdown bold, visibly stronger than any label's own weight, as RFC 0005 asks.
const FONT_WEIGHT_HEAVY: i32 = 800;
const SANS_SERIF: &str =
    r#"Inter, ui-sans-serif, system-ui, -apple-system, BlinkMacSystemFont, "Segoe UI", sans-serif"#;
pub(crate) const MONOSPACE: &str =
    r#"ui-monospace, SFMono-Regular, Menlo, Monaco, Consolas, "Liberation Mono", monospace"#;
const FORMULA_BOLD_STROKE: f64 = 0.7;
const FORMULA_DECORATION_STROKE: i32 = 1;
const FORMULA_CLIP_PADDING: i32 = 1;
// The skew angle matching text::FORMULA_SLANT, rounded for SVG output.
const FORMULA_SKEW_DEGREES: f64 = -8.5308;

/// The rules every diagram starts with.
pub(crate) fn base_styles(look: Look) -> String {
    let palette = look.palette();
    format!(
        "      svg {{ color: {}; font-family: {SANS_SERIF}; text-rendering: optimizeLegibility; }}
      .md-badge {{ fill: {}; stroke: none; font-size: 0.9em; font-weight: {FONT_WEIGHT_BOLD}; }}
",
        palette.text, palette.muted
    )
}

/// The Markdown rules, when any of these lines needs one.
pub(crate) fn markdown_styles<'a>(
    look: Look,
    mut lines: impl Iterator<Item = &'a RichText>,
) -> String {
    if lines.any(|line| {
        line.spans()
            .iter()
            .any(|span| span.style != Style::default() || span.formula.is_some())
    }) {
        format!(
            "      .md-code {{ font-family: {MONOSPACE}; font-weight: {FONT_WEIGHT_SEMIBOLD}; }}
      .md-bold {{ font-weight: {FONT_WEIGHT_HEAVY}; }}
      .md-italic {{ font-style: italic; }}
      .md-quote {{ font-style: italic; }}
      .md-strikethrough {{ text-decoration: line-through; }}
      .md-underline {{ text-decoration: underline; }}
      .md-strikethrough.md-underline {{ text-decoration: underline line-through; }}
      .md-highlight-box {{ stroke: none; }}
      .md-superscript, .md-subscript {{ font-size: {script_font_percent}%; }}
      .md-superscript {{ baseline-shift: {superscript_shift}em; }}
      .md-subscript {{ baseline-shift: -{subscript_shift}em; }}
      .md-math {{ color: inherit; overflow: visible; }}
      .md-math path, .md-math rect:not([stroke]) {{ stroke: none; vector-effect: non-scaling-stroke; }}
      .md-math.md-bold path {{ stroke: currentColor; stroke-width: {FORMULA_BOLD_STROKE}px; stroke-linejoin: round; }}
      .md-math.md-bold g[stroke] path {{ stroke: inherit; }}
{colors}",
            script_font_percent = SCRIPT_FONT_SCALE.0 * 100 / SCRIPT_FONT_SCALE.1,
            superscript_shift = f64::from(SUPERSCRIPT_SHIFT.0) / f64::from(SUPERSCRIPT_SHIFT.1),
            subscript_shift = f64::from(SUBSCRIPT_SHIFT.0) / f64::from(SUBSCRIPT_SHIFT.1),
            colors = markdown_colors("", &look.palette().markdown),
        )
    } else {
        String::new()
    }
}

/// The colors a description may select, inside `scope`, a selector's start.
pub(crate) fn markdown_colors(scope: &str, markdown: &Markdown) -> String {
    let mut rules = format!(
        "      {scope}.md-highlight-box {{ fill: {}; }}\n",
        markdown.highlight
    );
    for (name, color) in [
        ("red", markdown.red),
        ("green", markdown.green),
        ("blue", markdown.blue),
        ("purple", markdown.purple),
        ("muted", markdown.muted),
    ] {
        emit!(
            rules,
            "      {scope}.md-color-{name}, {scope}.md-math.md-color-{name} {{ fill: {color}; color: {color}; }}"
        );
    }
    rules
}

/// Paints the ground under the whole diagram.
pub(crate) fn write_canvas(svg: &mut String, look: Look) {
    let palette = look.palette();
    emit!(
        svg,
        "  <rect width=\"100%\" height=\"100%\" fill=\"{}\"/>",
        palette.canvas
    );
    if let Some(grid) = palette.grid {
        emit!(
            svg,
            r#"  <defs><pattern id="kaalang-grid" width="100" height="100" patternUnits="userSpaceOnUse" fill="none" stroke="{grid}"><path d="M 20 0 V 100 M 40 0 V 100 M 60 0 V 100 M 80 0 V 100 M 0 20 H 100 M 0 40 H 100 M 0 60 H 100 M 0 80 H 100" stroke-width="0.5"/><path d="M 0 0 H 100 M 0 0 V 100" stroke-width="1.5"/></pattern></defs>
  <rect width="100%" height="100%" fill="url(#kaalang-grid)"/>"#
        );
    }
}

/// The filter that casts a shape's shadow `drop` pixels down, or nothing.
pub(crate) fn shadow(look: Look, drop: i32, blur: i32) -> String {
    look.palette().shadow.map_or_else(String::new, |color| {
        format!(" filter: drop-shadow(0 1px 1px {color}) drop-shadow(0 {drop}px {blur}px {color});")
    })
}

/// The arrowhead of an [`arrow_path`], its base over the end of the line, which
/// may be wider than its tip.
pub(crate) fn arrow_marker(id: &str, look: Look, color: &str) -> String {
    let size = look.style.arrow;
    format!(
        "<marker id=\"{id}\" viewBox=\"0 0 10 10\" markerWidth=\"{size}\" markerHeight=\"{size}\" refX=\"1\" refY=\"5\" orient=\"auto\" markerUnits=\"userSpaceOnUse\"><path d=\"M 0 0 L 10 5 L 0 10 Z\" fill=\"{color}\"/></marker>"
    )
}

/// The path along `points`, its corners rounded to `bend`, or to as much as
/// half of the shorter side leaves.
pub(crate) fn line_path(points: &[Point], bend: f64) -> String {
    let points: Vec<_> = points
        .iter()
        .map(|point| (f64::from(point.x), f64::from(point.y)))
        .collect();
    path_through(&points, bend)
}

/// The path along `points` to an arrowhead of `look`, whose tip touches the
/// line `across` wide that runs through the last point.
pub(crate) fn arrow_path(points: &[Point], look: Look, bend: f64, across: f64) -> String {
    let mut points: Vec<_> = points
        .iter()
        .map(|point| (f64::from(point.x), f64::from(point.y)))
        .collect();
    if let [.., before, last] = points.as_mut_slice() {
        let arrow = look.style.arrow.mul_add(0.9, across / 2.0);
        let short = arrow.min(distance(*before, *last) * 0.85);
        *last = toward(*last, *before, short);
    }
    path_through(&points, bend)
}

fn path_through(points: &[(f64, f64)], bend: f64) -> String {
    let mut path = String::new();
    for (index, &(x, y)) in points.iter().enumerate() {
        if index == 0 {
            emit_inline!(path, "M {x} {y}");
            continue;
        }
        let corner = points.get(index + 1).map(|&next| {
            let before = points[index - 1];
            let near = distance(before, (x, y)).min(distance((x, y), next)) / 2.0;
            (before, next, near.min(bend))
        });
        match corner {
            Some((before, next, radius)) if radius > 0.0 => {
                let (from_x, from_y) = toward((x, y), before, radius);
                let (to_x, to_y) = toward((x, y), next, radius);
                emit_inline!(path, " L {from_x} {from_y} Q {x} {y} {to_x} {to_y}");
            }
            _ => emit_inline!(path, " L {x} {y}"),
        }
    }
    path
}

/// Between two points on one row or column.
fn distance(from: (f64, f64), to: (f64, f64)) -> f64 {
    (from.0 - to.0).abs() + (from.1 - to.1).abs()
}

/// `by` from `from` toward `to`, on their row or column.
fn toward(from: (f64, f64), to: (f64, f64), by: f64) -> (f64, f64) {
    let share = by / distance(from, to);
    (
        (to.0 - from.0).mul_add(share, from.0),
        (to.1 - from.1).mul_add(share, from.1),
    )
}

/// The path around left, top, right, and bottom, with a radius for the top
/// left corner and on clockwise.
pub(crate) fn corners_path(
    (left, top, right, bottom): (i32, i32, i32, i32),
    [top_left, top_right, bottom_right, bottom_left]: [i32; 4],
) -> String {
    format!(
        "M {} {top} H {} A {top_right} {top_right} 0 0 1 {right} {} V {} A {bottom_right} {bottom_right} 0 0 1 {} {bottom} H {} A {bottom_left} {bottom_left} 0 0 1 {left} {} V {} A {top_left} {top_left} 0 0 1 {} {top} Z",
        left + top_left,
        right - top_right,
        top + top_right,
        bottom - bottom_right,
        right - bottom_right,
        left + bottom_left,
        bottom - bottom_left,
        top + top_left,
        left + top_left,
    )
}

/// Writes the lines of one `<text>` as `<tspan>`s and closes it. The first line
/// sits on the text's own baseline; each later one drops by `line_height`.
pub(crate) fn write_lines(
    svg: &mut String,
    lines: &[RichText],
    x: i32,
    font_size: i32,
    line_height: i32,
) {
    let metrics = block_metrics(lines, font_size, line_height);
    for (index, line) in lines.iter().enumerate() {
        let dy = if index == 0 {
            0
        } else {
            metrics.baselines[index] - metrics.baselines[index - 1]
        };
        emit_inline!(svg, "<tspan x=\"{x}\" dy=\"{dy}\">");
        for (span, _, _) in shaping_spans(line, font_size) {
            write_span(svg, &span.text, span.style);
        }
        svg.push_str("</tspan>");
    }
    emit!(svg, "</text>");
}

fn write_span(svg: &mut String, text: &str, style: Style) {
    let classes = [
        (style.bold, "md-bold"),
        (style.italic, "md-italic"),
        (style.quote, "md-quote"),
        (style.strikethrough, "md-strikethrough"),
        (style.underline, "md-underline"),
        (style.color.is_some(), style.color.map_or("", Color::class)),
        (style.code, "md-code"),
        (style.script == Some(Script::Superscript), "md-superscript"),
        (style.script == Some(Script::Subscript), "md-subscript"),
    ]
    .into_iter()
    .filter_map(|(on, class)| on.then_some(class))
    .collect::<Vec<_>>();
    // A highlight is the rect behind the run, so a span carrying only that
    // effect, like an unstyled one, needs no element of its own.
    if classes.is_empty() {
        svg.push_str(&escape(text));
        return;
    }
    emit_inline!(
        svg,
        "<tspan class=\"{}\">{}</tspan>",
        classes.join(" "),
        escape(text)
    );
}

#[derive(Clone, Copy)]
pub(crate) enum TextAnchor {
    Start,
    Middle,
    End,
}

pub(crate) fn needs_composed_lines(lines: &[RichText]) -> bool {
    lines
        .iter()
        .flat_map(RichText::spans)
        .any(|span| span.formula.is_some() || span.style.highlight || span.style.badge)
}

/// The shapes behind a line's runs: a highlight's box.
fn write_decorations(
    svg: &mut String,
    indent: &str,
    shaped: &[(StyledSpan, i64, usize)],
    mut x: Dim,
    baseline: i32,
    font_size: i32,
) {
    for (span, advance, _) in shaped {
        let advance = Dim::ratio(*advance, TEXT_ADVANCE_SCALE);
        if span.style.highlight && !advance.is_zero() {
            let (ascent, descent) = line_ink(std::slice::from_ref(span), font_size);
            let ascent = Dim::from_i64(i64::from(ascent));
            let descent = Dim::from_i64(i64::from(descent));
            let top = Dim::from_i64(i64::from(baseline)) - &ascent;
            let height = ascent + descent;
            emit!(
                svg,
                "{indent}  <rect class=\"md-highlight-box\" x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\"/>",
                svg_dimension(&x),
                svg_dimension(&top),
                svg_dimension(&advance),
                svg_dimension(&height)
            );
        }
        x = x + advance;
    }
}

fn badge_center_y(baseline: i32, font_size: i32) -> Dim {
    Dim::from_i64(i64::from(baseline))
        - Dim::ratio(
            i64::from(font_size) * i64::from(BADGE_CENTER.0),
            i64::from(BADGE_CENTER.1),
        )
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn write_composed_lines(
    svg: &mut String,
    indent: &str,
    class: &str,
    style: Option<&str>,
    lines: &[RichText],
    x: i32,
    first_y: i32,
    font_size: i32,
    line_height: i32,
    anchor: TextAnchor,
) {
    emit_inline!(svg, "{indent}<g class=\"{class}\"");
    if let Some(style) = style {
        emit_inline!(svg, " style=\"{style}\"");
    }
    emit!(svg, ">");
    let metrics = block_metrics(lines, font_size, line_height);
    let first_baseline = metrics.baselines.first().copied().unwrap_or_default();
    // A badge leaves the block's runs their natural width: its lines may be
    // measured in another style than the element's class renders.
    let pinned = !lines
        .iter()
        .flat_map(RichText::spans)
        .any(|span| span.style.badge);
    for (index, line) in lines.iter().enumerate() {
        let baseline = first_y + metrics.baselines[index] - first_baseline;
        let shaped = shaping_spans(line, font_size);
        let width = Dim::ratio(
            shaped.iter().map(|(_, advance, _)| *advance).sum(),
            TEXT_ADVANCE_SCALE,
        );
        let x = Dim::from_i64(i64::from(x));
        let start = match anchor {
            TextAnchor::Start => x,
            TextAnchor::Middle => x - width / Dim::from_i64(2),
            TextAnchor::End => x - width,
        };
        write_decorations(svg, indent, &shaped, start.clone(), baseline, font_size);
        let mut cursor = start;
        // A highlighted or badged span is a run of its own.
        let decorated = |style: Style| style.highlight || style.badge;
        for run in shaped.chunk_by(|(left, _, left_index), (right, _, right_index)| {
            left.formula.is_none()
                && right.formula.is_none()
                && decorated(left.style) == decorated(right.style)
                && (!decorated(left.style) || left_index == right_index)
        }) {
            let width = Dim::ratio(
                run.iter().map(|(_, advance, _)| *advance).sum(),
                TEXT_ADVANCE_SCALE,
            );
            let first = &run[0].0;
            if first.style.badge {
                emit!(
                    svg,
                    "{indent}  <text class=\"md-badge\" x=\"{}\" y=\"{}\" text-anchor=\"middle\">{}</text>",
                    svg_dimension(&(cursor.clone() + width.clone() / Dim::from_i64(2))),
                    svg_dimension(
                        &(badge_center_y(baseline, font_size)
                            + Dim::ratio(
                                i64::from(font_size) * i64::from(BADGE_GLYPH_DROP.0),
                                i64::from(BADGE_GLYPH_DROP.1),
                            ))
                    ),
                    escape(&first.text.replace('-', "−"))
                );
            } else if let Some(formula) = &first.formula {
                write_formula(
                    svg,
                    indent,
                    formula,
                    first.style,
                    &cursor,
                    baseline,
                    font_size,
                );
            } else {
                emit_inline!(svg, "{indent}  <text");
                if first.style.highlight {
                    emit_inline!(svg, " style=\"stroke: none\"");
                }
                emit_inline!(
                    svg,
                    " x=\"{}\" y=\"{baseline}\" text-anchor=\"start\"",
                    svg_dimension(&cursor)
                );
                // The run must occupy exactly the width it was measured at, or
                // the next run and the highlight box drift off its ink. The
                // estimate errs wide, so spacing uses the gaps when there
                // are any; a single grapheme must scale its outline instead.
                if pinned {
                    emit_inline!(
                        svg,
                        " textLength=\"{}\" lengthAdjust=\"{}\"",
                        svg_dimension(&width),
                        if run.len() == 1 && run[0].0.text.graphemes(true).count() == 1 {
                            "spacingAndGlyphs"
                        } else {
                            "spacing"
                        }
                    );
                }
                emit_inline!(svg, " xml:space=\"preserve\">");
                for (span, _, _) in run {
                    write_span(svg, &span.text, span.style);
                }
                emit!(svg, "</text>");
            }
            cursor = cursor + width;
        }
    }
    emit!(svg, "{indent}</g>");
}

#[allow(clippy::too_many_lines)] // Emits the formula viewport, styles and decorations together.
fn write_formula(
    svg: &mut String,
    indent: &str,
    formula: &Formula,
    style: Style,
    x: &Dim,
    baseline: i32,
    font_size: i32,
) {
    let width = formula.width(font_size, style);
    let visible_width = formula.visible_width(font_size, style);
    let ascent = formula.ascent(font_size, style);
    let height = &ascent + &formula.descent(font_size, style);
    let top = &Dim::from_i64(i64::from(baseline)) - &ascent;
    let top_padding = i32::from(formula.is_clipped()) * FORMULA_CLIP_PADDING;
    let bottom_padding = top_padding
        + i32::from(formula.is_clipped() && style.underline) * FORMULA_UNDERLINE_PADDING;
    let mut class = style.color.map_or_else(
        || "md-math".to_owned(),
        |color| format!("md-math {}", color.class()),
    );
    if style.bold {
        class.push_str(" md-bold");
    }
    let overflow = if formula.is_clipped() {
        " style=\"overflow: hidden\""
    } else {
        ""
    };
    let stroke = if style.highlight {
        " stroke=\"none\""
    } else {
        ""
    };
    if height.is_zero() {
        let end = x + &visible_width;
        for (draw, y) in [
            (
                style.underline,
                &top + Dim::ratio(
                    i64::from(font_size) * i64::from(FORMULA_UNDERLINE_OFFSET.0),
                    FORMULA_UNDERLINE_OFFSET.1.into(),
                ),
            ),
            (
                style.strikethrough,
                &top - Dim::ratio(
                    i64::from(font_size) * i64::from(FORMULA_STRIKETHROUGH_OFFSET.0),
                    FORMULA_STRIKETHROUGH_OFFSET.1.into(),
                ),
            ),
        ] {
            if draw && !visible_width.is_zero() {
                emit!(
                    svg,
                    r#"{indent}  <line class="{class}" x1="{}" y1="{}" x2="{}" y2="{}" stroke="currentColor" stroke-width="{FORMULA_DECORATION_STROKE}"/>"#,
                    svg_dimension(x),
                    svg_dimension(&y),
                    svg_dimension(&end),
                    svg_dimension(&y)
                );
            }
        }
    } else if !visible_width.is_zero() {
        emit!(
            svg,
            "{indent}  <svg class=\"{class}\"{overflow}{stroke} x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\" viewBox=\"{}\" aria-hidden=\"true\">",
            svg_dimension(x),
            svg_dimension(&(&top - Dim::from_i64(i64::from(top_padding)))),
            svg_dimension(&visible_width),
            svg_dimension(&(&height + Dim::from_i64(i64::from(top_padding + bottom_padding)))),
            formula.view_box(font_size, style, top_padding, bottom_padding)
        );
        if style.italic || style.quote {
            emit!(
                svg,
                "{indent}    <g transform=\"translate({} 0) skewX({FORMULA_SKEW_DEGREES})\">",
                svg_dimension(&formula.slant(style))
            );
        }
        // The body is renderer-owned markup: latex-rust emits only shapes with
        // numeric attributes, and no TeX source reaches it.
        svg.push_str(formula.svg_body());
        if style.italic || style.quote {
            emit!(svg, "{indent}    </g>");
        }
        if style.underline {
            let below = svg_dimension(
                &(formula.view_box_height()
                    + Dim::ratio(
                        FORMULA_UNDERLINE_OFFSET.0.into(),
                        FORMULA_UNDERLINE_OFFSET.1.into(),
                    )),
            );
            let x2 = formula.view_box_width(style);
            emit!(
                svg,
                "{indent}    <line x1=\"0\" y1=\"{below}\" x2=\"{}\" y2=\"{below}\" stroke=\"currentColor\" stroke-width=\"{FORMULA_DECORATION_STROKE}\" vector-effect=\"non-scaling-stroke\"/>",
                svg_dimension(&x2)
            );
        }
        if style.strikethrough {
            let across = svg_dimension(&(formula.view_box_height() * Dim::ratio(1, 2)));
            emit!(
                svg,
                "{indent}    <line x1=\"0\" y1=\"{across}\" x2=\"{}\" y2=\"{across}\" stroke=\"currentColor\" stroke-width=\"{FORMULA_DECORATION_STROKE}\" vector-effect=\"non-scaling-stroke\"/>",
                svg_dimension(&formula.view_box_width(style))
            );
        }
        emit!(svg, "{indent}  </svg>");
    }
    if formula.is_clipped() {
        emit!(
            svg,
            "{indent}  <text class=\"md-math-ellipsis\"{stroke} x=\"{}\" y=\"{baseline}\" text-anchor=\"start\" textLength=\"{}\" lengthAdjust=\"spacingAndGlyphs\" aria-hidden=\"true\">…</text>",
            svg_dimension(&(x + &visible_width)),
            svg_dimension(&(&width - &visible_width))
        );
    }
}

/// Opens a standalone diagram with its accessible name and description, under
/// ids that start with `id`, which tells a page's diagrams apart.
pub(crate) fn write_svg_open(
    svg: &mut String,
    (width, height): (i32, i32),
    id: &str,
    title: &str,
    description: &str,
) {
    emit!(
        svg,
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="{width}" height="{height}" viewBox="0 0 {width} {height}" role="img" aria-labelledby="{id}title" aria-describedby="{id}description">"#
    );
    emit!(svg, "  <title id=\"{id}title\">{}</title>", escape(title));
    emit!(
        svg,
        "  <desc id=\"{id}description\">{}</desc>",
        escape(description)
    );
}

pub(crate) fn write_title(svg: &mut String, label: &str) {
    emit!(
        svg,
        "      <title xml:space=\"preserve\">{}</title>",
        escape(label)
    );
}

pub(crate) fn escape(text: &str) -> String {
    let mut escaped = String::with_capacity(text.len());
    for character in text.chars() {
        match character {
            '&' => escaped.push_str("&amp;"),
            '<' => escaped.push_str("&lt;"),
            '>' => escaped.push_str("&gt;"),
            '\'' => escaped.push_str("&apos;"),
            '"' => escaped.push_str("&quot;"),
            '\r' => escaped.push_str("&#13;"),
            _ => escaped.push(character),
        }
    }
    escaped
}

#[cfg(test)]
mod tests {
    use super::{Point, arrow_path, escape, line_path};
    use crate::{Look, Style};

    const ROUTE: [Point; 4] = [
        Point { x: 0, y: 0 },
        Point { x: 0, y: 40 },
        Point { x: 10, y: 40 },
        Point { x: 10, y: 100 },
    ];

    #[test]
    fn a_corner_rounds_no_further_than_half_of_its_shorter_side() {
        assert_eq!(line_path(&ROUTE, 0.0), "M 0 0 L 0 40 L 10 40 L 10 100");
        assert_eq!(
            line_path(&ROUTE, 12.0),
            "M 0 0 L 0 35 Q 0 40 5 40 L 5 40 Q 10 40 10 45 L 10 100"
        );
    }

    #[test]
    fn a_line_stops_where_its_arrowhead_touches_the_line_across_it() {
        let look = Look {
            style: Style::named("classic").unwrap(),
            dark: false,
        };
        assert!(arrow_path(&ROUTE, look, 0.0, 0.0).ends_with("L 10 91"));
        assert!(arrow_path(&ROUTE, look, 0.0, 4.0).ends_with("L 10 89"));
        // A line shorter than the arrowhead keeps its direction.
        let short = [Point { x: 0, y: 100 }, Point { x: 0, y: 110 }];
        assert!(arrow_path(&short, look, 0.0, 4.0).ends_with("L 0 101.5"));
    }

    #[test]
    fn escapes_xml_text() {
        assert_eq!(escape("<&>'\"\r"), "&lt;&amp;&gt;&apos;&quot;&#13;");
    }
}
