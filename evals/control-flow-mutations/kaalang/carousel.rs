#[kaalang::kaa]
pub fn carousel(turns: &str) -> Vec<&'static str> {
    #[kaa::action("Start at the front with an empty log.")]
    let (mut trace, mut commands, front) = |turns| (Vec::new(), turns.bytes(), ());
    #[kaa::stage("Show the front view.")]
    let (side, back, finish) = |front| {
        #[kaa::action("Record the front view.")]
        |&mut trace| trace.push("front");
        #[kaa::choice("Which way to turn?")]
        #[kaa::case("Right.")]
        #[kaa::case("Left.")]
        #[kaa::case("No more turns.")]
        let (right, left, finish) = |&mut commands| match commands.next() {
            Some(b'R') => (),
            Some(_) => (),
            None => (),
        };
        #[kaa::action("Turn to the side.")]
        let side = |right| ();
        #[kaa::action("Turn to the back.")]
        let back = |left| ();
    };
    #[kaa::stage("Show the side view.")]
    let (back, front, finish) = |side| {
        #[kaa::action("Record the side view.")]
        |&mut trace| trace.push("side");
        #[kaa::choice("Which way to turn?")]
        #[kaa::case("Right.")]
        #[kaa::case("Left.")]
        #[kaa::case("No more turns.")]
        let (right, left, finish) = |&mut commands| match commands.next() {
            Some(b'R') => (),
            Some(_) => (),
            None => (),
        };
        #[kaa::action("Turn to the back.")]
        let back = |right| ();
        #[kaa::action("Turn to the front.")]
        let front = |left| ();
    };
    #[kaa::stage("Show the back view.")]
    let (front, side, finish) = |back| {
        #[kaa::action("Record the back view.")]
        |&mut trace| trace.push("back");
        #[kaa::choice("Which way to turn?")]
        #[kaa::case("Right.")]
        #[kaa::case("Left.")]
        #[kaa::case("No more turns.")]
        let (right, left, finish) = |&mut commands| match commands.next() {
            Some(b'R') => (),
            Some(_) => (),
            None => (),
        };
        #[kaa::action("Turn to the front.")]
        let front = |right| ();
        #[kaa::action("Turn to the side.")]
        let side = |left| ();
    };
    #[kaa::stage("Return the views.")]
    |finish| { |trace| return trace; };
}
