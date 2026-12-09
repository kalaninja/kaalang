//! The skill teaches an agent kaalang from its own examples: they must compile
//! and behave as their descriptions say, and its documents must quote them and
//! name the line it serves.

use std::{fs, path::Path};

use kaalang_testing::documents::{assert_examples_come_from, release_branch, texts};
use shipping::{Parcel, Refusal, Zone, ZoneId};
use turnstile::Event::{Coin, Push};

#[path = "../../../skills/kaalang/examples/seats.rs"]
mod seats;
#[path = "../../../skills/kaalang/examples/shipping.rs"]
mod shipping;
#[path = "../../../skills/kaalang/examples/turnstile.rs"]
mod turnstile;

const ZONES: [Zone; 1] = [Zone {
    cents_per_kilogram: 300,
    limit_grams: 5000,
}];

fn parcel(grams: u32, fragile: bool, zone: Option<usize>) -> Parcel {
    Parcel {
        fragile,
        grams,
        zone: zone.map(ZoneId),
    }
}

#[test]
fn skill_names_the_workspace_line() {
    let skill = fs::read_to_string(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../skills/kaalang/SKILL.md"),
    )
    .expect("the skill exists");
    let install = format!("npx skills add kalaninja/kaalang#{}", release_branch());
    assert!(
        skill.contains(&install),
        "SKILL.md does not show `{install}`"
    );
}

#[test]
fn skill_documents_quote_the_examples() {
    let skill = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../skills/kaalang");
    assert_examples_come_from(
        &texts(&skill, "md").concat(),
        &texts(&skill.join("examples"), "rs"),
    );
}

#[test]
fn quote_prices_each_started_kilogram() {
    assert_eq!(
        shipping::quote(&parcel(1200, false, Some(0)), &ZONES),
        Ok(600)
    );
}

#[test]
fn quote_adds_the_fragile_surcharge() {
    assert_eq!(
        shipping::quote(&parcel(1200, true, Some(0)), &ZONES),
        Ok(850)
    );
}

#[test]
fn quote_refuses_an_overweight_parcel() {
    assert_eq!(
        shipping::quote(&parcel(5001, false, Some(0)), &ZONES),
        Err(Refusal::Overweight)
    );
}

#[test]
fn quote_refuses_an_address_no_zone_covers() {
    for zone in [None, Some(1)] {
        assert_eq!(
            shipping::quote(&parcel(100, false, zone), &ZONES),
            Err(Refusal::Unserved)
        );
    }
}

#[test]
fn first_free_offers_the_first_free_seat() {
    assert_eq!(seats::first_free(&[true, false, false]), Some(1));
}

#[test]
fn first_free_reports_a_full_row() {
    assert_eq!(seats::first_free(&[true, true]), None);
    assert_eq!(seats::first_free(&[]), None);
}

#[test]
fn count_free_counts_only_free_seats() {
    assert_eq!(seats::count_free(&[true, false, false, true]), 2);
}

#[test]
fn passages_counts_each_paid_push() {
    assert_eq!(
        turnstile::passages(&[Push, Coin, Coin, Push, Push, Coin]),
        1
    );
    assert_eq!(turnstile::passages(&[Coin, Push, Coin, Push]), 2);
}
