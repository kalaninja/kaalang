pub fn deploy(servers: &[bool]) -> Vec<&'static str> {
    let mut trace = Vec::new();
    for healthy in servers {
        trace.push("drain");
        trace.push("stop_old");
        trace.push("start_new");
        trace.push("check");
        if !healthy {
            trace.push("stop_new");
            trace.push("start_old");
        }
        trace.push("admit");
        trace.push("log");
    }
    trace
}
