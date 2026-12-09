//! A state machine written as stages: each stage is one state, and each of its
//! outputs is a transition into the stage whose entry has that name.

use kaalang::kaa;

#[kaa("Something that happens at the turnstile.")]
#[derive(Clone, Copy)]
pub enum Event {
    #[kaa::case("A coin drops into the slot.")]
    Coin,
    #[kaa::case("Someone pushes the arm.")]
    Push,
}

#[kaa]
pub fn passages(events: &[Event]) -> u32 {
    #[kaa::action("Take the events in order: the arm is locked and nobody has passed.")]
    let (mut pending, mut passed, locked) = |events| (events.iter(), 0, ());

    #[kaa::stage("Locked: wait for a coin.")]
    let (unlocked, locked, finish) = |locked| {
        #[kaa::choice("What happens next?")]
        #[kaa::case("A coin drops in.")]
        #[kaa::case("Someone pushes the locked arm.")]
        #[kaa::case("Nothing more happens.")]
        let (unlocked, locked, finish) = |&mut pending| match pending.next() {
            Some(Event::Coin) => (),
            Some(Event::Push) => (),
            None => (),
        };
    };

    #[kaa::stage("Unlocked: wait for a push.")]
    let (locked, unlocked, finish) = |unlocked| {
        #[kaa::choice("What happens next?")]
        #[kaa::case("Someone pushes the arm.")]
        #[kaa::case("Another coin drops in.")]
        #[kaa::case("Nothing more happens.")]
        let (pushed, unlocked, finish) = |&mut pending| match pending.next() {
            Some(Event::Push) => (),
            Some(Event::Coin) => (),
            None => (),
        };

        #[kaa::action("🚶 Let one person through and lock the arm.")]
        let locked = |pushed, &mut passed| *passed += 1;
    };

    #[kaa::stage("Report how many passed.")]
    |finish| {
        |passed| return passed;
    };
}
