use kaalang_model::{
    SemanticModel,
    topology::{Connection, Destination, ExitId, NodeId, NodeKind, Source, Vertex},
};

use super::{Captions, derive};
use crate::text::RichText;

fn read(source: &str) -> (SemanticModel, Captions) {
    let function = kaalang_testing::function(source).expect("the flow parses");
    let model = kaalang_compiler::build(&function).expect("the flow is valid");
    let captions = derive(&model, "example", "u8");
    (model, captions)
}

#[test]
fn internal_looking_names_keep_their_for_cycle_labels() {
    let (model, captions) = read(
        r#"
        fn example() {
            #[kaa::cycle("Visit every item.")]
            let __kaalang_unnamed_done = for __kaalang_unnamed_item in 0..3 {
                #[kaa::action("Use the item.")]
                |__kaalang_unnamed_item| drop(__kaalang_unnamed_item);
            };
            |__kaalang_unnamed_done| return;
        }
        "#,
    );
    assert_eq!(captions.cycle_outputs(0), "__kaalang_unnamed_done");
    let caps = model.topology.cycle_boundaries[0].caps.unwrap();
    assert_eq!(
        captions.handover(ExitId::of(caps.top)),
        ["__kaalang_unnamed_item"]
    );
    assert_eq!(
        captions.handover(ExitId::of(caps.bottom)),
        ["__kaalang_unnamed_done"]
    );
}

/// One flow of an authored fixture file. The start and return type only caption
/// start and end, which no test here reads.
fn fixture(source: &str, flow: &str) -> (SemanticModel, Captions) {
    let model = crate::read_path(source, flow, false)
        .unwrap_or_else(|error| panic!("{error}"))
        .model;
    let captions = derive(&model, "example", "u8");
    (model, captions)
}

#[test]
fn stage_cycle_inputs_keep_outer_mutability_but_not_the_initial_entry_mutability() {
    let function = kaalang_testing::function(
        r#"
        fn example(mut parameter: u8, mut entry: ()) -> (u8, u8) {
            #[kaa::action("Prepare shared storage.")]
            let mut prepared = || 0;
            #[kaa::stage("Finish.")]
            |entry| {
                #[kaa::cycle("Adjust shared storage.")]
                let done = |entry| loop {
                    #[kaa::action("Increment both values.")]
                    let done = |&mut parameter, &mut prepared| {
                        *parameter += 1;
                        *prepared += 1;
                    };
                };
                |done, parameter, prepared| return (parameter, prepared);
            };
        }
        "#,
    )
    .unwrap();
    for collapsed in [false, true] {
        let model = kaalang_compiler::build_with_options(&function, &|_| collapsed).unwrap();
        let captions =
            super::derive_stage(&model.stages[0], &model, Some(0), "example", "(u8, u8)");
        if collapsed {
            assert_eq!(
                captions.capture(NodeId::Block(0)),
                ["entry", "mut parameter", "mut prepared"]
            );
        } else {
            assert_eq!(
                captions.cycle_inputs(0),
                "entry, mut parameter, mut prepared"
            );
        }
    }
}

