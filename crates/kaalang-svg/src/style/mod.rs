//! The styles a diagram is drawn in. A style sets colors, lines with their
//! corners, dots, and arrowheads, never a font or a node's size: every text is
//! measured and every shape placed before a style applies.

mod blueprint;
mod cards;
mod classic;
mod rails;

/// One built-in style, with a palette for a light background and one for a
/// dark one.
#[derive(Debug)]
pub struct Style {
    /// The name a reader selects the style by.
    pub name: &'static str,
    /// How the style looks, in one line.
    pub summary: &'static str,
    pub(crate) light: Palette,
    pub(crate) dark: Palette,
    /// Every connection, a call's bars, and the lines between cards.
    pub(crate) wire_width: f64,
    pub(crate) wire_cap: &'static str,
    /// The connections straight below start or a stage entry, when they are
    /// drawn heavier than the others.
    pub(crate) main_width: Option<f64>,
    /// How far a line's corner is rounded.
    pub(crate) bend: f64,
    /// The size of an arrowhead.
    pub(crate) arrow: f64,
    pub(crate) outline_width: f64,
    /// Whether the part of a shape that tells its kind is painted, as the side
    /// points of a question.
    pub(crate) accents: bool,
    /// The corner radius of actions and calls.
    pub(crate) block_corner: i32,
    pub(crate) merge_radius: f64,
    /// The width of the ring in the ground's color around a merge.
    pub(crate) merge_ring: f64,
    pub(crate) boundary_width: f64,
    pub(crate) boundary_corner: i32,
    pub(crate) boundary_dash: Option<&'static str>,
    pub(crate) parameter_dash: Option<&'static str>,
    pub(crate) card_corner: i32,
    pub(crate) card_width: f64,
    pub(crate) focus_width: f64,
}

/// The colors of one style, by what they paint.
#[derive(Debug)]
pub(crate) struct Palette {
    pub(crate) canvas: &'static str,
    /// The squared paper behind the diagram.
    pub(crate) grid: Option<&'static str>,
    /// What nodes and cards cast.
    pub(crate) shadow: Option<&'static str>,
    pub(crate) text: &'static str,
    /// Secondary text: wire labels, a card's kind, field names, badges.
    pub(crate) muted: &'static str,
    pub(crate) wire: &'static str,
    pub(crate) back_edge: &'static str,
    /// The lines between stages.
    pub(crate) stage_rail: &'static str,
    /// A merge, and where a line leaves its tile.
    pub(crate) dot: &'static str,
    /// Start and end, with the text on them.
    pub(crate) terminal: Paint,
    pub(crate) terminal_text: &'static str,
    pub(crate) terminal_muted: &'static str,
    pub(crate) parameters: Paint,
    /// Actions and calls, whose accent paints a call's bars.
    pub(crate) action: Paint,
    pub(crate) question: Paint,
    /// Select, case, stage entry, and transition.
    pub(crate) choice: Paint,
    /// A collapsed cycle and the caps of a for cycle.
    pub(crate) cycle: Paint,
    pub(crate) loop_marker: &'static str,
    /// The fills of cycle boundaries, alternating as they nest, or none.
    pub(crate) regions: Option<[&'static str; 2]>,
    pub(crate) boundary: &'static str,
    /// The tab a boundary's caption stands on.
    pub(crate) caption_tab: Option<&'static str>,
    pub(crate) caption: &'static str,
    pub(crate) card: &'static str,
    pub(crate) card_line: &'static str,
    pub(crate) card_rule: &'static str,
    pub(crate) card_header: Option<&'static str>,
    pub(crate) groove: &'static str,
    pub(crate) focus_line: &'static str,
    /// The focus card's header, dark on a light palette and light on a dark
    /// one, with the text on it.
    pub(crate) focus_header: Option<FocusHeader>,
    pub(crate) markdown: Markdown,
}

/// How a shape is painted. The accent is its telling part and a stage's marker.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Paint {
    pub(crate) fill: &'static str,
    pub(crate) line: &'static str,
    pub(crate) accent: &'static str,
}

impl Paint {
    /// Outlined and accented in one `ink`.
    const fn inked(fill: &'static str, ink: &'static str) -> Self {
        Self {
            fill,
            line: ink,
            accent: ink,
        }
    }
}

#[derive(Debug)]
pub(crate) struct FocusHeader {
    pub(crate) fill: &'static str,
    pub(crate) text: &'static str,
    pub(crate) muted: &'static str,
}

/// The colors a description may select, legible on every fill of the palette
/// but the focus header's.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Markdown {
    pub(crate) red: &'static str,
    pub(crate) green: &'static str,
    pub(crate) blue: &'static str,
    pub(crate) purple: &'static str,
    pub(crate) muted: &'static str,
    pub(crate) highlight: &'static str,
}

const MARKDOWN_ON_LIGHT: Markdown = Markdown {
    red: "#b91c1c",
    green: "#166534",
    blue: "#1d4ed8",
    purple: "#6d28d9",
    muted: "#475569",
    highlight: "#fef08a",
};

const MARKDOWN_ON_DARK: Markdown = Markdown {
    red: "#ffb1b1",
    green: "#86efac",
    blue: "#a5ccff",
    purple: "#d0c2ff",
    muted: "#bcc8da",
    highlight: "#574800",
};

