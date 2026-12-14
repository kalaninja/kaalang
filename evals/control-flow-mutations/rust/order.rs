pub enum Route { Ship, Pickup, Cancel }

pub fn order(route: Route) -> Vec<&'static str> {
    let mut trace = Vec::new();
    match route {
        Route::Ship => {
            trace.push("pack");
            trace.push("label");
            trace.push("dispatch");
        }
        Route::Pickup => {
            trace.push("reserve");
            trace.push("notify");
            trace.push("collect");
        }
        Route::Cancel => {
            trace.push("release");
            trace.push("refund");
            trace.push("cancel");
        }
    }
    trace.push("record");
    trace
}