#[test]
fn labels_belong_to_exits_and_nodes_including_unused_names() {
    let (model, captions) = read(
        r#"
        fn example(r#type: u8, _spare: u8, _: u8) -> u8 {
            #[kaa::choice("Pick a case.")]
            #[kaa::case("Near.")]
            #[kaa::case("Far.")]
            let (near, far) = |r#type| { match r#type { 0 => 1, _ => 2 } };
            #[kaa::action("Split the near value.")]
            let (width, depth, _unused) = |near| { (near, near, ()) };
            #[kaa::action("Use both dimensions.")]
            let end = |&width, depth| { *width + depth };
            #[kaa::action("Use the far value.")]
            let end = |far| { far };

            |end| return end;
        }
    "#,
    );
    assert_eq!(captions.capture(NodeId::Block(0)), ["type"]);
    assert_eq!(
        captions.handover(ExitId::of(NodeId::Block(1))),
        ["width", "depth", "_unused"]
    );
    assert_eq!(captions.capture(NodeId::Block(2)), ["&width", "depth"]);
    let distributor = ExitId::of(NodeId::Block(0));
    assert_eq!(captions.handover(distributor), Vec::<String>::new());
    for (branch, name) in ["near", "far"].into_iter().enumerate() {
        let case = NodeId::Case { choice: 0, branch };
        assert_eq!(captions.capture_label(case), Vec::<String>::new());
        assert_eq!(captions.handover(ExitId::of(case)), [name]);
        assert_eq!(
            captions.label(case).as_ref(),
            if branch == 0 { "Near." } else { "Far." }
        );
        // The distributor is the fan-out this projection actually produces:
        // both displayed lists are empty and therefore equal, but the hand-over rules
        // still keep the two ends apart because the exit has two connections.
        assert!(!captions.shares_label(
            &model.topology,
            &Connection {
                source: Source::Exit(distributor),
                destination: Destination::Node(case),
            }
        ));
    }
    assert_eq!(captions.label(NodeId::Block(0)).as_ref(), "Pick a case.");
    assert_eq!(captions.label(NodeId::Start).as_ref(), "example");
    assert_eq!(captions.label(NodeId::Block(5)).as_ref(), "u8");
    assert_eq!(captions.capture(NodeId::Block(5)), ["end"]);
}

#[test]
fn end_names_the_transferred_value_instead_of_all_return_captures() {
    for (source, expected) in [
        (
            r#"
            fn example(value: u8) -> u8 {
                #[kaa::action("Keep a guard alive through return.")]
                let guard = || ();
                |value, guard| return value;
            }
            "#,
            &["value"][..],
        ),
        (
            r"
            fn example(left: u8, right: u8) -> (u8, u8) {
                |left, right| return (left, right);
            }
            ",
            &["left", "right"][..],
        ),
        (
            r"
            fn example(value: u8) -> (u8,) {
                |value| return (value,);
            }
            ",
            &["value"][..],
        ),
        (
            r"
            fn example(value: (u8, u8)) -> (u8, u8) {
                |value| return value;
            }
            ",
            &["value"][..],
        ),
        (
            r"
            fn example(value: u8) -> u8 {
                |value| return (value);
            }
            ",
            &["value"][..],
        ),
        (
            r"
            fn example() {
                return ();
            }
            ",
            &["()"][..],
        ),
    ] {
        let (model, captions) = read(source);
        let end = model
            .topology
            .nodes
            .iter()
            .find(|node| node.kind == kaalang_model::topology::NodeKind::End)
            .expect("the flow returns")
            .id;
        assert_eq!(captions.capture(end), expected);
        assert!(model.topology.junctions.is_empty());
        assert_eq!(model.topology.incoming(Vertex::Node(end)).count(), 1);
    }
}

#[test]
fn a_tuple_return_shares_the_producers_ordered_wire_label() {
    let (model, captions) = read(
        r#"
        fn example(value: u8) -> (u8, u8) {
            #[kaa::action("Split the value.")]
            let (left, right) = |value| (value, value);

            |left, right| return (left, right);
        }
        "#,
    );
    let connection = model
        .topology
        .connections
        .iter()
        .find(|connection| connection.source == Source::Exit(ExitId::of(NodeId::Block(0))))
        .expect("the action leads to end");
    assert!(captions.shares_label(&model.topology, connection));
}

