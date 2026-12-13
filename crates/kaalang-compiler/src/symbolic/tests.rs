use std::path::Path;

use kaalang_testing::probes::{branching, branching_with_work, data_branching, flow};

use super::*;
use crate::codegen::Bindings;

#[allow(clippy::too_many_lines)] // Compares diagnostics, semantics, Rust and topology against the complete reference.
fn compare(function: &syn::ItemFn) -> bool {
    let Ok(mut parsed) = crate::parse::flow(function) else {
        let Ok(analysis) = crate::analyze(function) else {
            return false;
        };
        if analysis.stages.is_empty() {
            return false;
        }
        let mut compared = compare_flow(function, &analysis.flow, Some(&analysis));
        for stage in &analysis.stages {
            let mut local = *stage.analysis.clone();
            local.stages = analysis.stages.clone();
            compared |= compare_flow(function, &local.flow, Some(&local));
        }
        return compared;
    };
    if crate::scope::resolve(&mut parsed).is_err() || crate::resolve::flow(&parsed).is_err() {
        return false;
    }
    compare_flow(function, &parsed, None)
}

#[allow(clippy::too_many_lines)] // Compares all observable phases with the complete reference.
fn compare_flow(function: &syn::ItemFn, parsed: &Flow, existing: Option<&crate::Analysis>) -> bool {
    let ident = &function.sig.ident;
    let ordinary = crate::analyze::flow(parsed, Unconsumed::Reject);
    let symbolic = analyze(parsed, Unconsumed::Reject);
    match (ordinary, symbolic) {
        (Err(expected), Err(actual)) => {
            assert_eq!(actual.to_string(), expected.to_string(), "{ident}");
            // A reporting analysis finds the same error first, beside a whole
            // result or in place of it.
            let report = |reported: Result<Option<Error>>| {
                let whole = reported.is_ok();
                let first = reported.unwrap_or_else(Some);
                (whole, first.map(|error| error.to_string()))
            };
            let ordinary = crate::analyze::flow(parsed, Unconsumed::Report);
            let ordinary = report(ordinary.map(|result| result.4));
            let symbolic = report(analyze(parsed, Unconsumed::Report).map(|result| result.3));
            assert_eq!(ordinary.1, Some(expected.to_string()), "{ident}: reported");
            assert_eq!(symbolic, ordinary, "{ident}: reported");
        }
        (Err(error), Ok(_)) => panic!("{ident}: symbolic analysis accepted: {error}"),
        (Ok(_), Err(error)) => panic!("{ident}: symbolic analysis rejected: {error}"),
        (
            Ok((executions, expected_groups, expected_merges, passes, _)),
            Ok((symbolic, groups, merges, _)),
        ) => {
            assert_eq!(groups, expected_groups, "{ident}: groups");
            assert_eq!(merges, expected_merges, "{ident}: merges");
            assert_eq!(symbolic.len(), executions.len(), "{ident}: count");
            assert_eq!(symbolic.enumerate(), executions, "{ident}: executions");
            let mut availability = symbolic.clone();
            for name in parsed
                .flow_inputs
                .iter()
                .chain(parsed.blocks.iter().flat_map(|block| &block.outputs))
            {
                let expected = executions
                    .iter()
                    .filter(|execution| {
                        matches!(execution.outcome, ExecutionOutcome::Return { .. })
                    })
                    .all(|execution| crate::stage::available(parsed, execution, name));
                assert_eq!(
                    availability.available_on_completion(parsed, name),
                    expected,
                    "{ident}: common wire {name}"
                );
            }
            let reference_plan = crate::plan::flow(parsed, &executions, &merges, passes);
            let Some(mut compact) = existing.cloned().or_else(|| crate::analyze(function).ok())
            else {
                // Rejected outside its body, as by `#[kaa(arguments)]`: there is
                // no lowering to compare.
                return true;
            };
            let mut symbolic = symbolic;
            compact.execution_plan = symbolic.plan(parsed, &merges);
            compact.executions = crate::Executions::factored(symbolic.clone());
            let mut reference = compact.clone();
            reference.execution_plan = reference_plan;
            reference.executions = crate::Executions::enumerated(executions);
            let tokens = |analysis: &crate::Analysis| {
                crate::codegen::flow(
                    &analysis.flow,
                    &analysis.execution_plan,
                    &Bindings::new(analysis),
                )
                .to_string()
            };
            assert_eq!(tokens(&compact), tokens(&reference), "{ident}: Rust");
            let headers = (0..compact.flow.blocks.len())
                .filter(|&block| compact.flow.blocks[block].kind == crate::BlockKind::Cycle)
                .collect::<Vec<_>>();
            // No cycle collapsed, every one, then each alone.
            let views = [Vec::new(), headers.clone()]
                .into_iter()
                .chain(headers.iter().map(|&header| vec![header]));
            for view in views {
                let project = |analysis: &crate::Analysis| {
                    crate::project(analysis, &|block| {
                        view.iter().any(|&header| {
                            std::ptr::eq(block, &raw const analysis.flow.blocks[header])
                        })
                    })
                };
                let actual = project(&compact);
                let expected = project(&reference);
                assert_eq!(
                    actual.connections, expected.connections,
                    "{ident}: connections"
                );
                assert_eq!(actual.order, expected.order, "{ident}: order");
                assert_eq!(actual.vertices, expected.vertices, "{ident}: vertices");
                assert_eq!(
                    actual
                        .junctions
                        .iter()
                        .map(|junction| &junction.merges)
                        .collect::<Vec<_>>(),
                    expected
                        .junctions
                        .iter()
                        .map(|junction| &junction.merges)
                        .collect::<Vec<_>>(),
                    "{ident}: junctions"
                );
                assert_eq!(
                    actual.back_edges, expected.back_edges,
                    "{ident}: back edges"
                );
                let cycles = |topology: &crate::topology::Topology| {
                    topology
                        .cycles
                        .iter()
                        .map(|cycle| (cycle.header, cycle.tail, cycle.prefer_left))
                        .collect::<Vec<_>>()
                };
                assert_eq!(cycles(&actual), cycles(&expected), "{ident}: cycle tails");
            }
        }
    }
    true
}

