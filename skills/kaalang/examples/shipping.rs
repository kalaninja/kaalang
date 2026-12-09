//! A decision with one main route. Each selection lists the expected outcome
//! first, so the quote runs straight down the diagram; the surcharge is a side
//! step that rejoins it, and the refusals leave to the right.

use kaalang::kaa;

#[kaa("A parcel handed in for delivery.")]
pub struct Parcel {
    #[kaa::value("Whether the contents need careful handling.")]
    pub fragile: bool,
    #[kaa::value("The weight on the scales, in grams.")]
    pub grams: u32,
    #[kaa::refer(Zone, "The zone of the delivery address, when one covers it.")]
    pub zone: Option<ZoneId>,
}

#[kaa("Why a parcel was turned away.")]
#[derive(Debug, PartialEq)]
pub enum Refusal {
    #[kaa::case("The parcel is heavier than the zone's couriers carry.")]
    Overweight,
    #[kaa::case("No zone covers the delivery address.")]
    Unserved,
}

#[kaa("A delivery zone with its limit and its rate.")]
pub struct Zone {
    #[kaa::value("The price of each started kilogram, in cents.")]
    pub cents_per_kilogram: u32,
    #[kaa::value("The heaviest parcel the zone's couriers carry, in grams.")]
    pub limit_grams: u32,
}

#[kaa("A zone's position in the price list.")]
pub struct ZoneId(#[kaa::value("The position, counted from zero.")] pub usize);

const FRAGILE_SURCHARGE_CENTS: u32 = 250;

#[kaa]
pub fn quote(parcel: &Parcel, zones: &[Zone]) -> Result<u32, Refusal> {
    #[kaa::choice("Does a zone cover the delivery address?")]
    #[kaa::case("A zone covers it.")]
    #[kaa::case("No zone covers it.")]
    let (zone, unserved) = |parcel, zones| match parcel.zone.as_ref().and_then(|id| zones.get(id.0))
    {
        Some(zone) => zone,
        None => (),
    };

    #[kaa::question("Is the parcel within the zone's weight limit?")]
    #[kaa::yes("YES")]
    #[kaa::no("NO")]
    let (accepted, overweight) = |zone, parcel| parcel.grams <= zone.limit_grams;

    #[kaa::action("💶 Price each started kilogram at the zone's rate.")]
    let mut price = |accepted, zone, parcel| zone.cents_per_kilogram * parcel.grams.div_ceil(1000);

    #[kaa::question("Is the parcel fragile?")]
    #[kaa::no("NO")]
    #[kaa::yes("YES")]
    let (priced, fragile) = |accepted, parcel| parcel.fragile;

    #[kaa::action("🥚 Add the surcharge for careful handling.")]
    let priced = |fragile, &mut price| *price += FRAGILE_SURCHARGE_CENTS;

    #[kaa::action("✅ Quote the price.")]
    let quote = |priced, price| Ok(price);

    #[kaa::action("🚫 Refuse: the parcel is too heavy for this zone.")]
    let quote = |overweight| Err(Refusal::Overweight);

    #[kaa::action("🚫 Refuse: we do not deliver to this address.")]
    let quote = |unserved| Err(Refusal::Unserved);

    |quote| return quote;
}
