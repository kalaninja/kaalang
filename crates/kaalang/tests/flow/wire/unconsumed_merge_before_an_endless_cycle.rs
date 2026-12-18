use kaalang::kaa;

/// A warm and a cold start log into a merge that nothing consumes, while a warm
/// start and a restart merge to open the cache. Every route then serves forever,
/// so none completes the log merge: it neither crosses the cache merge nor needs
/// its producers adjacent.
#[allow(dead_code)]
#[kaa]
fn unconsumed_merge_before_an_endless_cycle(mode: u8, mut count: u32) -> u32 {
    #[kaa::choice("How does it start?")]
    #[kaa::case("Warm.")]
    #[kaa::case("Restart.")]
    #[kaa::case("Cold.")]
    let (warm, restart, cold) = |mode| match mode {
        0 => (),
        1 => (),
        _ => (),
    };

    #[kaa::action("Load the cache.")]
    let (_logged, loaded) = |warm| ((), ());

    #[kaa::action("Reload the cache.")]
    let loaded = |restart| ();

    #[kaa::action("Open the cache.")]
    let ready = |loaded| ();

    #[kaa::action("Build the cache.")]
    let (_logged, ready) = |cold| ((), ());

    #[kaa::cycle("Serve forever.")]
    |ready| loop {
        #[kaa::action("Serve a request.")]
        let served = |&mut count| *count += 1;

        |served| continue;
    };
}
