//! Renders validated kaalang flows and type diagrams as standalone SVG.
//!
//! It serves `cargo kaalang` and the bindings an editor's page loads, and its
//! API may change in any minor release.

use std::{error::Error, fmt, num::NonZeroUsize, ops::Range};

#[cfg(doc)]
use kaalang_model::Places;
use kaalang_model::{Position, SourceFlow, SourceType, Visibility};

macro_rules! emit {
    ($svg:expr, $($argument:tt)*) => {
        writeln!($svg, $($argument)*).expect("writing to a String cannot fail")
    };
}

/// Appends to the SVG without ending the line. Under `xml:space="preserve"` the
/// whitespace between `<text>` and its `<tspan>` children is rendered content,
/// so a label is written as one unbroken line.
macro_rules! emit_inline {
    ($svg:expr, $($argument:tt)*) => {
        write!($svg, $($argument)*).expect("writing to a String cannot fail")
    };
}

mod datatype;
mod flow;
mod markup;
mod style;
mod text;

pub use style::{Look, Style};

#[derive(Clone, Copy, Default)]
pub struct TypeOptions {
    pub look: Look,
    /// How many incoming cards a row holds. Without it, a row holds as many
    /// as fit a Full HD screen, or the focus when it is wider.
    pub columns: Option<NonZeroUsize>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RenderError {
    /// A verified arrangement could not be realized in pixels. This is a
    /// renderer defect; impossible authored topologies are rejected earlier,
    /// when the flow is read.
    UnroutableTopology {
        name: String,
        /// The spatial rule the realized geometry could not meet, naming the
        /// connections, or the label and node, that break it.
        reason: String,
    },
    /// A rendered label contains a character that XML 1.0 cannot represent.
    InvalidLabelCharacter {
        character: char,
        /// The 1-based source line and column of the construct that carries it.
        line: usize,
        column: usize,
        context: String,
    },
}

impl fmt::Display for RenderError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnroutableTopology { name, reason } => {
                write!(formatter, "could not route kaalang flow `{name}`: {reason}")
            }
            Self::InvalidLabelCharacter {
                character,
                line,
                column,
                context,
            } => write!(
                formatter,
                "kaalang {context} at {line}:{column} contains XML-incompatible character U+{:04X}",
                *character as u32
            ),
        }
    }
}

impl Error for RenderError {}

/// Renders a flow as it was read from its source file. Returns the SVG and its
/// hotspots, which are the same in every look.
///
/// # Errors
///
/// Returns [`RenderError::InvalidLabelCharacter`] when a rendered label
/// contains a character XML 1.0 cannot represent, and
/// [`RenderError::UnroutableTopology`] when realizing the model's checked
/// arrangement cannot route every connection or place every label. A flow is
/// named by its path within the file.
pub fn render_flow(flow: SourceFlow, look: Look) -> Result<(String, Vec<Hotspot>), RenderError> {
    flow::render(flow, look)
}

/// States what the drawing stands for and leaves what a click does to the
/// reader.
#[derive(Clone, Debug)]
pub enum HotspotKind {
    /// A node. Its range is the source the node draws, as
    /// [`Places::nodes`] places it.
    Node,
    /// A cycle the view draws `collapsed` as one node, or expanded: its drawn
    /// boundary, or a for cycle's for-entry. Its range is the cycle's. A
    /// boundary's hotspot holds its body's, so under a point the innermost
    /// hotspot is the one meant, whatever the order of the list. `marker` is
    /// the centre of the loop marker a node draws; a boundary draws none.
    Cycle {
        collapsed: bool,
        marker: Option<(i32, i32)>,
    },
    /// A call node: a node whose call names `callee`, the last segment of the
    /// callee path.
    Call { callee: Range<usize> },
    /// One wire name in a label. Its range is where its producer binds the
    /// wire, as [`Places::bindings`] places it.
    Wire,
    /// A strip centred on one segment of a drawn connection, with its ribbon,
    /// as [`Places::ribbons`] gives it. It reaches past a corner or a
    /// junction but stops at a node. Strips of shared segments
    /// overlap, and so do those of neighbouring ones. It has no range: no one
    /// place in the source stands for it.
    Connection { ribbon: Vec<RibbonWire> },
    /// The square on a merge, with its ribbon, as [`Places::ribbons`]
    /// gives it. It overlaps the strips of the connections that meet there,
    /// and has no range.
    Merge { ribbon: Vec<RibbonWire> },
    /// One path a tile's type or a flow parameter's type names, on one line it
    /// is drawn on. In a type diagram `card` is the type that draws it: 0 for
    /// the focus, then the incoming cards in the order [`render_type`] takes
    /// them; in a flow it is 0. Its range is the path's last segment, as
    /// [`kaalang_model::Field::paths`] or
    /// [`kaalang_model::SourceFlow::parameter_paths`] places it.
    Path { card: usize },
    /// A relationship's target, of the type `card` draws. Its range names the
    /// target's type, as [`kaalang_model::SourceRelationship::target_range`]
    /// places it. `focus` marks
    /// a tile whose relationship line reaches the focus.
    Target { card: usize, focus: bool },
    /// The header of an incoming card, the type `card` draws. Its range is the
    /// type's name in its declaration.
    Header { card: usize },
}

