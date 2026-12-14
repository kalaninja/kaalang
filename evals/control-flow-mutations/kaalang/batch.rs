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

#[kaalang::kaa]
pub fn batch(records: u8) -> Vec<&'static str> {
    #[kaa::action("Start the log.")]
    let mut trace = Vec::new();
    #[kaa::cycle("Process each record.")]
    |records| for _ in 0..records {
        #[kaa::call("Load.")]
        let loaded = |&mut trace| load(trace);
        #[kaa::call("Validate.")]
        let valid = |loaded, &mut trace| validate(loaded, trace);
        #[kaa::call("Store.")]
        |valid, &mut trace| store(valid, trace);
        #[kaa::call("Count.")]
        |&mut trace| count(trace);
    };
    |trace| return trace;
}
