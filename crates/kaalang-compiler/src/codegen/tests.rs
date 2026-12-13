//! What `expand` emits for a flow, checked on the Rust it produces rather
//! than on the tokens it assembles.

use proc_macro2::Span;
use quote::{ToTokens, format_ident};
use syn::{Expr, ItemFn, Stmt, parse_quote, visit::Visit};

use crate::{expand, tests::fixture};

fn branching_matches(function: &ItemFn) -> usize {
    struct Count(usize);
    impl<'ast> Visit<'ast> for Count {
        fn visit_expr_match(&mut self, expression: &'ast syn::ExprMatch) {
            self.0 += usize::from(expression.arms.len() > 1);
            syn::visit::visit_expr_match(self, expression);
        }
    }
    let mut count = Count(0);
    count.visit_item_fn(function);
    count.0
}

#[test]
fn preserves_the_authored_function_signature() {
    let function: ItemFn = parse_quote! {
        pub const fn identity<T>(mut r#type: T, _: u8) -> T {
            |r#type| return r#type;
        }
    };
    let signature = function.sig.to_token_stream().to_string();

    let lowered = expand(function).expect("the flow expands");

    assert_eq!(lowered.sig.to_token_stream().to_string(), signature);
}

const UNCONSUMED: &str = "every kaalang action output must have a consumer";

/// A flow with stages whose first stage leaves `extra` without a consumer and
/// ends its last stage with `terminal`.
fn staged_with_an_unconsumed_output(terminal: &[syn::Stmt]) -> ItemFn {
    parse_quote! {
        fn measure(name: String) -> usize {
            #[kaa::action("Keep the name.")]
            let (count, text) = |name| ((), name);

            #[kaa::stage("Measure.")]
            let finish = |count| {
                #[kaa::action("Measure the name.")]
                let size = |&text| __kaalang_body_marker(text);

                #[kaa::action("Count one more.")]
                let extra = |size| size + 1;

                #[kaa::action("Hand the size over.")]
                let finish = |size| size;
            };

            #[kaa::stage("Finish.")]
            |finish| {
                #(#terminal)*
            };
        }
    }
}

#[test]
fn a_flow_with_an_unconsumed_output_lowers_under_its_error() {
    let enumerated: ItemFn = parse_quote! {
        fn measure(name: String) -> usize {
            #[kaa::action("Measure the name.")]
            let size = |name| __kaalang_body_marker(name);

            #[kaa::action("Count one more.")]
            let extra = |size| size + 1;

            |size| return size;
        }
    };
    let staged = staged_with_an_unconsumed_output(&[parse_quote!(|finish| return finish;)]);
    let mut factored =
        kaalang_testing::probes::flow(&kaalang_testing::probes::branching_with_work(8));
    factored.block.stmts.insert(
        0,
        parse_quote! {
            #[kaa::action("Count one more.")]
            let extra = __kaalang_body_marker();
        },
    );
    let (analysis, _) = crate::analyze_unconsumed(&factored, crate::analyze::Unconsumed::Report)
        .expect("the probe analyzes");
    assert!(analysis.executions.symbolic().is_some());

    for function in [enumerated, staged, factored] {
        let lowered = expand(function).expect("the flow lowers");
        let expansion = lowered.to_token_stream().to_string();
        assert!(expansion.contains(UNCONSUMED));
        assert!(expansion.contains("__kaalang_body_marker"));
    }
}

#[test]
fn an_unconsumed_output_is_reported_before_an_error_found_after_it() {
    let mut crossing = fixture(
        include_str!("../../../kaalang/tests/flow/wire/compile_fail/groups_cross_inside_a_case.rs"),
        "invalid",
    );
    crossing.block.stmts.insert(
        0,
        parse_quote! {
            #[kaa::action("Count one more.")]
            let extra = 1;
        },
    );
    let staged = staged_with_an_unconsumed_output(&[
        parse_quote! {
            #[kaa::action("Add what no block produces.")]
            let total = |finish, missing| finish + missing;
        },
        parse_quote!(|total| return total;),
    ]);

    for function in [crossing, staged] {
        let error = expand(function).err().expect("the flow is rejected");
        assert_eq!(error.to_string(), UNCONSUMED);
    }
}

#[test]
fn a_flow_without_a_return_does_not_lower() {
    let function: ItemFn = parse_quote! {
        fn measure(name: String) -> usize {
            #[kaa::action("Measure the name.")]
            let size = |name| name.len();
        }
    };

    assert_eq!(
        expand(function)
            .err()
            .expect("the flow is rejected")
            .to_string(),
        "this kaalang execution reaches the end of the flow without `return`"
    );
}

#[test]
fn emits_one_dispatcher_when_an_initial_transition_bypasses_a_join() {
    let function = fixture(
        include_str!("../../../kaalang/tests/flow/stage/prepared_initial_selection.rs"),
        "prepared_initial_selection",
    );
    let lowered = expand(function).expect("the flow expands");
    // The authored choice and the dispatcher each select once.
    assert_eq!(branching_matches(&lowered), 2);
}

