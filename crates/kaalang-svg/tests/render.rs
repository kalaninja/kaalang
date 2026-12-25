use kaalang_compiler::{CfgSet, SourceError, SourceFile};
use kaalang_model::SourceFlow;
use kaalang_svg::{Look, RenderError, Style, TypeCard, TypeOptions, render_flow, render_type};
use kaalang_testing::corpus::{self, Suite};

/// Reads the flow at `path` within `source` for no target, with each cycle as
/// one node when `collapse_cycles` is set.
fn read(source: &str, path: &str, collapse_cycles: bool) -> Result<SourceFlow, SourceError> {
    let file = SourceFile::parse(source, CfgSet::EMPTY)?;
    let position = kaalang_compiler::flows(file.items())
        .iter()
        .position(|flow| flow.path == path)
        .unwrap_or_else(|| panic!("the source declares no flow `{path}`"));
    file.flow(position, &|_| collapse_cycles)
}

/// Renders that flow, which must read.
fn render_view(source: &str, path: &str, collapse_cycles: bool) -> Result<String, RenderError> {
    let flow = read(source, path, collapse_cycles).unwrap_or_else(|error| panic!("{error}"));
    render_flow(flow, Look::default()).map(|(svg, _)| svg)
}

fn render_source(source: &str, path: &str) -> Result<String, RenderError> {
    render_view(source, path, false)
}

/// One flow carrying every label case at once, with a distinct wire name for
/// each so a duplicate in the description is detectable by counting.
const SOURCE: &str = r#"
    #[kaa]
    fn describe(seed: u8, _spare: u8) -> u8 {
        #[kaa::choice("Pick a lane.")]
        #[kaa::case("The near lane.")]
        #[kaa::case("The far lane.")]
        let (near, far) = |seed| {
            match seed {
                0 => (),
                _ => (),
            }
        };

        #[kaa::action("Split <the> near lane & measure it.")]
        let (width, depth) = |near| { (1, 2) };

        #[kaa::action("Measure the width.")]
        let measured = |&width| { *width };

        #[kaa::action("Gauge the depth.")]
        let gauged = |depth| { depth };

        #[kaa::action("Finish from the near lane.")]
        let end = |measured, gauged| { measured + gauged };

        #[kaa::action("Finish from the far lane.")]
        let end = |far| { 9 };

        |end| return end;
    }
"#;

const CYCLE_SOURCE: &str = include_str!("../../kaalang/tests/flow/cycle/count_to.rs");