#[test]
fn adjacent_labels_share_only_identical_ordered_captures() {
    for (outputs, capture, shared) in [
        ("first, second", "first, second", true),
        ("first, second", "second, first", false),
        ("first, second", "&first, second", false),
        ("first, second", "mut first, second", false),
        ("mut first, second", "&mut first, second", false),
        ("mut first, second", "mut first, second", true),
        ("mut first, second", "first, second", false),
    ] {
        let (model, captions) = read(&format!(
            r#"
            fn example() -> u8 {{
                #[kaa::action("Prepare two values.")]
                let ({outputs}) = || {{ (1, 2) }};
                #[kaa::action("Use both values.")]
                let end = |{capture}| {{ 3 }};

                |end| return end;
            }}
        "#
        ));
        assert_eq!(captions.capture(NodeId::Block(0)), Vec::<String>::new());
        assert_eq!(
            captions.handover(ExitId::of(NodeId::Block(0))),
            outputs.split(", ").collect::<Vec<_>>()
        );
        assert_eq!(captions.capture_label(NodeId::Block(0)), ["()"]);
        assert_eq!(
            captions.capture(NodeId::Block(1)),
            capture.split(", ").collect::<Vec<_>>()
        );
        assert_eq!(
            captions.shares_label(
                &model.topology,
                &Connection {
                    source: Source::Exit(ExitId::of(NodeId::Block(0))),
                    destination: Destination::Node(NodeId::Block(1)),
                }
            ),
            shared
        );
    }
}

#[test]
fn a_branch_local_block_before_a_merge_invents_no_label() {
    let (_, captions) = fixture(
        include_str!("../../../../kaalang/tests/flow/wire/local_work_before_a_wire_merge.rs"),
        "local_work_before_a_wire_merge",
    );
    let note = NodeId::Block(3);
    assert_eq!(captions.junction_wires(0), ["selected", "noted"]);
    assert_eq!(captions.capture(note), ["local_note", "&order"]);
    assert_eq!(captions.handover(ExitId::of(note)), ["noted"]);
    assert_eq!(captions.capture(NodeId::Block(4)), ["selected", "&order"]);
}

#[test]
fn mutable_alternatives_keep_the_same_label_across_block_kinds_and_the_merge() {
    let source =
        include_str!("../../../../kaalang/tests/flow/capture/mutate_merged_branch_outputs.rs");
    let (_, captions) = fixture(source, "mutate_merged_branch_outputs");
    for exit in [
        ExitId {
            node: NodeId::Block(0),
            branch: Some(0),
        },
        ExitId::of(NodeId::Case {
            choice: 1,
            branch: 0,
        }),
        ExitId::of(NodeId::Block(2)),
    ] {
        assert_eq!(captions.handover(exit), ["mut selected"]);
    }
    assert_eq!(captions.junction_wires(0), ["mut selected"]);
}

#[test]
fn a_question_branch_description_replaces_its_output_label() {
    let source = include_str!("../../../../kaalang/tests/flow/question/run_question.rs")
        .replace(r#"#[kaa::no("The condition is false.")]"#, "#[kaa::no]")
        .replace("The condition is true.", "Go ahead.");
    let (_, captions) = fixture(&source, "run_question");
    let no = ExitId {
        node: NodeId::Block(0),
        branch: Some(0),
    };
    let yes = ExitId {
        node: NodeId::Block(0),
        branch: Some(1),
    };
    assert_eq!(
        captions.branch_description(yes).map(RichText::as_ref),
        Some("Go ahead.")
    );
    assert!(captions.branch_description(no).is_none());
    // The hand-over is still recorded; the description replaces it at drawing
    // time rather than removing it.
    assert_eq!(captions.handover(yes), ["yes"]);
    assert_eq!(captions.handover(no), ["no"]);
}

#[test]
fn start_hands_over_no_label() {
    let (model, captions) = read(
        r#"fn example(value: u8) -> u8 {
            #[kaa::action("Double the value.")]
            let end = |value| value * 2;

            |end| return end;
        }"#,
    );
    assert_eq!(
        captions.handover(ExitId::of(NodeId::Start)),
        Vec::<String>::new()
    );
    assert_eq!(captions.capture_label(NodeId::Block(0)), ["value"]);
    let entry = &model.topology.connections[0];
    assert_eq!(entry.source, Source::Exit(ExitId::of(NodeId::Start)));
    assert!(!captions.shares_label(&model.topology, entry));
}