#[test]
fn a_nested_early_return_needs_no_join_dispatch() {
    let function = fixture(
        include_str!("../../../kaalang/tests/flow/wire/nested_branch_passes_a_question_join.rs"),
        "nested_branch_passes_a_question_join",
    );
    let function = expand(function).expect("the flow expands");
    let expansion = function.to_token_stream().to_string();
    assert!(expansion.contains("return "));
    assert_eq!(branching_matches(&function), 0);
    assert!(!expansion.contains("Result"));
    assert!(!expansion.contains("Option"));
}

#[test]
fn emits_a_shared_consumer_body_once() {
    let function: ItemFn = parse_quote! {
        fn choose(condition: bool) -> u32 {
            #[kaa::question("Choose a value")]
            let (yes, no) = |condition| { condition };

            #[kaa::action("Build the yes value")]
            let selected = |yes| { 1 };

            #[kaa::action("Build the no value")]
            let selected = |no| { 2 };

            #[kaa::action("Use the selected value")]
            let end = |selected| { __kaalang_shared_marker(selected) };

            |end| return end;
        }
    };

    let function = expand(function).expect("the flow expands");
    let expansion = function.to_token_stream().to_string();
    assert_eq!(expansion.matches("__kaalang_shared_marker").count(), 1);
    assert_eq!(branching_matches(&function), 0);
    assert!(!expansion.contains("Result"));
    assert!(!expansion.contains("Option"));
}

#[test]
fn emits_each_body_once_across_a_question_join_chain() {
    let function: ItemFn = parse_quote! {
        fn and(a: bool, b: bool, c: bool) -> bool {
            #[kaa::question("a")]
            #[kaa::yes("Yes")]
            #[kaa::no("No")]
            let (check_b, false_result) = |a| a;

            #[kaa::question("b")]
            #[kaa::yes("Yes")]
            #[kaa::no("No")]
            let (check_c, false_result) = |check_b, b| b;

            #[kaa::question("c")]
            #[kaa::yes("Yes")]
            #[kaa::no("No")]
            let (true_result, false_result) = |check_c, c| c;

            #[kaa::action("Return true.")]
            let end = |true_result| __kaalang_true_marker(true);

            #[kaa::action("Return false.")]
            let end = |false_result| __kaalang_false_marker(false);

            |end| return end;
        }
    };

    let function = expand(function).expect("the flow expands");
    let expansion = function.to_token_stream().to_string();
    assert_eq!(expansion.matches("__kaalang_true_marker").count(), 1);
    assert_eq!(expansion.matches("__kaalang_false_marker").count(), 1);
}

#[test]
fn a_choice_dispatches_once_without_a_case_tag() {
    let function: ItemFn = parse_quote! {
        fn choose(input: Option<String>) -> usize {
            #[kaa::choice("Was text supplied?")]
            #[kaa::case("Text")]
            #[kaa::case("Absent")]
            let (text, absent) = |input| {
                match input {
                    Some(value) => value,
                    None => 0u8,
                }
            };

            #[kaa::action("Measure the text")]
            let selected = |text| { text.len() };

            #[kaa::action("Use the fallback")]
            let selected = |absent| { absent as usize };

            #[kaa::action("Finish")]
            let end = |selected| { __kaalang_shared_marker(selected) };

            |end| return end;
        }
    };
    let function = expand(function).expect("the flow expands");
    let expansion = function.to_token_stream().to_string();
    assert_eq!(branching_matches(&function), 1);
    assert!(!expansion.contains("Result"));
    assert_eq!(expansion.matches("__kaalang_shared_marker").count(), 1);
}

#[test]
fn emits_every_body_once_across_two_joins_and_a_nested_question() {
    let function: ItemFn = parse_quote! {
        fn route(value: u8, condition: bool) -> u8 {
            #[kaa::choice("Which group?")]
            #[kaa::case("First of the left group")]
            #[kaa::case("Second of the left group")]
            #[kaa::case("Terminal")]
            #[kaa::case("First of the right group")]
            #[kaa::case("Second of the right group")]
            let (a, b, done, c, d) = |value, &condition| {
                match value {
                    0 => (),
                    1 => (),
                    2 => (),
                    3 => (),
                    _ => (),
                }
            };

            #[kaa::action("Build the left value from a")]
            let left = |a| { 1 };

            #[kaa::action("Build the left value from b")]
            let left = |b| { 2 };

            #[kaa::action("Produce the terminal result")]
            let end = |done| { __kaalang_terminal_marker(3) };

            #[kaa::question("Refine the right group")]
            let (yes, no) = |c, condition| { condition };

            #[kaa::action("Build the right value on yes")]
            let right = |yes| { 4 };

            #[kaa::action("Build the right value on no")]
            let right = |no| { 5 };

            #[kaa::action("Build the right value from d")]
            let right = |d| { 6 };

            #[kaa::action("Use the left value")]
            let end = |left| { __kaalang_left_marker(left) };

            #[kaa::action("Use the right value")]
            let end = |right| { __kaalang_right_marker(right) };

            |end| return end;
        }
    };

    let function = expand(function).expect("the flow expands");
    let expansion = function.to_token_stream().to_string();
    for marker in [
        "__kaalang_terminal_marker",
        "__kaalang_left_marker",
        "__kaalang_right_marker",
    ] {
        assert_eq!(expansion.matches(marker).count(), 1, "{marker}");
    }
    // The choice's authored match is the only dispatch. Labels add no
    // routing value or type item that could shadow an authored one.
    assert_eq!(branching_matches(&function), 1);
    assert!(!expansion.contains("enum "));
    assert!(!expansion.contains("struct "));
    assert!(!expansion.contains("Result"));
    assert!(!expansion.contains("Option"));
}

