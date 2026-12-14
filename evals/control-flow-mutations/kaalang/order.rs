pub enum Route { Ship, Pickup, Cancel }

#[kaalang::kaa]
pub fn order(route: Route) -> Vec<&'static str> {
    #[kaa::action("Start the log.")]
    let mut trace = Vec::new();
    #[kaa::choice("How should the order be handled?")]
    #[kaa::case("Ship.")]
    #[kaa::case("Pick up.")]
    #[kaa::case("Cancel.")]
    let (ship, pickup, cancel) = |route| match route {
        Route::Ship => (),
        Route::Pickup => (),
        Route::Cancel => (),
    };
    #[kaa::action("Pack.")]
    let packed = |ship, &mut trace| trace.push("pack");
    #[kaa::action("Label.")]
    let ready = |packed, &mut trace| trace.push("label");
    #[kaa::action("Dispatch.")]
    |packed, &mut trace| trace.push("dispatch");
    #[kaa::action("Reserve.")]
    let reserved = |pickup, &mut trace| trace.push("reserve");
    #[kaa::action("Notify.")]
    let ready = |reserved, &mut trace| trace.push("notify");
    #[kaa::action("Collect.")]
    |reserved, &mut trace| trace.push("collect");
    #[kaa::action("Release.")]
    let released = |cancel, &mut trace| trace.push("release");
    #[kaa::action("Refund.")]
    let ready = |released, &mut trace| trace.push("refund");
    #[kaa::action("Cancel.")]
    |released, &mut trace| trace.push("cancel");
    #[kaa::action("Record.")]
    |ready, &mut trace| trace.push("record");
    |trace| return trace;
}
