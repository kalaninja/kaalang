#[derive(Clone, Copy)]
struct Record;

fn load(trace: &mut Vec<&'static str>) -> Record {
    trace.push("load");
    Record
}

fn validate(_: Record, trace: &mut Vec<&'static str>) -> Record {
    trace.push("validate");
    Record
}

fn store(_: Record, trace: &mut Vec<&'static str>) {
    trace.push("store");
}

fn count(trace: &mut Vec<&'static str>) {
    trace.push("count");
}

pub fn batch(records: u8) -> Vec<&'static str> {
    let mut trace = Vec::new();
    for _ in 0..records {
        let loaded = load(&mut trace);
        let valid = validate(loaded, &mut trace);
        store(valid, &mut trace);
        count(&mut trace);
    }
    trace
}