#[test]
fn nested_partial_joins_emit_each_body_once_without_routing_values() {
    for (source, name) in [
        (
            include_str!("../../../kaalang/tests/flow/wire/const_partial_merge.rs"),
            "const_partial_merge",
        ),
        (
            include_str!(
                "../../../kaalang/tests/flow/capture/const_borrowed_input_partial_merge.rs"
            ),
            "const_borrowed_input_partial_merge",
        ),
        (
            include_str!("../../../kaalang/tests/flow/wire/nested_partial_merges.rs"),
            "nested_partial_merges",
        ),
    ] {
        let mut function = fixture(source, name);
        let is_const = function.sig.constness.is_some();
        let mut markers = Vec::new();
        for (index, statement) in function.block.stmts.iter_mut().enumerate() {
            let expression = match statement {
                Stmt::Local(local) => local.init.as_mut().unwrap().expr.as_mut(),
                Stmt::Expr(expression, _) => expression,
                _ => panic!("each fixture statement declares a block"),
            };
            if matches!(expression, Expr::Return(_)) {
                continue;
            }
            let Expr::Closure(closure) = expression else {
                panic!("each block has a closure initializer");
            };
            if matches!(closure.body.as_ref(), Expr::Return(_)) {
                continue;
            }
            if !matches!(closure.body.as_ref(), Expr::Block(_)) {
                let expression = &closure.body;
                closure.body = parse_quote!({ #expression });
            }
            let Expr::Block(body) = closure.body.as_mut() else {
                unreachable!("the body has been wrapped in a block");
            };
            let marker = format_ident!("__kaalang_body_marker_{index}");
            if let [Stmt::Expr(Expr::Match(selection), _)] = body.block.stmts.as_mut_slice() {
                // A choice still contains exactly its authored match.
                let scrutinee = &selection.expr;
                selection.expr = parse_quote!({ #marker(); #scrutinee });
            } else {
                body.block.stmts.insert(0, parse_quote!(#marker();));
            }
            markers.push(format!("{marker} ("));
        }
        let function = expand(function).expect("the flow expands");
        let expansion = function.to_token_stream().to_string();
        assert_eq!(branching_matches(&function), 1, "{name}");
        assert_eq!(expansion.contains("const fn"), is_const, "{name}");
        assert!(!expansion.contains("Result"), "{name}");
        assert!(!expansion.contains("Option"), "{name}");
        for marker in markers {
            assert_eq!(expansion.matches(&marker).count(), 1, "{name}: {marker}");
        }
    }
}

#[test]
fn conditional_stage_histories_preserve_constructor_order_and_dispatcher_rust() {
    fn enumerate(local: &mut crate::Analysis) {
        let (executions, _, merges, passes, _) =
            crate::analyze::flow(&local.flow, crate::analyze::Unconsumed::Reject)
                .expect("the reference analyzes");
        local.execution_plan = crate::plan::flow(&local.flow, &executions, &merges, passes);
        local.executions = crate::Executions::enumerated(executions);
    }
    for levels in [5, 6] {
        let function = kaalang_testing::probes::flow(
            &kaalang_testing::probes::staged_branching_with_work(levels),
        );
        let analysis = crate::analyze(&function).expect("the staged probe analyzes");
        let mut reference = analysis.clone();
        enumerate(&mut reference);
        for stage in &mut reference.stages {
            enumerate(&mut stage.analysis);
        }
        assert_eq!(
            crate::stage::visit_order(&analysis, &analysis.stages),
            crate::stage::visit_order(&reference, &reference.stages)
        );
        assert_eq!(
            super::stage::expand(function.clone(), &analysis, Span::mixed_site())
                .expect("the staged probe expands")
                .to_token_stream()
                .to_string(),
            super::stage::expand(function, &reference, Span::mixed_site())
                .expect("the reference expands")
                .to_token_stream()
                .to_string()
        );
    }
}
