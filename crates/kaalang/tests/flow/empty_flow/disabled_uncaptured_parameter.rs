use kaalang::kaa;

#[kaa]
fn disabled_uncaptured_parameter(name: &str, #[cfg(any())] log: &mut Vec<String>) -> String {
    #[kaa::action("Build the greeting.")]
    let text = |name| format!("Hello, {name}");

    |text| return text;
}

#[test]
fn a_parameter_left_out_needs_no_consumer() {
    assert_eq!(disabled_uncaptured_parameter("Ann"), "Hello, Ann");
}
