use kaalang::kaa;

/// Every question before the cycle has an early exit to one merge. The second
/// one descends beside the cycle, not along the column of the merge below it.
#[kaa]
fn cycle_among_early_exits(
    subscribed: bool,
    open: bool,
    mut messages: u32,
    mut losses: u32,
) -> u32 {
    #[kaa::action("Nothing is sent yet.")]
    let mut sent = || 0;

    #[kaa::question("Is anybody subscribed?")]
    let (someone, nobody) = |subscribed| subscribed;

    #[kaa::question("Is there anything new?")]
    let (news, settled) = |someone, &messages| *messages > 0;

    #[kaa::question("Is the line open?")]
    let (ready, busy) = |news, open| open;

    #[kaa::cycle("Send every message.")]
    let settled = |ready| loop {
        #[kaa::question("Any message left?")]
        let (message, settled) = |&messages| *messages > 0;

        #[kaa::cycle("Repeat until it arrives.")]
        let arrived = |message| loop {
            #[kaa::question("Was it lost?")]
            let (lost, arrived) = |&losses| *losses > 0;

            #[kaa::action("Send it again.")]
            let again = |lost, &mut losses| *losses -= 1;

            |again| continue;
        };

        #[kaa::action("Count the message.")]
        let counted = |arrived, &mut messages, &mut sent| {
            *messages -= 1;
            *sent += 1;
        };

        |counted| continue;
    };

    #[kaa::action("Keep the messages for later.")]
    let settled = |busy| ();

    #[kaa::action("Skip the messages.")]
    let settled = |nobody| ();

    |settled, sent| return sent;
}

#[test]
fn messages_are_sent_only_past_every_question() {
    assert_eq!(cycle_among_early_exits(true, true, 2, 3), 2);
    assert_eq!(cycle_among_early_exits(true, true, 0, 0), 0);
    assert_eq!(cycle_among_early_exits(true, false, 2, 0), 0);
    assert_eq!(cycle_among_early_exits(false, true, 2, 0), 0);
}
