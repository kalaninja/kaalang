//! Both cycle forms over one row of seats. The loop cycle leaves through two
//! alternative outputs and keeps its repeating route on the right edge; the for
//! cycle's skipping branch rejoins through a wire of the same name.

use kaalang::kaa;

#[kaa]
pub fn count_free(taken: &[bool]) -> usize {
    #[kaa::action("Start the count at zero.")]
    let mut count = 0;

    #[kaa::cycle("Count the free seats in the row.")]
    |taken| {
        for seat in taken {
            #[kaa::question("Is this seat free?")]
            #[kaa::yes("YES")]
            #[kaa::no("NO")]
            let (free, _checked) = |seat| !*seat;

            #[kaa::action("➕ Count the seat.")]
            let _checked = |free, &mut count| *count += 1;
        }
    };

    |count| return count;
}

#[kaa]
pub fn first_free(taken: &[bool]) -> Option<usize> {
    #[kaa::action("Stand at the first seat of the row.")]
    let mut seat = 0;

    #[kaa::cycle("Walk the row until a free seat turns up or the row ends.")]
    let (free, full) = loop {
        #[kaa::choice("What is at this position?")]
        #[kaa::case("A free seat.")]
        #[kaa::case("The end of the row.")]
        #[kaa::case("A taken seat.")]
        let (free, full, occupied) = |taken, seat| match taken.get(seat) {
            Some(false) => seat,
            None => (),
            Some(true) => (),
        };

        #[kaa::action("👉 Step to the next seat.")]
        |occupied, &mut seat| *seat += 1;

        |occupied| continue;
    };

    #[kaa::action("💺 Offer the free seat.")]
    let offer = |free| Some(free);

    #[kaa::action("🚫 Report that the row is full.")]
    let offer = |full| None;

    |offer| return offer;
}