/// One wire of a ribbon: its displayed name, and where its producer binds it,
/// as [`Places::bindings`] places it.
#[derive(Clone, Debug)]
pub struct RibbonWire {
    pub name: String,
    pub binding: Range<usize>,
}

/// One element of a rendered diagram that stands for something in its source.
#[derive(Clone, Debug)]
pub struct Hotspot {
    pub kind: HotspotKind,
    /// The element's rectangle in the SVG's user units. A name that wraps has
    /// one hotspot per line.
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
    /// The source the element stands for, in bytes of the text the flow or
    /// the type was read from, as given, or none for a connection or a merge.
    pub range: Option<Range<usize>>,
    /// For a path in a field's or a parameter's type, where it stands in the
    /// SVG's text, so that a browser can measure the glyphs it draws in its own
    /// font.
    pub field_text: Option<FieldText>,
}

/// Where a path stands on one line of a type diagram's field-type text or of a
/// flow's parameter panel.
#[derive(Clone, Debug)]
pub struct FieldText {
    /// The line among the SVG's field-type lines, or among the panel's.
    pub line: usize,
    /// The text of that line.
    pub text: String,
    /// The path's bytes in that text.
    pub range: std::ops::Range<usize>,
}

/// Reads the flow at `path` within `source` for no target, for tests that
/// name a flow rather than count it.
#[cfg(test)]
pub(crate) fn read_path(
    source: &str,
    path: &str,
    collapse_cycles: bool,
) -> Result<SourceFlow, kaalang_compiler::SourceError> {
    let file = kaalang_compiler::SourceFile::parse(source, kaalang_compiler::CfgSet::EMPTY)?;
    let position = kaalang_compiler::flows(file.items())
        .iter()
        .position(|flow| flow.path == path)
        .unwrap_or_else(|| panic!("the source declares no flow `{path}`"));
    file.flow(position, &|_| collapse_cycles)
}

/// Renders the flow at `path` within `source`, which must read.
#[cfg(test)]
pub(crate) fn render_path(
    source: &str,
    path: &str,
    collapse_cycles: bool,
) -> Result<String, RenderError> {
    let flow = read_path(source, path, collapse_cycles)
        .unwrap_or_else(|error| panic!("`{path}` does not read: {error}"));
    render_flow(flow, Look::default()).map(|(svg, _)| svg)
}

#[derive(Clone, Copy)]
pub struct TypeCard<'a> {
    /// The type the card draws, as it was read from the file that declares it.
    pub ty: &'a SourceType,
    /// The name the card shows before the type's generics, such as its path
    /// from its crate root.
    pub header: &'a str,
    /// The relationships drawn as lines into the focus, by their position
    /// among the type's relationships in source order, as the target compiles
    /// it. On the focus card, these are its relationships to itself.
    pub relationships: &'a [usize],
}

/// A card the renderer could not draw, numbered as in its hotspots.
#[derive(Debug)]
pub struct CardError {
    pub card: usize,
    pub error: RenderError,
}

