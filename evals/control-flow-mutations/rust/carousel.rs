pub fn carousel(turns: &str) -> Vec<&'static str> {
    enum View { Front, Side, Back }
    let mut view = View::Front;
    let mut commands = turns.bytes();
    let mut trace = Vec::new();
    loop {
        match view {
            View::Front => {
                trace.push("front");
                match commands.next() {
                    Some(b'R') => view = View::Side,
                    Some(_) => view = View::Back,
                    None => break,
                }
            }
            View::Side => {
                trace.push("side");
                match commands.next() {
                    Some(b'R') => view = View::Back,
                    Some(_) => view = View::Front,
                    None => break,
                }
            }
            View::Back => {
                trace.push("back");
                match commands.next() {
                    Some(b'R') => view = View::Front,
                    Some(_) => view = View::Side,
                    None => break,
                }
            }
        }
    }
    trace
}