#[test]
fn renders_an_accessible_standalone_svg() {
    let svg = render_source(SOURCE, "describe").expect("the flow has a conforming diagram");

    assert!(svg.contains(
        r#"role="img" aria-labelledby="kaalang-title" aria-describedby="kaalang-description""#
    ));
    assert!(svg.contains(r#"<title id="kaalang-title">kaalang diagram for describe</title>"#));
    assert!(svg.contains(r#"<desc id="kaalang-description">"#));
    // Authored text reaches both the node title and the description escaped.
    assert!(svg.contains(
        r#"<title xml:space="preserve">Split &lt;the&gt; near lane &amp; measure it.</title>"#
    ));
    assert_eq!(svg.matches(r#"class="node end""#).count(), 1);
    assert_eq!(svg.matches(r#"class="node merge""#).count(), 1);
    assert!(svg.contains(r#"<circle class="node-shape" r=""#));
    assert_eq!(svg.matches(r#"class="parameter-panel""#).count(), 1);
    // Distributors and merge rails share one paint operation, so overlapping
    // branches cannot darken their antialiased edges by repeated strokes.
    assert_eq!(svg.matches(r#"<path class="connection""#).count(), 1);
    assert!(svg.contains(">seed: u8</tspan><tspan"));
    assert!(svg.contains(">_spare: u8</tspan></text>"));
}

/// Every font rule and every placed element: what a style leaves alone. Only a
/// cycle's caption moves, to the middle of its tab.
fn measured(svg: &str) -> Vec<String> {
    let sheet = svg.split("</style>").next().unwrap_or_default();
    let typography = sheet.lines().flat_map(|line| {
        line.split(';')
            .filter(|rule| rule.contains("font-"))
            .map(|rule| rule.split_once(": ").unwrap_or_default().1.to_owned())
    });
    let placed = svg
        .lines()
        .filter(|line| line.contains("<tspan") || line.contains("transform="))
        .filter(|line| !line.contains("cycle-caption"))
        .map(|line| match line.split_once(" style=\"") {
            Some((head, tail)) => {
                let rest = tail.split_once('"').map_or("", |(_, rest)| rest);
                format!("{head}{rest}")
            }
            None => line.to_owned(),
        });
    typography.chain(placed).collect()
}

#[test]
fn a_look_changes_no_font_and_moves_no_text() {
    let staged = include_str!("../../kaalang/tests/flow/stage/prepared_cycle.rs");
    for (source, flow) in [
        (SOURCE, "describe"),
        (CYCLE_SOURCE, "count_to"),
        (staged, "prepared_cycle"),
    ] {
        let draw = |look| {
            let flow = read(source, flow, false).unwrap();
            measured(&render_flow(flow, look).unwrap().0)
        };
        let default = draw(Look::default());
        for &style in Style::ALL {
            for dark in [false, true] {
                assert_eq!(draw(Look { style, dark }), default, "{}", style.name);
            }
        }
    }
}

#[test]
fn staged_svg_preserves_authored_text_and_describes_stage_links() {
    let source = r#"
        #[kaa]
        fn suspicious() {
            #[kaa::action("kaalang-title")]
            let go = || {};
            #[kaa::stage("back-edge-arrow and kaalang-description")]
            |go| { return; };
        }
    "#;
    let svg = render_source(source, "suspicious").unwrap();
    assert!(svg.contains(
        r#"role="img" aria-labelledby="kaalang-title" aria-describedby="kaalang-description""#
    ));
    assert!(svg.contains("Transition to stage go. Stage go."));
    assert!(svg.contains(r#"<title xml:space="preserve">kaalang-title</title>"#));
    assert!(svg.contains(
        r#"<title xml:space="preserve">back-edge-arrow and kaalang-description</title>"#
    ));
    assert!(svg.contains(r#"id="kaalang-part-0-title""#));
    assert!(!svg.contains("kaalang-part-0-kaalang-title"));
    assert!(svg.contains(r#"class="stage-connections""#));
    assert!(svg.contains(r#"marker-end="url(#stage-return-arrow)""#));
    assert!(!svg.contains(r#"<title xml:space="preserve">Preparation</title>"#));
    assert_eq!(svg.matches(r#"class="node stage-entry""#).count(), 1);
    assert_eq!(
        svg.matches("<rect width=\"100%\" height=\"100%\"").count(),
        1
    );
    assert_eq!(svg.matches("class=\"node start\"").count(), 1);
    assert!(!svg.contains(">go</"));
}

#[test]
fn stage_signals_are_unlabeled_through_producers_and_merges() {
    let source = r#"
        #[kaa]
        fn example(choose: bool) -> u8 {
            #[kaa::question("Choose the prepared value.")]
            let (yes, no) = |choose| choose;
            #[kaa::action("Prepare the first value.")]
            let (mut next_stage, shared) = |yes| ((), 1);
            #[kaa::action("Prepare the second value.")]
            let (mut next_stage, shared) = |no| ((), 2);
            #[kaa::stage("Return the value.")]
            |next_stage| { |shared| return shared; };
        }
    "#;
    let svg = render_source(source, "example").unwrap();
    let text = svg
        .lines()
        .filter(|line| line.contains("<text"))
        .collect::<Vec<_>>()
        .join("\n");
    assert!(!text.contains("next_stage"));
    assert!(text.contains(">shared</"));
    assert!(text.contains("Return the value."));
    let renamed = source.replace("next_stage", "a_much_longer_name_for_the_same_stage_signal");
    let renamed_svg = render_source(&renamed, "example").unwrap();
    assert_eq!(svg.split('>').next(), renamed_svg.split('>').next());
}

#[test]
fn staged_outer_wires_use_capture_labels_without_data_panels() {
    let source = include_str!("../../kaalang/tests/flow/stage/add_through_stages.rs");
    let svg = render_source(source, "Counter::add_through_stages").unwrap();
    assert!(!svg.contains("stage-data-panel"));
    assert!(svg.contains("capturing &amp;mut self"));
}

#[test]
fn renders_markdown_as_styled_svg_text_and_math_paths() {
    let source = r#"
        #[kaa]
        fn styled(value: u8) -> u8 {
            #[kaa::action("**Bold** *italic* ~~old~~ `code` x^2^ H~2~O")]
            let decorated = |value| value;

            #[kaa::action("> Quote: $\\frac{1}{2}$.")]
            let result = |decorated| decorated;
            |result| return result;
        }
    "#;
    let svg = render_source(source, "styled").expect("the styled description renders");

    for (class, text) in [
        ("md-bold", "Bold"),
        ("md-italic", "italic"),
        ("md-strikethrough", "old"),
        ("md-code", "code"),
        ("md-superscript", "2"),
        ("md-subscript", "2"),
    ] {
        assert!(svg.contains(&format!(r#"<tspan class="{class}">{text}</tspan>"#)));
    }
    assert!(svg.contains(
        ".md-code { font-family: ui-monospace, SFMono-Regular, Menlo, Monaco, Consolas, \"Liberation Mono\", monospace; font-weight: 600; }"
    ));
    assert!(svg.contains(".md-quote { font-style: italic; }"));
    assert!(svg.contains("“Quote:"));
    assert!(svg.contains(r#"<svg class="md-math""#));
    assert!(svg.contains("<path d="));
    assert!(
        svg.contains(r#"<title xml:space="preserve">Bold italic old code x^(2) H_(2)O</title>"#)
    );
    assert!(describe(&svg).contains("Action: Bold italic old code x^(2) H_(2)O"));
}

#[test]
fn renders_tex_colors_without_losing_inherited_or_explicit_colors() {
    let source = r##"
        #[kaa]
        fn colors() {
            #[kaa::action(r#"<color name="purple">$\frac{1}{2}$ **$\textcolor{black}{x}$**</color> $\definecolor{accent}{HTML}{010203}\textcolor{accent}{x}$ $\fcolorbox{blue}{yellow}{x}$"#)]
            {};
            return;
        }
    "##;
    let svg = render_source(source, "colors").expect("TeX colors render in descriptions");

    assert!(svg.contains(r#"<svg class="md-math md-color-purple""#));
    assert!(svg.contains(r#"<svg class="md-math md-color-purple md-bold""#));
    assert!(svg.contains(".md-math rect:not([stroke]) { stroke: none;"));
    assert!(svg.contains(".md-math.md-bold g[stroke] path { stroke: inherit; }"));
    assert!(svg.contains(r#"<g fill="inherit">"#));
    assert!(svg.contains(r##"<g fill="#000000" stroke="#000000">"##));
    assert!(svg.contains(r##"<g fill="#010203" stroke="#010203">"##));
    assert!(svg.contains(r##"fill="#ffff00""##));
    assert!(svg.contains(r##"stroke="#0000ff""##));
    assert!(describe(&svg).contains(r"\definecolor{accent}{HTML}{010203}\textcolor{accent}{x}"));
}

#[test]
fn clips_a_wide_formula_without_losing_its_accessible_text() {
    let body = format!("{}x", "x+".repeat(70));
    let source =
        format!("#[kaa] fn wide() {{ #[kaa::action(\"<u>${body}$</u>\")] {{}}; return; }}");
    let svg = render_source(&source, "wide").expect("the formula fits by clipping");

    assert!(svg.contains("<svg class=\"md-math\" style=\"overflow: hidden\""));
    assert!(svg.contains(&format!("<title xml:space=\"preserve\">{body}</title>")));
    assert!(describe(&svg).contains(&body));
    let node = svg
        .lines()
        .filter(|line| line.contains(r#"<rect class="node-shape""#) && line.contains("width="))
        .nth(1)
        .unwrap();
    assert!(node.contains("width=\"280\""));
    let math = first_line(&svg, r#"<svg class="md-math""#);
    let ellipsis = first_line(&svg, "md-math-ellipsis");
    assert!(ellipsis.contains(">…</text>"));
    assert!(
        (attribute(math, "x") + attribute(math, "width") - attribute(ellipsis, "x")).abs() < 0.001
    );
    assert!((attribute(math, "width") + attribute(ellipsis, "textLength") - 248.0).abs() < 0.001);
    assert!((formula_scale(math) - 14.0).abs() < 0.01);
    let view_box = view_box(math);
    let underline = first_line(&svg, "<line x1=\"0\"");
    assert!(attribute(underline, "y1") + 0.5 / formula_scale(math) < view_box[1] + view_box[3]);
}

#[test]
fn renders_paired_inline_styles_as_svg_without_html() {
    let source = r##"
        #[kaa]
        fn styled(value: u8) -> u8 {
            #[kaa::action(r#"<mark>**Bright**</mark> <u>underlined</u> <color name="red">red</color>"#)]
            let decorated = |value| value;
            #[kaa::action(r#"<color name="purple"><u>$x^2$</u></color>"#)]
            let result = |decorated| decorated;
            |result| return result;
        }
    "##;
    let svg = render_source(source, "styled").expect("the styled description renders");
    assert!(svg.contains(r#"<rect class="md-highlight-box""#));
    assert!(svg.contains(r#"<tspan class="md-bold">Bright</tspan>"#));
    assert!(svg.contains(r#"<tspan class="md-underline">underlined</tspan>"#));
    assert!(svg.contains(r#"<tspan class="md-color-red">red</tspan>"#));
    assert!(svg.contains(r#"<svg class="md-math md-color-purple""#));
    assert!(svg.contains(r#"<line x1="0""#));
    assert!(svg.contains(r#"<title xml:space="preserve">Bright underlined red</title>"#));
    assert!(!svg.contains("<mark>"));
    assert!(!svg.contains("<color name="));
}

#[test]
fn highlight_offsets_follow_a_grapheme_split_across_styles() {
    let source = r##"
        #[kaa]
        fn highlighted(value: u8) -> u8 {
            #[kaa::action(r#"<mark>e</mark>́<mark>x</mark>"#)]
            let result = |value| value;
            |result| return result;
        }
    "##;
    let svg = render_source(source, "highlighted").unwrap();
    let boxes = svg
        .lines()
        .filter(|line| line.contains("<rect class=\"md-highlight-box\""))
        .collect::<Vec<_>>();
    assert_eq!(boxes.len(), 2);
    let first_end = attribute(boxes[0], "x") + attribute(boxes[0], "width");
    assert!((first_end - attribute(boxes[1], "x")).abs() < 0.001);
    // The combining mark stays in the same shaping run as its base character.
    let run = svg
        .lines()
        .find(|line| line.contains("<text ") && line.contains("e\u{301}"))
        .unwrap();
    assert_eq!(run.matches("<text ").count(), 1);
    assert!(run.contains("<text style=\"stroke: none\"") && run.contains("e\u{301}</text>"));
    let runs = svg
        .lines()
        .filter(|line| line.contains(r#"<text style="stroke: none""#))
        .collect::<Vec<_>>();
    assert_eq!(runs.len(), 2);
    assert!((attribute(runs[1], "x") - attribute(boxes[1], "x")).abs() < 0.001);
}

#[test]
fn a_highlight_boundary_keeps_an_emoji_grapheme_together() {
    let source = r##"
        #[kaa]
        fn emoji(value: u8) -> u8 {
            #[kaa::action(r#"<mark>👩</mark>&zwj;💻"#)]
            let result = |value| value;
            |result| return result;
        }
    "##;
    let svg = render_source(source, "emoji").unwrap();
    let run = svg
        .lines()
        .find(|line| line.contains("<text ") && line.contains("👩‍💻"))
        .unwrap();
    assert_eq!(run.matches("<text ").count(), 1);
    assert!(run.contains(r#"<text style="stroke: none""#) && run.contains("👩‍💻</text>"));
}

#[test]
fn ordinary_styled_text_keeps_graphemes_together() {
    let source = r#"
        #[kaa]
        fn graphemes() {
            #[kaa::action("**👩**&zwj;💻 and e<color name=\"red\">\u{301}</color>")]
            {};
            return;
        }
    "#;
    let svg = render_source(source, "graphemes").unwrap();

    assert!(svg.contains("<tspan class=\"md-bold\">👩‍💻</tspan>"));
    assert!(svg.contains("and e\u{301}</tspan>"));
}

#[test]
fn a_single_highlighted_grapheme_uses_its_measured_advance() {
    let source = r#"
        #[kaa]
        fn measured() {
            #[kaa::action("<mark>W</mark>$x$")]
            {};
            return;
        }
    "#;
    let svg = render_source(source, "measured").unwrap();
    let run = first_line(&svg, ">W</text>");
    assert!(run.contains(r#"lengthAdjust="spacingAndGlyphs""#));
    let box_line = first_line(&svg, r#"<rect class="md-highlight-box""#);
    let formula = first_line(&svg, r#"<svg class="md-math""#);
    assert!((attribute(run, "textLength") - attribute(box_line, "width")).abs() < 0.001);
    assert!(
        (attribute(formula, "x") - attribute(box_line, "x") - attribute(box_line, "width")).abs()
            < 0.001
    );
}

#[test]
fn width_only_formula_advances_text_without_an_empty_svg() {
    let source = r#"
        #[kaa]
        fn spaced() {
            #[kaa::action(r"a<u>$\,$</u>b")]
            {};
            return;
        }
    "#;
    let svg = render_source(source, "spaced").unwrap();
    assert!(svg.contains(r#"<title xml:space="preserve">a\,b</title>"#));
    assert!(!svg.contains(r#"<svg class="md-math""#));
    assert!(svg.contains(r#"<line class="md-math""#));
    let a = first_line(&svg, ">a</text>");
    let b = first_line(&svg, ">b</text>");
    let gap = attribute(b, "x") - attribute(a, "x") - attribute(a, "textLength");
    assert!((gap - 3.0).abs() < 0.001);
}

#[test]
fn a_formula_above_the_label_height_limit_stays_literal() {
    let formula = r"$x\rule{1em}{12.01em}$";
    let source = format!("#[kaa] fn huge() {{ #[kaa::action(r\"{formula}\")] {{}}; return; }}");
    let svg = render_source(&source, "huge").expect("oversized math uses literal fallback");

    assert!(svg.contains(&format!("<title xml:space=\"preserve\">{formula}</title>")));
    assert!(describe(&svg).contains(formula));
    assert!(!svg.contains("<svg class=\"md-math"));
    let action = svg.split_once(r#"class="node action""#).unwrap().1;
    let shape = first_line(action, "<rect ");
    assert!(attribute(shape, "height") < 100.0);
}

fn formula_scale(math: &str) -> f64 {
    attribute(math, "width") / view_box(math)[2]
}

/// The first `name="…"` value on one line of the SVG.
fn quoted<'a>(line: &'a str, name: &str) -> &'a str {
    line.split_once(&format!("{name}=\""))
        .and_then(|(_, value)| value.split_once('"'))
        .expect("the line carries the attribute")
        .0
}

fn first_line<'a>(svg: &'a str, needle: &str) -> &'a str {
    svg.lines()
        .find(|line| line.contains(needle))
        .expect("the SVG has the line")
}

fn attribute(line: &str, name: &str) -> f64 {
    quoted(line, name)
        .parse()
        .expect("the attribute is numeric")
}

fn view_box(line: &str) -> Vec<f64> {
    quoted(line, "viewBox")
        .split_whitespace()
        .map(|value| value.parse().expect("the viewBox is numeric"))
        .collect()
}

#[test]
fn an_oversized_cycle_formula_is_clipped_at_its_base_size() {
    let math = format!("{}x", "x+".repeat(70));
    let source = CYCLE_SOURCE.replace("Count to the limit.", &format!("${math}$"));
    let expanded = render_source(&source, "count_to").unwrap();
    let caption = expanded
        .split_once(r#"<g class="cycle-caption""#)
        .map(|(_, tail)| tail.split_once("</g>").unwrap().0);
    if let Some(caption) = caption
        && let Some(math) = caption
            .lines()
            .find(|line| line.contains(r#"<svg class="md-math""#))
    {
        assert!(math.contains("style=\"overflow: hidden\""));
        assert!((formula_scale(math) - 12.0).abs() < 0.01);
    }

    let collapsed = render_view(&source, "count_to", true).unwrap();
    let math = first_line(&collapsed, r#"<svg class="md-math""#);
    assert!(math.contains("style=\"overflow: hidden\""));
    assert!((formula_scale(math) - 14.0).abs() < 0.01);
}

#[test]
fn unsupported_html_tags_are_escaped_around_styled_contents() {
    let source = r#"
        #[kaa]
        fn literal(value: u8) -> u8 {
            #[kaa::action("<b>**warning**</b> <b><u>x</u></b>\n<b><i>x</b><mark>**y**</mark></i>")]
            let result = |value| value;
            |result| return result;
        }
    "#;
    let svg = render_source(source, "literal").unwrap();
    assert!(svg.contains(r#"&lt;b&gt;<tspan class="md-bold">warning</tspan>&lt;/b&gt;"#));
    assert!(svg.contains(r#"&lt;b&gt;<tspan class="md-underline">x</tspan>&lt;/b&gt;"#));
    assert!(svg.contains(r#"<rect class="md-highlight-box""#));
    assert!(svg.contains(r#"<tspan class="md-bold">y</tspan>"#));
    assert!(describe(&svg).contains("&lt;b&gt;warning&lt;/b&gt; &lt;b&gt;x&lt;/b&gt;"));
    assert!(describe(&svg).contains("&lt;b&gt;&lt;i&gt;x&lt;/b&gt;y&lt;/i&gt;"));
    assert!(!svg.contains("<b>") && !svg.contains("<i>") && !svg.contains("<mark>"));
}

#[test]
fn surrounding_styles_reach_formula_paths_and_decorations() {
    let source = r##"
        #[kaa]
        fn formula(value: u8) -> u8 {
            #[kaa::action(r#"**~~*<u><mark>$x$</mark></u>*~~**"#)]
            let first = |value| value;
            #[kaa::action(r#"^$x$^ and ~$x$~"#)]
            let second = |first| first;
            #[kaa::action("> $x$")]
            let result = |second| second;
            |result| return result;
        }
    "##;
    let svg = render_source(source, "formula").unwrap();
    assert!(svg.contains(r#"<svg class="md-math md-bold""#));
    assert!(svg.contains(".md-math.md-bold path { stroke: currentColor;"));
    assert_eq!(svg.matches("skewX(-8.5308)").count(), 2);
    assert!(svg.contains(r#"<rect class="md-highlight-box""#));
    assert_eq!(svg.matches("<line x1=\"0\"").count(), 2);
    assert!(svg.matches(r#"<svg class="md-math""#).count() >= 3);
}

/// A connection label strokes a halo around its text, which would paint
/// over the highlight box beneath it. A highlighted run drops that halo.
#[test]
fn a_highlighted_branch_description_drops_the_halo_over_its_box() {
    let source = r##"
        #[kaa]
        fn highlighted(condition: bool) -> u8 {
            #[kaa::question("Choose.")]
            #[kaa::yes(r#"<mark>take it</mark>"#)]
            #[kaa::no]
            let (yes, no) = |condition| condition;
            #[kaa::action("Yes.")]
            let end = |yes| 1;
            #[kaa::action("No.")]
            let end = |no| 0;
            |end| return end;
        }
    "##;
    let svg = render_source(source, "highlighted").unwrap();
    let group = svg
        .split_once(r#"<g class="connection-label branch-label""#)
        .expect("the branch description is a composed group")
        .1
        .split_once("</g>")
        .expect("the group closes")
        .0;

    assert!(group.contains(r#"<rect class="md-highlight-box""#));
    assert!(group.contains(r#"<text style="stroke: none""#));
    assert!(group.contains(">take it</text>"));
    // The unhighlighted labels of the same diagram keep their halo.
    assert!(svg.contains("stroke: #f2f4f8; stroke-width: 5px"));

    for formula in [
        "$x$".to_owned(),
        "**$x$**".to_owned(),
        format!("${}x$", "x+".repeat(70)),
    ] {
        for (source, name) in [
            (source.replace("take it", &formula), "highlighted"),
            (
                CYCLE_SOURCE.replace("Count to the limit.", &format!("<mark>{formula}</mark>")),
                "count_to",
            ),
        ] {
            let svg = render_source(&source, name).unwrap();
            let math = first_line(&svg, "<svg class=\"md-math");
            assert!(math.contains("stroke=\"none\""), "{name}: {math}");
            if let Some(ellipsis) = svg.lines().find(|line| line.contains("md-math-ellipsis")) {
                assert!(ellipsis.contains("stroke=\"none\""), "{name}: {ellipsis}");
            }
        }
    }
}

#[test]
fn renders_cycles_as_expanded_boundaries_or_collapsed_nodes() {
    let expanded = render_source(CYCLE_SOURCE, "count_to").expect("the cycle expands");
    let collapsed = render_view(CYCLE_SOURCE, "count_to", true).expect("the cycle collapses");

    assert!(expanded.contains(r#"class="cycle-boundary""#));
    assert!(!expanded.contains(r#"class="node cycle""#));
    assert!(expanded.contains("Increment the counter."));
    assert!(!expanded.contains("cycle-interface"));
    assert!(expanded.contains(r#"<title xml:space="preserve">Count to the limit.</title>"#));
    assert!(expanded.contains(">Count to the limit.</tspan>"));

    assert!(collapsed.contains(r#"class="node cycle""#));
    assert!(!collapsed.contains(r#"class="cycle-boundary""#));
    assert!(!collapsed.contains("Increment the counter."));
    assert!(collapsed.contains("Count to the limit."));
    assert!(collapsed.contains("Cycle: Count to the limit."));
    assert!(collapsed.contains(">mut count, limit</tspan>"));
    assert!(collapsed.contains(">leave_1</tspan>"));
    assert!(collapsed.contains(
        ".cycle .label, .for-entry .label, .for-end .label { font-weight: 500; text-anchor: start; }"
    ));

    let invalid = CYCLE_SOURCE.replace("|iterate_1| continue;", "|iterate_1, count| return count;");
    for collapse_cycles in [false, true] {
        assert!(matches!(
            read(&invalid, "count_to", collapse_cycles),
            Err(SourceError::InvalidFlow { .. })
        ));
    }
}

/// Every cycle of an ordinary fixture renders collapsed beside expanded
/// cycles, and expanded beside collapsed ones.
#[test]
fn each_cycle_renders_collapsed_or_expanded_among_the_others() {
    for diagram in corpus::diagrams(Suite::Ordinary) {
        if !diagram.collapse_cycles {
            continue;
        }
        let file = SourceFile::parse(&diagram.source, &corpus::TARGET).unwrap();
        let expanded = file.flow(diagram.position, &|_| false).unwrap();
        for &(start, _) in &expanded.cycles {
            for alone in [true, false] {
                file.flow(diagram.position, &|cycle| (cycle == start) == alone)
                    .map_err(|error| error.to_string())
                    .and_then(|flow| {
                        render_flow(flow, Look::default()).map_err(|error| error.to_string())
                    })
                    .unwrap_or_else(|error| {
                        panic!("{diagram}, cycle at {start}, collapsed alone {alone}: {error}")
                    });
            }
        }
    }
}

#[test]
fn collapsed_cycle_inputs_share_reordered_handovers_directly_and_after_merges() {
    for (outputs, values, expected) in [
        ("mut first, second", "1, 2", [1, 1]),
        ("mut first, second, _spare", "1, 2, 3", [2, 3]),
    ] {
        for (preparation, expected) in [
            format!(
                r#"#[kaa::action("Prepare values.")]
                let ({outputs}) = || ({values});"#
            ),
            format!(
                r#"#[kaa::question("Choose values?")]
                let (yes, no) = |_choose| _choose;
                #[kaa::action("Prepare the first alternative.")]
                let ({outputs}) = |yes| ({values});
                #[kaa::action("Prepare the second alternative.")]
                let ({outputs}) = |no| ({values});"#
            ),
        ]
        .into_iter()
        .zip(expected)
        {
            let source = format!(
                r#"#[kaa]
                fn example(_choose: bool) -> u8 {{
                    {preparation}
                    #[kaa::cycle("Use the values.")]
                    let done = loop {{
                        #[kaa::action("Add to the first value.")]
                        let done = |second, &mut first| {{
                            *first += second;
                            *first
                        }};
                    }};
                    |done| return done;
                }}"#
            );
            let svg = render_view(&source, "example", true).unwrap();
            assert_eq!(
                svg.lines()
                    .filter(|line| line.contains(r#"class="connection-label code""#))
                    .filter(|line| line.contains("mut first"))
                    .count(),
                expected,
                "{source}"
            );
            if expected == 1 {
                assert!(svg.contains(">mut first, second</tspan>"), "{source}");
            }
        }
    }
}

#[test]
fn expanded_cycles_keep_shortened_descriptions_in_their_tooltips() {
    let description = "Collect <the results> & keep processing until there are enough items to complete the current request. ".repeat(3);
    let source = CYCLE_SOURCE.replace("Count to the limit.", &description);
    let svg = render_source(&source, "count_to").expect("the long cycle caption renders");
    let escaped = description
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;");
    assert!(svg.contains(&format!("<title xml:space=\"preserve\">{escaped}</title>")));
    let caption = first_line(&svg, "<text class=\"cycle-caption\"");
    assert!(caption.contains("xml:space=\"preserve\""));
    assert!(caption.contains("…</tspan>"));
    assert_eq!(caption.matches("<tspan").count(), 2);
}

#[test]
fn a_routing_error_preserves_the_flow_name_and_failed_rule() {
    let error = RenderError::UnroutableTopology {
        name: "example".to_owned(),
        reason: "two connections cross".to_owned(),
    };
    assert_eq!(
        error.to_string(),
        "could not route kaalang flow `example`: two connections cross"
    );
    assert_eq!(error.clone(), error);
}

#[test]
fn the_description_names_every_role_and_label_once() {
    let svg = render_source(SOURCE, "describe").expect("the flow has a conforming diagram");
    let description = describe(&svg);
    assert!(
        !description.contains("capturing nothing"),
        "start and cases have no capture marker"
    );

    // A choice is a select, and end carries both the return type and value.
    assert!(
        description.contains("Select: Pick a lane."),
        "the select is not named as one: {description}"
    );
    assert!(
        description.contains("End: u8 capturing end"),
        "the end node does not carry its return type and input: {description}"
    );
    assert!(
        description.contains("Merge: end"),
        "the merge is not named as a node"
    );

    for (label, what) in [
        // A borrowed capture keeps its `&`, escaped, and is drawn once however
        // many connections arrive.
        ("capturing &amp;width", "a borrowed capture"),
        // Outputs captured by separate steps are still handed over once.
        ("handing over width, depth", "a multi-wire hand-over"),
    ] {
        assert_eq!(
            description.matches(label).count(),
            1,
            "{what} `{label}` is not named exactly once: {description}"
        );
    }
}

#[test]
fn the_end_label_omits_the_arrow_regardless_of_spacing() {
    for output in ["->u8", "-> u8", "->\n\tu8"] {
        let source = format!("#[kaa] fn example(end: u8){output} {{ |end| return end; }}");
        let svg = render_source(&source, "example").unwrap();
        assert!(!svg.contains("-&gt;"), "{output}");
        assert!(describe(&svg).contains("End: u8 capturing end"), "{output}");
    }
}

fn describe(svg: &str) -> String {
    let opened = svg
        .split_once(r#"<desc id="kaalang-description">"#)
        .expect("a rendered diagram carries a description")
        .1;

    opened
        .split_once("</desc>")
        .expect("the description is closed")
        .0
        .to_owned()
}

/// A branch described by one code span is Rust source: it keeps the code font.
#[test]
fn a_branch_described_as_code_keeps_the_code_class() {
    let source = r#"
    #[kaa]
    fn decide(value: Option<u8>) -> u8 {
        #[kaa::question("Is there a value?")]
        #[kaa::yes("`Some(_)`")]
        #[kaa::no("`None`")]
        let (some, none) = |&value| value.is_some();

        #[kaa::action("Use it.")]
        let end = |some, value| value.unwrap_or(0);

        #[kaa::action("Use the default.")]
        let end = |none, value| { drop(value); 0 };

        |end| return end;
    }
    "#;
    let svg = render_source(source, "decide").expect("the flow has a conforming diagram");
    assert_eq!(
        svg.matches("connection-label branch-label code").count(),
        2,
        "{svg}"
    );
}

#[test]
fn crlf_line_endings_draw_the_same_type_diagram() {
    let mut drawn = 0;
    for (path, source) in corpus::files(Suite::Ordinary) {
        let crlf = source.replace('\n', "\r\n");
        let file = SourceFile::parse(&source, CfgSet::EMPTY).expect("the fixture parses");
        let crlf_file = SourceFile::parse(&crlf, CfgSet::EMPTY).expect("the fixture parses");
        for (name, _) in kaalang_compiler::type_items(file.items()) {
            let svg = |file: &SourceFile<'_>| {
                let ty = file.ty(&name).map_err(|error| error.to_string())?;
                let card = TypeCard {
                    ty: &ty,
                    header: &name,
                    relationships: &[],
                };
                render_type(&card, &[], &[(); 0], TypeOptions::default())
                    .map(|(svg, _)| svg)
                    .map_err(|error| error.to_string())
            };
            let svg_of_lf = svg(&file);
            assert_eq!(svg(&crlf_file), svg_of_lf, "{name} in {}", path.display());
            drawn += usize::from(svg_of_lf.is_ok());
        }
    }
    assert!(drawn > 20, "{drawn} type diagrams");
}