#[test]
fn symbolic_analysis_matches_the_complete_fixture_corpus() {
    use kaalang_testing::corpus::{self, Suite};

    fn rejected(directory: &Path, compared: &mut usize) {
        for entry in std::fs::read_dir(directory).expect("the test tree exists") {
            let path = entry.expect("the directory entry exists").path();
            if path.is_dir() {
                rejected(&path, compared);
            } else if path.extension().is_some_and(|extension| extension == "rs")
                && path
                    .components()
                    .any(|part| part.as_os_str() == "compile_fail")
            {
                let source = std::fs::read_to_string(&path).expect("the fixture is readable");
                if let Ok(file) = syn::parse_file(&source) {
                    for flow in crate::flows(&file.items) {
                        *compared += usize::from(compare(&flow.function));
                    }
                }
            }
        }
    }
    let mut compared = 0;
    for (_, function, _) in corpus::corpus(Suite::All) {
        compared += usize::from(compare(&function));
    }
    rejected(
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("../kaalang/tests"),
        &mut compared,
    );
    assert!(
        compared > 100,
        "{compared} comparisons lost fixture coverage"
    );
}

#[test]
fn symbolic_analysis_matches_all_generated_combinations() {
    for levels in 4..=8 {
        for source in [
            branching(levels),
            data_branching(levels),
            branching_with_work(levels),
        ] {
            assert!(compare(&flow(&source)));
        }
    }
    assert!(compare(&flow(&data_branching(12))));
}