impl fmt::Display for CardError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.error.fmt(formatter)
    }
}

impl Error for CardError {}

/// Renders a type diagram: the focus card under the incoming cards, in the
/// given order, with a line for each relationship they draw into the focus.
/// `groups` gives each incoming card's group: a card of another group than the
/// card before it starts a new row. Returns the SVG and its hotspots.
///
/// # Errors
///
/// Returns a [`CardError`] for the focus card, or else for the first incoming
/// card in the given order, whose text contains a character XML 1.0 cannot
/// represent.
///
/// # Panics
///
/// Panics when a card draws a relationship index its type does not have, or
/// when `groups` does not give one group for each incoming card.
pub fn render_type<K: PartialEq>(
    focus: &TypeCard<'_>,
    incoming: &[TypeCard<'_>],
    groups: &[K],
    options: TypeOptions,
) -> Result<(String, Vec<Hotspot>), CardError> {
    assert_eq!(
        groups.len(),
        incoming.len(),
        "each incoming card has a group"
    );
    datatype::render(focus, incoming, groups, options)
}

/// A diagram this crate rendered, shown at `scale` times its own size: the
/// root's `width` and `height` are multiplied and rounded to whole pixels, and
/// its `viewBox` keeps the drawing's units. `None` when a side passes
/// `i32::MAX`, as a diagram's own sides cannot.
///
/// # Panics
///
/// Panics when `svg` does not open as this crate's diagrams do.
#[must_use]
pub fn scale_svg(svg: &str, scale: f64) -> Option<String> {
    const ROOT: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" width=""#;
    let side = |text: &str| {
        let pixels: i32 = text.parse().expect("a diagram's side is whole pixels");
        let side = (f64::from(pixels) * scale).round().max(1.0);
        (side <= f64::from(i32::MAX)).then_some(side)
    };
    let rest = svg
        .strip_prefix(ROOT)
        .expect("a diagram opens with its size");
    let (width, rest) = rest
        .split_once(r#"" height=""#)
        .expect("a diagram's width precedes its height");
    let (height, rest) = rest.split_once('"').expect("a diagram's height ends");
    let (width, height) = (side(width)?, side(height)?);
    Some(format!(r#"{ROOT}{width}" height="{height}"{rest}"#))
}

/// The UML visibility marker.
fn visibility_marker(visibility: Visibility) -> char {
    match visibility {
        Visibility::Public => '+',
        Visibility::Restricted => '~',
        Visibility::Inherited => '-',
    }
}

/// `text` after its visibility marker, as `RichText::marked` reads it.
fn with_visibility(visibility: Visibility, text: &str) -> String {
    format!("{} {text}", visibility_marker(visibility))
}

fn validate_description(
    label: &str,
    at: Position,
    context: impl Into<String>,
) -> Result<(), RenderError> {
    let context = context.into();
    // Character references decode before serialization, so check both the
    // authored description and the characters a reader sees.
    validate_label(label, at, context.clone())?;
    validate_label(text::RichText::markdown_text(label).as_ref(), at, context)
}

fn validate_label(
    label: &str,
    at: Position,
    context: impl Into<String>,
) -> Result<(), RenderError> {
    let Some(character) = label
        .chars()
        .find(|character| !valid_xml_character(*character))
    else {
        return Ok(());
    };
    Err(RenderError::InvalidLabelCharacter {
        character,
        line: at.line,
        column: at.column,
        context: context.into(),
    })
}

/// Whether XML 1.0 can represent the character.
const fn valid_xml_character(character: char) -> bool {
    matches!(
        character,
        '\u{9}' | '\u{A}' | '\u{D}' | '\u{20}'..='\u{D7FF}' | '\u{E000}'..='\u{FFFD}' | '\u{10000}'..='\u{10FFFF}'
    )
}

#[cfg(test)]
mod tests {
    use kaalang_compiler::{CfgSet, SourceFile};

    use super::*;

    /// Renders the type at `path` in `source`, read for no target, alone.
    fn render_card(source: &str, path: &str) -> Result<String, RenderError> {
        let ty = SourceFile::parse(source, CfgSet::EMPTY)
            .unwrap()
            .ty(path)
            .unwrap_or_else(|error| panic!("{error}"));
        let card = TypeCard {
            ty: &ty,
            header: path,
            relationships: &[],
        };
        render_type(&card, &[], &[(); 0], TypeOptions::default())
            .map(|(svg, _)| svg)
            .map_err(|error| error.error)
    }

    #[test]
    fn a_scaled_diagram_changes_only_its_root_size() {
        let flow = "#[kaa] fn copy(input: u8) -> u8 {\n    #[kaa::action(\"Return the input\")]\n    let end = |input| { input };\n    |end| return end;\n}\n";
        let staged = "#[kaa] fn staged() {\n    #[kaa::action(\"Prepare.\")]\n    let go = || {};\n    #[kaa::stage(\"Run.\")]\n    |go| { return; };\n}\n";
        for svg in [
            render_source(flow, "copy").unwrap(),
            render_source(staged, "staged").unwrap(),
            render_card("struct Plain { id: u32 }\n", "Plain").unwrap(),
        ] {
            let side = |name: &str| -> i32 {
                let start = svg.find(&format!(" {name}=\"")).unwrap() + name.len() + 3;
                svg[start..].split('"').next().unwrap().parse().unwrap()
            };
            let (width, height) = (side("width"), side("height"));
            let scaled = scale_svg(&svg, 1.5).unwrap();
            let expected = svg.replacen(
                &format!(r#"width="{width}" height="{height}""#),
                &format!(
                    r#"width="{}" height="{}""#,
                    (f64::from(width) * 1.5).round(),
                    (f64::from(height) * 1.5).round()
                ),
                1,
            );
            assert_eq!(scaled, expected);
            assert!(scaled.contains(&format!(r#"viewBox="0 0 {width} {height}""#)));
        }
    }

    #[test]
    fn a_scale_that_overflows_a_side_gives_nothing() {
        let svg = render_card("struct Plain { id: u32 }\n", "Plain").unwrap();
        assert_eq!(scale_svg(&svg, f64::MAX), None);
        assert_eq!(scale_svg(&svg, 1e300), None);
    }

    #[test]
    fn a_plain_type_renders() {
        assert!(
            render_card("struct Plain { id: u32 }\n", "Plain").is_ok_and(|svg| svg.contains("id"))
        );
    }

    #[test]
    fn rejects_type_text_that_xml_cannot_represent() {
        let source = "#[kaa(\"bad\\u{1}text\")]\nstruct Bad;\n";

        assert_eq!(
            render_card(source, "Bad"),
            Err(RenderError::InvalidLabelCharacter {
                character: '\u{1}',
                line: 1,
                column: 1,
                context: "description of type `Bad`".into(),
            })
        );
    }

    #[test]
    fn rejects_a_type_label_that_xml_cannot_represent() {
        let source = "struct Bad {\n    field: Vec</*\0*/ u8>,\n}\n";

        assert_eq!(
            render_card(source, "Bad"),
            Err(RenderError::InvalidLabelCharacter {
                character: '\0',
                line: 1,
                column: 1,
                context: "label of type `Bad`".into(),
            })
        );
    }

    #[test]
    fn a_card_names_its_form_with_its_representations() {
        let source =
            "#[kaa] #[repr(C)] #[repr(align(8))] struct Combined(u8);\nstruct Plain(u8);\n";

        assert!(
            render_card(source, "Combined")
                .unwrap()
                .contains(">struct · repr(C, align(8))</tspan>")
        );
        assert!(
            render_card(source, "Plain")
                .unwrap()
                .contains(">struct</tspan>")
        );
    }

    fn render_source(source: &str, path: &str) -> Result<String, RenderError> {
        render_path(source, path, false)
    }

    #[test]
    fn a_flow_in_a_module_an_impl_or_a_trait_renders() {
        let flow = "fn copy(input: u8) -> u8 {\n    #[kaa::action(\"Return the input\")]\n    let end = |input| { input };\n    |end| return end;\n}\n";
        let source = format!(
            "mod review {{ #[kaa] {flow} }}\nstruct Report;\nimpl Report {{ #[kaa] {flow} }}\ntrait Review {{ #[kaa] {flow} }}\n"
        );

        for path in ["review::copy", "Report::copy", "Review::copy"] {
            assert!(render_source(&source, path).is_ok(), "{path}");
        }
    }

    #[test]
    fn a_traits_method_carries_no_visibility_marker() {
        let flow = "fn copy(input: u8) -> u8 {\n    #[kaa::action(\"Return the input\")]\n    let end = |input| { input };\n    |end| return end;\n}\n";
        let source = format!("mod review {{ #[kaa] {flow} }}\ntrait Review {{ #[kaa] {flow} }}\n");
        let badge = "class=\"md-badge\"";
        let svg = render_source(&source, "Review::copy").unwrap();
        assert!(!svg.contains(badge) && svg.contains("Start: copy"), "{svg}");
        assert!(
            render_source(&source, "review::copy")
                .unwrap()
                .contains(badge)
        );
    }

    #[test]
    fn rejects_characters_that_xml_cannot_represent() {
        let source = "#[kaa]\nfn invalid(input: u8) -> u8 {\n    #[kaa::action(\"bad\\0label\")]\n    let end = |input| { input };\n    |end| return end;\n}\n";

        assert_eq!(
            render_source(source, "invalid"),
            Err(RenderError::InvalidLabelCharacter {
                character: '\0',
                line: 3,
                column: 5,
                context: "block description".into(),
            })
        );
    }

    #[test]
    fn rejects_xml_incompatible_signature_labels() {
        assert!("λ\t\n\r<&>".chars().all(valid_xml_character));

        for (source, line, column, context) in [
            (
                "#[kaa]\nfn /*\0*/ invalid(input: u8) -> u8 {\n    |input| return input;\n}\n",
                2,
                1,
                "flow header",
            ),
            (
                "\u{feff}#!/usr/bin/env rustx\r\n#[kaa]\nfn invalid(input: /*\0*/ u8) -> u8 {\n    |input| return input;\n}\n",
                3,
                12,
                "parameter 1",
            ),
            (
                "#[kaa]\nfn invalid(input: u8) -> (u8, /*\0*/ u8) {\n    |input| return input;\n}\n",
                2,
                26,
                "return type",
            ),
        ] {
            assert_eq!(
                render_source(source, "invalid"),
                Err(RenderError::InvalidLabelCharacter {
                    character: '\0',
                    line,
                    column,
                    context: context.into(),
                })
            );
        }
    }

    #[test]
    fn validates_xml_characters_in_default_call_labels() {
        let source = "#[kaa]\nfn invalid() -> usize {\n    #[kaa::call]\n    let output = count::<{r\"a\0b\".len()}>();\n    |output| return output;\n}\nfn count<const N: usize>() -> usize { N }\n";

        assert_eq!(
            render_source(source, "invalid"),
            Err(RenderError::InvalidLabelCharacter {
                character: '\0',
                line: 3,
                column: 5,
                context: "call label".into(),
            })
        );
        let described = source.replace("#[kaa::call]", "#[kaa::call(\"Count bytes.\")]");
        assert!(render_source(&described, "invalid").is_ok());
    }

    #[test]
    fn reports_an_invalid_case_description_by_its_position() {
        let source = "#[kaa]\nfn invalid(input: u8) -> u8 {\n    #[kaa::choice(\"Pick\")]\n    #[kaa::case(\"first\")]\n    #[kaa::case(\"bad\\0case\")]\n    let (a, b) = |input| {\n        match input { 0 => (), _ => () }\n    };\n\n    #[kaa::action(\"A\")]\n    let end = |a| { 1 };\n\n    #[kaa::action(\"B\")]\n    let end = |b| { 2 };\n\n    |end| return end;\n}\n";

        assert_eq!(
            render_source(source, "invalid"),
            Err(RenderError::InvalidLabelCharacter {
                character: '\0',
                line: 3,
                column: 5,
                context: "case 2 description".into(),
            })
        );
    }

    #[test]
    fn reports_an_invalid_character_a_reference_introduces() {
        let source = "#[kaa]\nfn invalid(input: u8) -> u8 {\n    #[kaa::action(\"Record&#30;the run.\")]\n    let end = |input| { input };\n\n    |end| return end;\n}\n";

        assert_eq!(
            render_source(source, "invalid"),
            Err(RenderError::InvalidLabelCharacter {
                character: '\u{1e}',
                line: 3,
                column: 5,
                context: "block description".into(),
            })
        );
        // Escaping the ampersand keeps the reference literal, and valid.
        let escaped = source.replace("Record&#30;the", r"Record\\&#30;the");
        assert!(render_source(&escaped, "invalid").is_ok());
    }

    #[test]
    fn validates_raw_and_interpreted_stage_descriptions() {
        let source = r#"#[kaa]
fn invalid(go: u8) -> u8 {
    #[kaa::stage("Record&#30;the run.")]
    let finish = |go| {
        #[kaa::action("Forward the value.")]
        let finish = |go| go;
    };
    #[kaa::stage("Return the value.")]
    |finish| {
        |finish| return finish;
    };
}
"#;
        for (source, character) in [
            (source.to_owned(), '\u{1e}'),
            (source.replace("&#30;", r"\0"), '\0'),
        ] {
            assert_eq!(
                render_source(&source, "invalid"),
                Err(RenderError::InvalidLabelCharacter {
                    character,
                    line: 4,
                    column: 19,
                    context: "stage description".into(),
                })
            );
        }
        let escaped = source.replace("Record&#30;the", r"Record\\&#30;the");
        assert!(render_source(&escaped, "invalid").is_ok());
    }

    #[test]
    fn reports_an_invalid_question_branch_description() {
        let source = "#[kaa]\nfn invalid(condition: bool) -> u8 {\n    #[kaa::question(\"Choose\")]\n    #[kaa::yes(\"bad\\0branch\")]\n    #[kaa::no]\n    let (yes, no) = |condition| { condition };\n    #[kaa::action(\"Yes\")]\n    let end = |yes| { 1 };\n    #[kaa::action(\"No\")]\n    let end = |no| { 0 };\n    |end| return end;\n}\n";

        assert_eq!(
            render_source(source, "invalid"),
            Err(RenderError::InvalidLabelCharacter {
                character: '\0',
                line: 3,
                column: 5,
                context: "question branch 1 description".into(),
            })
        );
    }

    #[test]
    fn source_prefixes_preserve_the_diagram_and_label_error_locations() {
        const SOURCE: &str =
            "#[kaa]\nfn idéntity(value: u32) -> u32 {\n    |value| return value;\n}\n";
        const INVALID: &str = "#[kaa]\nfn invalid(input: u8) -> u8 {\n    #[kaa::action(\"bad\\0label\")]\n    let output = |input| input;\n    |output| return output;\n}\n";
        const PREFIXES: [(&str, usize); 4] = [
            ("", 0),
            ("\u{feff}", 0),
            ("#!/usr/bin/env rustx\n", 1),
            ("\u{feff}#!/usr/bin/env rustx\r\n", 1),
        ];

        let reference = render_source(SOURCE, "idéntity").expect("the plain source renders");
        assert!(reference.contains("idéntity"));
        assert!(reference.contains("value: u32"));
        assert!(reference.contains(">u32</tspan>"));
        for (prefix, _) in PREFIXES {
            assert_eq!(
                render_source(&format!("{prefix}{SOURCE}"), "idéntity"),
                Ok(reference.clone())
            );
        }
        assert_eq!(
            render_source(&format!("#![allow(dead_code)]\n{SOURCE}"), "idéntity"),
            Ok(reference)
        );

        let location = |source: &str| match render_source(source, "invalid") {
            Err(RenderError::InvalidLabelCharacter { line, column, .. }) => (line, column),
            other => panic!("expected an invalid label, got {other:?}"),
        };
        let (line, column) = location(INVALID);
        for (prefix, added_lines) in PREFIXES {
            assert_eq!(
                location(&format!("{prefix}{INVALID}")),
                (line + added_lines, column)
            );
        }
    }
}
