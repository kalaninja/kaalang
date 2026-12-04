use kaalang::kaa;

macro_rules! escape {
    () => {
        if false { continue }
    };
}

#[kaa]
fn macro_continue_escapes_cycle(limit: usize) -> usize {
    #[kaa::action("Start the counter at zero.")]
    let mut count = || 0;

    #[kaa::cycle("Count to the limit.")]
    let leave = loop {
        #[kaa::question("Is the counter below the limit?")]
        let (again, leave) = |&count, &limit| *count < *limit;

        #[kaa::action("Try to escape.")]
        |again, &mut count| {
            escape!();
            *count += 1;
        };

        |again| continue;
    };

    |leave, count| return count;
}

fn main() {}
