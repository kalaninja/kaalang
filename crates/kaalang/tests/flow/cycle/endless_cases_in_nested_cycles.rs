use kaalang::kaa;

/// Each cycle has a case that never returns, so both back edges start below
/// everything else, the outer one below what follows the inner cycle.
#[kaa]
fn endless_cases_in_nested_cycles(readings: &[(char, i32)]) -> i32 {
    #[kaa::action("Start at the first reading.")]
    let mut next = || 0;

    #[kaa::cycle("Heat until it is warm.")]
    let warm = loop {
        #[kaa::cycle("Wait for a clear reading.")]
        let (fahrenheit, celsius) = loop {
            #[kaa::action("Take a reading.")]
            let reading = |&readings, &mut next| {
                *next += 1;
                readings[*next - 1]
            };

            #[kaa::choice("What does the sensor say?")]
            #[kaa::case("Degrees Fahrenheit.")]
            #[kaa::case("Degrees Celsius.")]
            #[kaa::case("Noise.")]
            #[kaa::case("It is broken.")]
            let (fahrenheit, celsius, noise, broken) = |reading| match reading {
                ('F', degrees) => degrees,
                ('C', degrees) => degrees,
                ('?', _) => (),
                _ => (),
            };

            #[kaa::cycle("Wait for a repair forever.")]
            |broken| loop {
                #[kaa::action("Wait.")]
                let waited = || std::hint::spin_loop();

                |waited| continue;
            };

            |noise| continue;
        };

        #[kaa::action("Convert to Celsius.")]
        let celsius = |fahrenheit| (fahrenheit - 32) * 5 / 9;

        #[kaa::choice("How warm is it?")]
        #[kaa::case("Burning.")]
        #[kaa::case("Cold.")]
        #[kaa::case("Warm.")]
        let (burning, cold, warm) = |celsius| match celsius {
            90.. => (),
            ..20 => (),
            _ => celsius,
        };

        #[kaa::cycle("Sound the alarm forever.")]
        |burning| loop {
            #[kaa::action("Ring.")]
            let rung = || std::hint::spin_loop();

            |rung| continue;
        };

        |cold| continue;
    };

    |warm| return warm;
}

#[test]
fn the_first_warm_reading_ends_both_cycles() {
    let readings = [
        ('?', 0),
        ('C', 10),
        ('F', 50),
        ('?', 0),
        ('F', 77),
        ('C', 30),
    ];
    assert_eq!(endless_cases_in_nested_cycles(&readings), 25);
    assert_eq!(endless_cases_in_nested_cycles(&[('C', 21)]), 21);
}
