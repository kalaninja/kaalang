use std::{num::NonZeroUsize, path::PathBuf};

use clap::{ArgGroup, builder::NonEmptyStringValueParser};
use kaalang_compiler::{SourceError, SourceFile};
use kaalang_svg::RenderError;
use syn::ext::IdentExt;

use crate::{datatype, output, workspace};

#[derive(clap::Args)]
#[command(group(ArgGroup::new("item").required(true).args(["flow", "type"])))]
pub(super) struct Diagram {
    /// Package to take the flow or type from
    #[arg(short, long)]
    package: Option<String>,
    /// Rust path of the flow from its crate root
    #[arg(long, value_parser = NonEmptyStringValueParser::new())]
    flow: Option<String>,
    /// Rust path of the type from its crate root
    #[arg(long = "type", id = "type", value_name = "TYPE", value_parser = NonEmptyStringValueParser::new())]
    ty: Option<String>,
    #[arg(
        short,
        long,
        help = "Output path [default: ./NAME.svg after the path's last segment, or ./NAME_collapsed.svg with --collapse-cycles]"
    )]
    output: Option<PathBuf>,
    /// Draw each cycle as one described node
    #[arg(long, conflicts_with = "type")]
    collapse_cycles: bool,
    /// Incoming types to a row [default: as many as fit a Full HD screen]
    #[arg(long, conflicts_with = "flow")]
    columns: Option<NonZeroUsize>,
    /// Multiply the SVG's displayed width and height; the drawing keeps its units
    #[arg(long, value_parser = positive_scale, allow_negative_numbers = true)]
    scale: Option<f64>,
    #[command(flatten)]
    target: workspace::TargetOptions,
}

impl Diagram {
    /// Renders the flow or type and prints the written path.
    pub(super) fn run(self) -> Result<(), String> {
        let package = self.package.as_deref();
        let crates = workspace::crates(package, &self.target)?;
        let (path, svg) = match (&self.flow, &self.ty) {
            (Some(flow), _) => (flow, self.flow(flow, &crates)?),
            (None, Some(ty)) => {
                let options = kaalang_svg::TypeOptions {
                    columns: self.columns,
                };
                (ty, datatype::draw(&crates, ty, package, options)?)
            }
            (None, None) => unreachable!("clap requires --flow or --type"),
        };
        let svg = match self.scale {
            Some(scale) => kaalang_svg::scale_svg(&svg, scale)
                .ok_or_else(|| "--scale makes the diagram too large".to_owned())?,
            None => svg,
        };
        // The last segment's name, without its generic arguments or `r#`. The
        // path rendered, so it parses.
        let name = syn::parse_str::<syn::TypePath>(path)
            .ok()
            .and_then(|parsed| parsed.path.segments.last().map(|last| last.ident.unraw()))
            .map_or_else(|| path.clone(), |name| name.to_string());
        let output = self.output.unwrap_or_else(|| {
            PathBuf::from(if self.collapse_cycles {
                format!("{name}_collapsed.svg")
            } else {
                format!("{name}.svg")
            })
        });
        let sources = crates
            .iter()
            .flat_map(|compiled| &compiled.sources)
            .map(PathBuf::as_path);
        output::write(&output, &svg, sources)
            .map_err(|error| format!("could not write `{}`: {error}", output.display()))?;

        println!("{}", output.display());
        Ok(())
    }

    /// Renders the flow at `path` in its declaring crate's configuration.
    fn flow(&self, path: &str, crates: &[workspace::Crate]) -> Result<String, String> {
        let found = workspace::find(crates, path, self.package.as_deref())?;
        let located = |error: &dyn std::fmt::Display| format!("{}: {error}", found.file.display());
        // The file and the renderer know only the path within the file.
        let flow = SourceFile::parse(found.source, found.cfg)
            .and_then(|file| file.flow(found.position, &|_| self.collapse_cycles))
            .map_err(|mut error| {
                if let SourceError::InvalidFlow { name, .. } = &mut error {
                    path.clone_into(name);
                }
                located(&error)
            })?;
        let (svg, _) = kaalang_svg::render_flow(flow).map_err(|mut error| {
            if let RenderError::UnroutableTopology { name, .. } = &mut error {
                path.clone_into(name);
            }
            located(&error)
        })?;
        Ok(svg)
    }
}

/// A positive finite number, as `--scale` takes.
fn positive_scale(text: &str) -> Result<f64, String> {
    match text.parse::<f64>() {
        Ok(scale) if scale.is_finite() && scale > 0.0 => Ok(scale),
        _ => Err("expected a positive number".to_owned()),
    }
}

#[cfg(test)]
mod tests {
    use clap::Parser;

    use crate::Cli;

    #[test]
    fn rejects_a_repeated_collapse_cycles_flag() {
        let line = "cargo-kaalang diagram --flow decide --collapse-cycles --collapse-cycles";
        assert!(Cli::try_parse_from(line.split_whitespace()).is_err());
    }

    #[test]
    fn takes_only_a_positive_finite_scale() {
        let line = |scale: &str| format!("cargo-kaalang diagram --flow decide --scale={scale}");
        assert!(Cli::try_parse_from(line("1.5").split_whitespace()).is_ok());
        for scale in ["0", "-1", "NaN", "inf", "two"] {
            assert!(
                Cli::try_parse_from(line(scale).split_whitespace()).is_err(),
                "{scale}"
            );
        }
    }

    #[test]
    fn a_separate_negative_scale_fails_as_not_positive() {
        let line = "cargo-kaalang diagram --flow decide --scale -1";
        let error = Cli::try_parse_from(line.split_whitespace())
            .err()
            .expect("the scale is negative");
        assert_eq!(error.kind(), clap::error::ErrorKind::ValueValidation);
    }

    #[test]
    fn rejects_an_empty_flow_name() {
        let line = "cargo-kaalang diagram --flow=";
        assert!(Cli::try_parse_from(line.split_whitespace()).is_err());
    }

    #[test]
    fn takes_exactly_one_of_flow_and_type() {
        for line in [
            "cargo-kaalang diagram",
            "cargo-kaalang diagram --flow decide --type Member",
            "cargo-kaalang diagram --type=",
        ] {
            assert!(
                Cli::try_parse_from(line.split_whitespace()).is_err(),
                "{line}"
            );
        }
        assert!(
            Cli::try_parse_from("cargo-kaalang diagram --type Member".split_whitespace()).is_ok()
        );
    }

    #[test]
    fn takes_a_positive_column_count_with_a_type_only() {
        for line in [
            "cargo-kaalang diagram --type Member --columns 0",
            "cargo-kaalang diagram --flow decide --columns 2",
        ] {
            assert!(
                Cli::try_parse_from(line.split_whitespace()).is_err(),
                "{line}"
            );
        }
        let line = "cargo-kaalang diagram --type Member --columns 3";
        assert!(Cli::try_parse_from(line.split_whitespace()).is_ok());
    }

    #[test]
    fn rejects_collapse_cycles_with_a_type() {
        let line = "cargo-kaalang diagram --type Member --collapse-cycles";
        assert!(Cli::try_parse_from(line.split_whitespace()).is_err());
    }
}
