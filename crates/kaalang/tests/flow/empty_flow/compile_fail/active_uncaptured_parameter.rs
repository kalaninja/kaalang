use kaalang::kaa;

#[kaa]
fn invalid(name: &str, #[cfg(all())] log: &mut Vec<String>) -> String {
    #[kaa::action("Build the greeting.")]
    let text = |name| format!("Hello, {name}");

    |text| return text;
}

fn main() {}
