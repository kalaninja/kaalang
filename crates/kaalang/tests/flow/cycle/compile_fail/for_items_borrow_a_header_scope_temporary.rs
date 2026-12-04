use kaalang::kaa;

#[kaa]
fn invalid(text: &str) -> usize {
    #[kaa::action("Start the count at zero.")]
    let mut count = || 0;

    #[kaa::cycle("Count the words of the lowercased text.")]
    |&text| for _word in text.to_lowercase().split_whitespace() {
        #[kaa::action("Count the word.")]
        |&mut count| *count += 1;
    };

    |count| return count;
}

fn main() {}
