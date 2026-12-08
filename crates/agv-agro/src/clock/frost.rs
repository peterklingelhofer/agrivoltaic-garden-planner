//! What a bed's sky view factor implies about frost, said in words and never in degrees, from
//! `src/recommend/frost.ts`.
//!
//! Every bake computes a sky view factor per ground cell, because the diffuse light and the
//! ground-to-module inter-reflection both need it. The frost dates, degree-days and chill all come
//! from the site, measured in the open, the same for a bed under a panel and a bed in the clear.
//! The mechanism behind closing that gap isn't in doubt. A surface loses heat at night by
//! radiating it to a cold sky, and how much sky it sees is the geometric control on that loss,
//! Oke 1981's result for street canyons and the reason a frost cloth works. Snyder and de
//! Melo-Abreu (FAO's frost protection volume) separate the radiative frost a cover reduces from
//! the advective frost it doesn't. A panel row over a bed is the same geometry.
//!
//! Nothing here gives a temperature, because no published source gives a frost-margin figure for
//! a bed under an agrivoltaic array. The frost dates and degree-days stay the site's too: shifting
//! a sowing on an unmeasured mechanism would move real plantings, and shade cuts daytime warming
//! as surely as night-time cooling

use serde::{Deserialize, Serialize};

use crate::cited::{cited_inferred, Cited};
use crate::text::percent;
use crate::types::BedLight;

/// The three reporting bands a bed's sky view factor falls in
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum FrostShelter {
    Open,
    Partial,
    Sheltered,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FrostReading {
    pub sky_view_factor: f64,
    pub shelter: FrostShelter,
    /// The sentence a grower reads, which carries its own sourcing
    pub claim: Cited<String>,
}

/// At and above this the bed is effectively under open sky and there's nothing to say. The two
/// edges are this app's: no source bands the relationship, which is smooth, so they're a
/// reporting threshold
pub const OPEN_SKY_ABOVE: f64 = 0.85;
/// Below this the bed is meaningfully roofed
pub const SHELTERED_BELOW: f64 = 0.6;

const CITATIONS: [&str; 2] = ["oke1981-canyon-svf", "snyder2005-fao-frost-protection"];

const BASIS: &str = "Oke 1981 establishes the sky view factor as the geometric control on nocturnal longwave loss, for street canyons, Snyder and de Melo-Abreu separate radiative frost, which a cover between the ground and the sky reduces, from advective frost, which it doesn't. Neither is about panel rows, and neither supports a quantity here: a systematic search for a frost-margin figure under an agrivoltaic array found none in any accessible source. So this states the measured geometry and names the direction";

const CAVEAT: &str = "No temperature and no shifted frost date is derived from this, because nobody has published a figure for a garden under panels. The planting dates on this bed still come from the site frost curve, measured in the open. The winter chill this app checks fruit and berries against is the site figure too. Milder nights under a panel would reduce chill accumulation, and that isn't modeled either";

/// The band a sky view factor falls in. A NaN fails both tests and reads as partial, as it does
/// in the TypeScript
pub fn shelter_of(sky_view_factor: f64) -> FrostShelter {
    if sky_view_factor >= OPEN_SKY_ABOVE {
        FrostShelter::Open
    } else if sky_view_factor < SHELTERED_BELOW {
        FrostShelter::Sheltered
    } else {
        FrostShelter::Partial
    }
}

fn sentence(sky_view_factor: f64, shelter: FrostShelter) -> String {
    // a sky view factor is held to 0 to 1, so no infinity reaches `percent` here
    let seen = percent(sky_view_factor);
    let strength = match shelter {
        FrostShelter::Open => {
            return format!("This bed sees {seen} of the sky, which is open ground as far as frost is concerned. Nothing overhead is holding its heat in on a clear night");
        }
        FrostShelter::Sheltered => "much of",
        FrostShelter::Partial => "some of",
    };
    format!("This bed sees {seen} of the sky, so on a still clear night what is overhead holds in {strength} its heat and the rest radiates away. A frost cloth works the same way. That should make a late spring or early autumn radiative frost a little less likely here than out in the open. It's no help against a cold air mass moving through, which is a different kind of frost")
}

/// What the bed's sky view factor says about frost, as an inferred Tier C claim citing Oke 1981
/// and Snyder and de Melo-Abreu
pub fn frost_reading(light: &BedLight) -> FrostReading {
    let sky_view_factor = light.sky_view_factor;
    let shelter = shelter_of(sky_view_factor);
    FrostReading {
        sky_view_factor,
        shelter,
        claim: cited_inferred(
            sentence(sky_view_factor, shelter),
            &CITATIONS,
            BASIS,
            Some(CAVEAT),
        ),
    }
}