impl Style {
    /// Every style, the default first.
    pub const ALL: &'static [&'static Self] = &[
        &cards::STYLE,
        &rails::STYLE,
        &classic::STYLE,
        &blueprint::STYLE,
    ];

    #[must_use]
    pub fn named(name: &str) -> Option<&'static Self> {
        Self::ALL.iter().copied().find(|style| style.name == name)
    }
}

/// A style in one of its two palettes.
#[derive(Clone, Copy, Debug)]
pub struct Look {
    pub style: &'static Style,
    pub dark: bool,
}

impl Default for Look {
    fn default() -> Self {
        Self {
            style: Style::ALL[0],
            dark: false,
        }
    }
}

impl Look {
    pub(crate) const fn palette(self) -> &'static Palette {
        if self.dark {
            &self.style.dark
        } else {
            &self.style.light
        }
    }

    /// The Markdown colors for the focus card's header, which stands out
    /// against the palette: those of the other one.
    pub(crate) const fn header_markdown(self) -> &'static Markdown {
        &Self {
            dark: !self.dark,
            ..self
        }
        .palette()
        .markdown
    }

    /// How far a shape's outline runs past its geometry, in whole pixels.
    #[allow(clippy::cast_possible_truncation)] // Half of an outline a few pixels wide.
    pub(crate) fn overhang(self) -> i32 {
        (self.style.outline_width / 2.0) as i32
    }

    /// How deep a band at the edge of a shape reaches inside its geometry, to
    /// show `depth` pixels from the painted edge.
    pub(crate) fn band(self, depth: i32) -> i32 {
        depth - self.overhang()
    }

    /// What fills a cycle boundary with `outer` others around it, or none.
    pub(crate) fn region(self, outer: usize) -> Option<&'static str> {
        self.palette().regions.map(|fills| fills[outer % 2])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// WCAG relative luminance of an opaque `#rrggbb`.
    fn luminance(color: &str) -> f64 {
        let channel = |at: usize| {
            let value = f64::from(u8::from_str_radix(&color[at..at + 2], 16).unwrap()) / 255.0;
            if value <= 0.04045 {
                value / 12.92
            } else {
                ((value + 0.055) / 1.055).powf(2.4)
            }
        };
        assert_eq!(color.len(), 7, "{color} is opaque");
        0.0722f64.mul_add(
            channel(5),
            0.2126f64.mul_add(channel(1), 0.7152 * channel(3)),
        )
    }

    fn contrast(one: &str, other: &str) -> f64 {
        let (one, other) = (luminance(one), luminance(other));
        (one.max(other) + 0.05) / (one.min(other) + 0.05)
    }

    fn colors(markdown: &Markdown) -> [&'static str; 5] {
        let Markdown {
            red,
            green,
            blue,
            purple,
            muted,
            ..
        } = *markdown;
        [red, green, blue, purple, muted]
    }

    #[test]
    fn every_text_is_legible_on_every_fill_it_stands_on() {
        // WCAG AA for text of these sizes.
        const ENOUGH: f64 = 4.5;
        let mut faint = Vec::new();
        for &style in Style::ALL {
            for dark in [false, true] {
                let look = Look { style, dark };
                let palette = look.palette();
                let mut check = |text: &str, fill: &str| {
                    let contrast = contrast(text, fill);
                    if contrast < ENOUGH {
                        let name = style.name;
                        faint.push(format!(
                            "{name} dark={dark}: {text} on {fill}: {contrast:.2}"
                        ));
                    }
                };
                // Behind labels, and behind a card's text.
                let open = [palette.canvas, palette.card]
                    .into_iter()
                    .chain(palette.regions.into_iter().flatten())
                    .chain(palette.card_header);
                let nodes = [
                    palette.action.fill,
                    palette.question.fill,
                    palette.choice.fill,
                    palette.cycle.fill,
                ];
                for fill in open
                    .clone()
                    .chain(nodes)
                    .chain([palette.markdown.highlight])
                {
                    check(palette.text, fill);
                    for color in colors(&palette.markdown) {
                        check(color, fill);
                    }
                }
                for fill in open.chain([palette.parameters.fill]) {
                    check(palette.muted, fill);
                }
                check(palette.text, palette.parameters.fill);
                check(palette.terminal_text, palette.terminal.fill);
                check(palette.terminal_muted, palette.terminal.fill);
                let caption = palette.caption_tab.unwrap_or(palette.canvas);
                check(palette.caption, caption);
                check(palette.caption, palette.markdown.highlight);
                for color in colors(&palette.markdown) {
                    check(color, caption);
                }
                if let Some(header) = &palette.focus_header {
                    check(header.text, header.fill);
                    check(header.muted, header.fill);
                    let markdown = look.header_markdown();
                    check(header.text, markdown.highlight);
                    for color in colors(markdown) {
                        check(color, header.fill);
                    }
                }
            }
        }
        assert!(faint.is_empty(), "{}", faint.join("\n"));
    }

    #[test]
    fn a_style_is_found_by_its_name() {
        for &style in Style::ALL {
            assert_eq!(Style::named(style.name).unwrap().name, style.name);
        }
        assert!(Style::named("Cards").is_none());
    }
}
