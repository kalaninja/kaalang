//! Loads executable fixture flows from `crates/kaalang/tests`, keeping the
//! performance corpus in sync with flow fixtures and stress fixtures.

use std::{
    fmt, fs,
    path::{Path, PathBuf},
    sync::LazyLock,
};

use kaalang_compiler::{CfgSet, FlowItem};
use kaalang_model::SourceType;
use syn::ItemFn;

/// The cfg of `x86_64-unknown-linux-gnu` printed by rustc 1.99.1, plus `test`.
pub const TARGET_CFG: &str = include_str!("../../kaalang/tests/diagram-target.cfg");

/// The target used to compile and draw fixture source in the corpus.
pub static TARGET: LazyLock<CfgSet> =
    LazyLock::new(|| TARGET_CFG.parse().expect("the fixture target is a cfg set"));

fn fixture_flows(source: &str) -> syn::Result<Vec<FlowItem>> {
    let mut file = syn::parse_file(source)?;
    TARGET.configure(&mut file);
    Ok(kaalang_compiler::flows(&file.items))
}

#[derive(Clone, Copy)]
pub enum Suite {
    /// Flow fixtures outside the stress suite.
    Ordinary,
    /// Hand-written stress fixtures.
    Stress,
    All,
}

/// Selected fixture paths and source text in path order.
///
/// # Panics
///
/// Panics when the fixture tree is not where this crate expects it.
#[must_use]
pub fn files(suite: Suite) -> Vec<(PathBuf, String)> {
    let tests = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../kaalang/tests")
        .canonicalize()
        .expect("the fixture tree exists");
    let mut files = Vec::new();
    collect(&tests, suite, &mut files);
    files.sort_unstable();
    files
}

/// One diagram the fixture diagrams draw: a flow of a fixture, in one view.
pub struct Diagram {
    /// The flow's path within its file.
    pub path: String,
    pub source: String,
    /// The flow's position among its file's flows, as
    /// [`kaalang_compiler::flows`] lists them.
    pub position: usize,
    /// Whether the diagram draws each cycle as one node.
    pub collapse_cycles: bool,
}

impl fmt::Display for Diagram {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            formatter,
            "{} (collapsed={})",
            self.path, self.collapse_cycles
        )
    }
}

/// Every diagram the selected fixtures draw, each flow in its [`views`], in
/// declaration order for [`TARGET_CFG`].
///
/// # Panics
///
/// Panics when a fixture stops parsing.
#[must_use]
pub fn diagrams(suite: Suite) -> Vec<Diagram> {
    files(suite)
        .into_iter()
        .flat_map(|(path, source)| {
            let flows = fixture_flows(&source)
                .unwrap_or_else(|error| panic!("{}: {error}", path.display()));
            let views = views(&source);
            let mut diagrams = Vec::new();
            for (position, flow) in flows.into_iter().enumerate() {
                for &collapse_cycles in &views {
                    diagrams.push(Diagram {
                        path: flow.path.clone(),
                        source: source.clone(),
                        position,
                        collapse_cycles,
                    });
                }
            }
            diagrams
        })
        .collect()
}

/// The views a fixture's flows are drawn in: expanded, and collapsed too when
/// the fixture has a cycle.
#[must_use]
pub fn views(source: &str) -> Vec<bool> {
    std::iter::once(false)
        .chain(source.contains("#[kaa::cycle(").then_some(true))
        .collect()
}

/// Selected fixture flows in name order, with their stress-suite flag.
/// The `method` fixtures declare theirs in `impl` and `trait` blocks, which
/// [`kaalang_compiler::flows`] collects.
///
/// # Panics
///
/// Panics when a fixture stops parsing, as the renderer's corpus does.
#[must_use]
pub fn corpus(suite: Suite) -> Vec<(String, ItemFn, bool)> {
    let mut flows: Vec<(String, ItemFn, bool)> = files(suite)
        .iter()
        .flat_map(|(path, source)| {
            fixture_flows(source)
                .unwrap_or_else(|error| panic!("{}: {error}", path.display()))
                .into_iter()
                .map(|flow| {
                    let name = flow.function.sig.ident.to_string();
                    (name, flow.function, is_stress(path))
                })
        })
        .collect();
    flows.sort_by(|a, b| a.0.cmp(&b.0));
    flows
}

