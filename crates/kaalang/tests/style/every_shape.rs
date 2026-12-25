//! Every node kind, wire, and boundary a style paints, with Markdown on the
//! different fills.

use kaalang::kaa;

fn take(queue: &mut Vec<u32>) -> u32 {
    queue.remove(0)
}

#[kaa]
fn every_shape(parcels: &[u32], rounds: u32) -> u32 {
    #[kaa::action(r#"Start with `0` <color name="green">shipped</color>: <mark>$s = 0$</mark>."#)]
    let (mut shipped, mut driven, load) = || (0, 0, ());

    #[kaa::stage("Load the van.")]
    let drive = |load| {
        #[kaa::action("Queue every parcel.")]
        let mut queue = |parcels| parcels.to_vec();

        #[kaa::cycle(r"Load <mark>every parcel</mark>, $$\sum_{i}^{n} b_i$$ boxes in all.")]
        let drive = |queue| loop {
            #[kaa::question("Is a parcel left?")]
            #[kaa::yes("<mark>YES</mark>")]
            #[kaa::no("NO")]
            let (found, drive) = |&queue| !queue.is_empty();

            #[kaa::call]
            let parcel = |found, &mut queue| take(queue);

            #[kaa::choice("How is it packed?")]
            #[kaa::case("In a box.")]
            #[kaa::case(r#"On a <color name="red">pallet</color>."#)]
            let (single, pallet) = |parcel| match parcel {
                0..10 => (),
                boxes => boxes,
            };

            #[kaa::action("Load the box.")]
            let loaded = |single, &mut shipped| *shipped += 1;

            #[kaa::action("Count the layers.")]
            let mut layers = |pallet| pallet / 10;

            #[kaa::cycle("Unload the pallet layer by layer, from the top one down.")]
            let loaded = |layers| loop {
                #[kaa::question("Is a layer left?")]
                let (layer, loaded) = |layers| layers > 0;

                #[kaa::cycle("Take the layer apart.")]
                let cleared = |layer| {
                    for _ in 0..10 {
                        #[kaa::action("Load a box.")]
                        |&mut shipped| *shipped += 1;
                    }
                };

                #[kaa::action("Lift the next layer.")]
                let lifted = |cleared, &mut layers| *layers -= 1;

                |lifted| continue;
            };

            |loaded| continue;
        };
    };

    #[kaa::stage("Drive the round.")]
    let (load, finish) = |drive| {
        #[kaa::question("Is another round planned?")]
        let (load, finish) = |&mut driven, rounds| {
            *driven += 1;
            *driven < rounds
        };
    };

    #[kaa::stage("Report the boxes.")]
    |finish| {
        |shipped| return shipped;
    };
}

#[test]
fn every_round_ships_each_box_and_pallet() {
    assert_eq!(every_shape(&[], 1), 0);
    assert_eq!(every_shape(&[3, 25], 1), 21);
    assert_eq!(every_shape(&[3, 25], 2), 42);
}