/// Compares both paths on every flow in `sources`. Most generated shapes are
/// one bare function; a few are whole fixture files.
fn compare_generated(sources: &[String]) {
    let functions = sources
        .iter()
        .flat_map(|source| match syn::parse_str::<syn::ItemFn>(source) {
            Ok(function) => vec![function],
            Err(_) => crate::flows(&syn::parse_file(source).expect("the shape parses").items)
                .into_iter()
                .map(|flow| flow.function)
                .collect(),
        })
        .collect::<Vec<_>>();
    let compared = functions
        .iter()
        .filter(|function| compare(function))
        .count();
    assert_eq!(
        compared,
        functions.len(),
        "every generated shape reaches analysis"
    );
}

#[test]
fn symbolic_analysis_matches_the_generated_variants() {
    use kaalang_testing::shapes;

    let mut sources = shapes::bypassed_cycles();
    sources.extend(shapes::question_shapes());
    sources.extend(shapes::alternative_bodies(2..=4));
    sources.extend(shapes::staged_shapes());
    sources.push(shapes::FOUR_LANES.to_owned());
    compare_generated(&sources);
}

/// The bulk of the generated cycle shapes.
#[test]
#[ignore = "exhaustive; run it with `just rust test-exhaustive`"]
fn symbolic_analysis_matches_every_generated_cycle_shape() {
    compare_generated(&kaalang_testing::shapes::cycle_shapes());
}

#[test]
fn arbitrary_branch_work_and_captures_preserve_rejection_priority() {
    let function = flow(&branching_with_work(4));
    for position in 0..function.block.stmts.len() - 1 {
        let mut reordered = function.clone();
        reordered.block.stmts.swap(position, position + 1);
        compare(&reordered);
        let mut removed = function.clone();
        removed.block.stmts.remove(position);
        compare(&removed);
    }
    let nested = branching_with_work(4).replace(
        "let data_0_0 = |case_0_0, &prepared, &config| *prepared + *config;",
        "let (nested_yes, nested_no) = |case_0_0, &config| *config > 1;\n    #[kaa::action(\"Nested yes.\")]\n    let data_0_0 = |nested_yes, &prepared, &config| *prepared + *config;\n    #[kaa::action(\"Nested no.\")]\n    let data_0_0 = |nested_no, &prepared, &config| *prepared + *config + 1;"
    ).replace("#[kaa::action(\"Prepare branch 0/0.\")]", "#[kaa::question(\"Nested work?\")]");
    assert!(compare(&flow(&nested)));
}

#[test]
fn transitive_dependencies_can_require_more_than_two_changed_answers() {
    let mut body = String::from("#[kaa] fn conditional(flag: bool, seed: usize) -> usize {\n");
    let mut previous = "seed".to_owned();
    for level in 0..6 {
        use std::fmt::Write;
        writeln!(body, "#[kaa::question(\"Keep the earlier value?\")] let (reset_{level}, keep_{level}) = |&flag| *flag;\n#[kaa::action(\"Reset.\")] let step_{level} = |reset_{level}, &seed| *seed;\n#[kaa::action(\"Keep.\")] let step_{level} = |keep_{level}, &{previous}| *{previous} + 1;").expect("the source is writable");
        previous = format!("step_{level}");
    }
    body.push_str("|step_5| return step_5; }");
    assert!(compare(&flow(&body)));
}

#[test]
fn the_symbolic_verifier_rejects_a_join_dropping_its_binding() {
    let function = flow(&data_branching(4));
    let mut parsed = crate::parse::flow(&function).expect("the probe parses");
    crate::scope::resolve(&mut parsed).expect("the probe resolves");
    crate::resolve::flow(&parsed).expect("the probe validates its names");
    let (mut symbolic, _, merges, _) =
        analyze(&parsed, Unconsumed::Reject).expect("the probe analyzes");
    let mut plan = symbolic.plan(&parsed, &merges);
    let crate::ExecutionPlan::End { body, .. } = &mut plan else {
        unreachable!()
    };
    let crate::ExecutionPlan::Question { joins, .. } = body.as_mut() else {
        unreachable!()
    };
    joins[0].wires.clear();
    assert!(!symbolic.verify(&parsed, &plan, &merges));
}

