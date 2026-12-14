#[kaalang::kaa]
pub fn deploy(servers: &[bool]) -> Vec<&'static str> {
    #[kaa::action("Start the log.")]
    let mut trace = Vec::new();
    #[kaa::cycle("Update each server.")]
    |servers| for healthy in servers {
        #[kaa::action("Drain its traffic.")]
        let drained = |&mut trace| trace.push("drain");
        #[kaa::action("Stop the old version.")]
        let stopped = |drained, &mut trace| trace.push("stop_old");
        #[kaa::action("Start the new version.")]
        let started = |stopped, &mut trace| trace.push("start_new");
        #[kaa::action("Check its health.")]
        let checked = |started, &mut trace| trace.push("check");
        #[kaa::question("Is it healthy?")]
        #[kaa::yes("YES")]
        #[kaa::no("NO")]
        let (serving, failed) = |checked, healthy| *healthy;
        #[kaa::action("Stop the new version.")]
        let halted = |failed, &mut trace| trace.push("stop_new");
        #[kaa::action("Start the old version.")]
        let serving = |halted, &mut trace| trace.push("start_old");
        #[kaa::action("Send its traffic back.")]
        |serving, &mut trace| trace.push("admit");
        #[kaa::action("Log the server.")]
        |&mut trace| trace.push("log");
    };
    |trace| return trace;
}