/// A question whose answers are described, or not, followed by a block that
/// captures its yes answer and a value, and one that captures only its no answer.
fn answered(answers: &str) -> Captions {
    read(&format!(
        "fn example(ready: bool, value: u8) -> u8 {{
            #[kaa::question(\"Is it ready?\")]
            {answers}
            let (go, wait) = |ready| ready;

            #[kaa::action(\"Use the value.\")]
            let end = |go, value| value;

            #[kaa::action(\"Use zero.\")]
            let end = |wait| 0;

            |end| return end;
        }}"
    ))
    .1
}

#[test]
fn a_described_answer_is_named_in_no_capture_label() {
    let captions = answered(r#"#[kaa::yes("YES")] #[kaa::no("NO")]"#);
    assert_eq!(captions.capture(NodeId::Block(1)), ["go", "value"]);
    assert_eq!(captions.capture_label(NodeId::Block(1)), ["value"]);
}

#[test]
fn an_undescribed_answer_keeps_its_name_in_capture_labels() {
    let captions = answered("");
    assert_eq!(captions.capture_label(NodeId::Block(1)), ["go", "value"]);
}

#[test]
fn a_block_capturing_only_described_answers_has_no_capture_label() {
    let captions = answered(r#"#[kaa::yes("YES")] #[kaa::no("NO")]"#);
    assert_eq!(
        captions.capture_label(NodeId::Block(2)),
        Vec::<String>::new()
    );
}

#[test]
fn a_capture_without_its_described_answer_shares_the_previous_hand_over() {
    let (model, captions) = read(
        r#"fn example(ready: bool) -> u8 {
            #[kaa::question("Is it ready?")]
            #[kaa::yes("YES")]
            #[kaa::no("NO")]
            let (go, stop) = |ready| ready;

            #[kaa::action("Make x.")]
            let x = |go| 1;

            #[kaa::action("Use x.")]
            let y = |go, x| x + 1;

            #[kaa::action("Use zero.")]
            let y = |stop| 0;

            |y| return y;
        }"#,
    );
    let make_to_use = model
        .topology
        .connections
        .iter()
        .find(|connection| {
            connection.source == Source::Exit(ExitId::of(NodeId::Block(1)))
                && connection.destination == Destination::Node(NodeId::Block(2))
        })
        .expect("Make x. leads to Use x.");
    assert!(captions.shares_label(&model.topology, make_to_use));
}

#[test]
fn end_names_a_returned_described_answer() {
    let (model, captions) = read(
        r#"fn example(ready: bool) {
            #[kaa::question("Is it ready?")]
            #[kaa::yes("YES")]
            #[kaa::no("NO")]
            let (go, wait) = |ready| ready;

            #[kaa::cycle("Wait forever.")]
            |wait| loop {
                continue;
            };

            |go| return go;
        }"#,
    );
    let end = model
        .topology
        .nodes
        .iter()
        .find(|node| node.kind == NodeKind::End)
        .expect("the flow finishes");
    assert_eq!(captions.capture_label(end.id), ["go"]);
}

#[test]
fn a_merged_described_answer_keeps_its_name() {
    let (_, captions) = read(
        r#"fn example(fragile: bool, mut price: u8) -> u8 {
            #[kaa::question("Is it fragile?")]
            #[kaa::no("NO")]
            #[kaa::yes("YES")]
            let (priced, extra) = |fragile| fragile;

            #[kaa::action("Add the surcharge.")]
            let priced = |extra, &mut price| *price += 1;

            #[kaa::action("Quote the price.")]
            let end = |priced, price| price;

            |end| return end;
        }"#,
    );
    assert_eq!(
        captions.capture_label(NodeId::Block(2)),
        ["priced", "price"]
    );
}

#[test]
fn a_call_without_a_description_is_labeled_with_the_path_it_calls() {
    let (_, captions) = read(
        "fn example(value: u32) -> u32 {
            #[kaa::call]
            let end = |value| math::
                // The author may break a path across lines.
                twice(value);

            |end| return end;
        }",
    );
    assert_eq!(captions.label(NodeId::Block(0)).as_ref(), "math::twice");
}