#[test]
fn cycles_and_stage_boundaries_match_complete_histories() {
    for levels in 1..=5 {
        for source in [
            kaalang_testing::probes::cyclic_branching_with_work(levels),
            kaalang_testing::probes::staged_branching_with_work(levels),
        ] {
            let function = flow(&source);
            crate::analyze(&function)
                .unwrap_or_else(|error| panic!("{}: {error}\n{source}", function.sig.ident));
            assert!(compare(&function));
        }
    }
    for (_, source, _) in kaalang_testing::probes::accepted() {
        assert!(compare(&flow(&source)));
    }
}

#[test]
fn independent_nested_for_cycles_match_complete_histories() {
    for (source, name) in [
        (
            include_str!("../../../kaalang/tests/flow/cycle/for_independent_ranges.rs"),
            "for_independent_ranges",
        ),
        (
            include_str!("../../../kaalang/tests/flow/cycle/for_inside_loop_inside_for.rs"),
            "for_inside_loop_inside_for",
        ),
    ] {
        let function = crate::tests::fixture(source, name);
        crate::analyze(&function).expect("independent nested ranges analyze");
        assert!(compare(&function));
    }
}

#[test]
fn nested_cycle_frames_and_rejected_body_mutations_match_the_reference() {
    fn body(function: &mut syn::ItemFn) -> &mut syn::Block {
        let syn::Stmt::Local(local) = &mut function.block.stmts[0] else {
            panic!("the cycle is a binding")
        };
        let syn::Expr::Closure(closure) = local
            .init
            .as_mut()
            .expect("the cycle has a closure")
            .expr
            .as_mut()
        else {
            panic!("the cycle is a closure")
        };
        let syn::Expr::Loop(body) = closure.body.as_mut() else {
            panic!("the cycle has a loop body")
        };
        &mut body.body
    }
    let source = kaalang_testing::probes::cyclic_branching_with_work(3);
    let nested = source
        .replace(
            "let (left, right) = || loop {",
            "let (left, right) = || loop { #[kaa::cycle(\"Inner work.\")] let (left, right) = || loop {",
        )
        .replace(
            "\n};\n#[kaa::action(\"Use the left result.\")]",
            "\n};\n};\n#[kaa::action(\"Use the left result.\")]",
        );
    assert!(compare(&flow(&nested)));
    let mut function = flow(&source);
    let original = body(&mut function).clone();
    for position in 0..original.stmts.len() - 1 {
        for remove in [false, true] {
            let mut changed = original.clone();
            if remove {
                changed.stmts.remove(position);
            } else {
                changed.stmts.swap(position, position + 1);
            }
            let mut mutated = function.clone();
            *body(&mut mutated) = changed;
            compare(&mutated);
        }
    }
}

#[test]
fn the_symbolic_verifier_rejects_exporting_to_an_inactive_cycle() {
    fn change(plan: &mut crate::ExecutionPlan) {
        use crate::ExecutionPlan;
        match plan {
            ExecutionPlan::Export { target, .. } => *target = usize::MAX,
            ExecutionPlan::End { body, .. } | ExecutionPlan::Cycle { body, .. } => change(body),
            ExecutionPlan::Action { next, .. } | ExecutionPlan::Call { next, .. } => change(next),
            ExecutionPlan::Question {
                branches, joins, ..
            }
            | ExecutionPlan::Choice {
                branches, joins, ..
            } => {
                for branch in branches {
                    change(branch);
                }
                for join in joins {
                    change(&mut join.next);
                }
            }
            ExecutionPlan::Return { .. }
            | ExecutionPlan::Continue { .. }
            | ExecutionPlan::Yield { .. } => {}
        }
    }
    let function = flow(&kaalang_testing::probes::cyclic_branching_with_work(5));
    let analysis = crate::analyze(&function).expect("the probe analyzes");
    let mut symbolic = analysis
        .executions
        .symbolic()
        .expect("the probe is factored")
        .clone();
    let mut plan = analysis.execution_plan.clone();
    change(&mut plan);
    assert!(!symbolic.verify(&analysis.flow, &plan, &analysis.merges));
}