/// The flow named `name` in one fixture file's source.
///
/// # Panics
///
/// Panics when the source does not parse or declares no such flow.
#[must_use]
pub fn flow_named(source: &str, name: &str) -> ItemFn {
    fixture_flows(source)
        .expect("the fixture parses")
        .into_iter()
        .find(|flow| flow.path == name)
        .expect("the fixture declares the flow")
        .function
}

fn collect(directory: &Path, suite: Suite, files: &mut Vec<(PathBuf, String)>) {
    let entries = fs::read_dir(directory)
        .unwrap_or_else(|error| panic!("could not read {}: {error}", directory.display()));
    for entry in entries {
        let path = entry
            .unwrap_or_else(|error| {
                panic!(
                    "could not read an entry in {}: {error}",
                    directory.display()
                )
            })
            .path();
        if path.is_dir() {
            // A rejected program never builds, so it has nothing to measure.
            if path.file_name().is_some_and(|name| name == "compile_fail") {
                continue;
            }
            collect(&path, suite, files);
            continue;
        }
        if path.extension().is_none_or(|extension| extension != "rs") {
            continue;
        }
        let included = match suite {
            Suite::Ordinary => !is_stress(&path),
            Suite::Stress => is_stress(&path),
            Suite::All => true,
        };
        if !included {
            continue;
        }
        let source = fs::read_to_string(&path)
            .unwrap_or_else(|error| panic!("could not read {}: {error}", path.display()));
        files.push((path, source));
    }
}

/// Checks representative flow and fixture kinds within the selected corpus.
///
/// # Panics
///
/// Panics when the selected corpus has lost a kind of flow or its stress tier.
pub fn assert_corpus_shape(flows: &[(String, ItemFn, bool)], suite: Suite) {
    if !matches!(suite, Suite::Stress) {
        for expected in [
            "conditional_parameters",
            "destructure_singleton_tuple",
            "mutate_a_receiver",
            "doubled",
        ] {
            assert!(
                flows.iter().any(|(name, _, _)| name == expected),
                "the corpus lost {expected}"
            );
        }
    }
    if !matches!(suite, Suite::Ordinary) {
        assert!(
            flows.iter().any(|(_, _, stress)| *stress),
            "the fixture corpus lost its stress tier"
        );
    }
}

/// Whether a fixture belongs to the stress tier of the corpus.
fn is_stress(path: &Path) -> bool {
    path.ancestors()
        .any(|directory| directory.ends_with("tests/stress"))
}

/// The cards of the fixture diagram of `types[focus]`: the focus, then every
/// other type that names it bare, each with the positions of those
/// relationships, `Self` counting as a type's own name. The fixture diagrams
/// find incoming types in the focus's own file this way, in place of the
/// resolver of `cargo kaalang`.
///
/// # Panics
///
/// Panics when `focus` is not an index of `types`.
#[must_use]
pub fn type_cards(types: &[SourceType], focus: usize) -> Vec<(&SourceType, Vec<usize>)> {
    let name = &types[focus].name;
    let naming = |ty: &SourceType| -> Vec<usize> {
        (0..)
            .zip(&ty.relationships)
            .filter(|(_, relationship)| {
                let target = if relationship.to_self {
                    &ty.name
                } else {
                    &relationship.target
                };
                target == name
            })
            .map(|(position, _)| position)
            .collect()
    };
    let mut cards = vec![(&types[focus], naming(&types[focus]))];
    cards.extend(
        types
            .iter()
            .enumerate()
            .filter(|&(index, _)| index != focus)
            .map(|(_, ty)| (ty, naming(ty)))
            .filter(|(_, positions)| !positions.is_empty()),
    );
    cards
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_selected_suites_partition_the_complete_corpus() {
        let ordinary = corpus(Suite::Ordinary);
        let stress = corpus(Suite::Stress);
        assert_corpus_shape(&ordinary, Suite::Ordinary);
        assert_corpus_shape(&stress, Suite::Stress);
        assert!(ordinary.iter().all(|(_, _, stress)| !*stress));
        assert!(stress.iter().all(|(_, _, stress)| *stress));

        let mut split: Vec<_> = ordinary
            .into_iter()
            .chain(stress)
            .map(|(name, _, stress)| (name, stress))
            .collect();
        let mut all: Vec<_> = corpus(Suite::All)
            .into_iter()
            .map(|(name, _, stress)| (name, stress))
            .collect();
        split.sort_unstable();
        all.sort_unstable();
        assert_eq!(split, all);
    }
}
