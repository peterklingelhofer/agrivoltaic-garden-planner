//! What pests do to a bed, from `src/simulation/pests.ts`: how much of the garden is a bed's own
//! family, how much heat the year gives the pests, the pressure on an untreated bed, the one
//! unsourced loss figure, and what a companion rule does to the pressure.
//!
//! Decision Record 14.2 sets the terms. The spatial term is the `undersown-cover-host-finding`
//! mechanism, in which non-host green area dilutes host finding, the year term is the year's
//! degree-days over the typical year's, and the share of a harvest lost at full pressure is the
//! mode's one unsourced number. `f64::min` and `max` stand for `Math.min` and `Math.max`, which
//! differ only on a NaN, and no site or bed that crosses as JSON holds one

use serde::{Deserialize, Serialize};

use super::evidence::{hidden_truth, measured_effect_like};
use crate::band::band_midpoint;
use crate::cited::{unsourced_claim, Cited};
use crate::site::DEFAULT_FROST_PERCENTILE;
use crate::types::{
    CompanionRule, EffectMetric, GardenPlot, InteractionKind, ScorableCompanionRule, Site,
};

/// The interaction kinds in the corpus that are about pest numbers.
///
/// Keyed off `InteractionKind`, so a rule is recognized by what it is. The grade A and B pest
/// rules also measure `pest-density-pct`, and their band is applied directly. The grade C, D and
/// E ones carry no effect figure at all, so their kind is the only thing that says what they're
/// for. A rule of one of these kinds acts on pests and never on the harvest, so one hypothesis is
/// paid once
pub const PEST_KINDS: &[InteractionKind] = &[
    InteractionKind::HostFindingDisruption,
    InteractionKind::TrapCrop,
    InteractionKind::NaturalEnemyProvision,
    InteractionKind::NematodeSuppression,
    InteractionKind::RepellentVolatile,
];

/// Whether a rule of this kind acts on pests, the TypeScript's `PEST_KINDS.has`
pub fn is_pest_kind(kind: InteractionKind) -> bool {
    PEST_KINDS.contains(&kind)
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Crowding {
    /// Share of the garden's green area that is this family: 1 on bare ground, 0 in a full mix
    pub crowding: f64,
    pub host_area_m2: f64,
    pub green_area_m2: f64,
}

/// How much of what grows in this garden is the same family as this bed.
///
/// The mechanism is the corpus's own. `undersown-cover-host-finding` is grade A off twelve
/// studies, and in it non-host green surface area dilutes the landing sequence, so specialist
/// flies leave before they lay. What protects a bed is other green that isn't its host, and bare
/// ground isn't green: a lone bed in an otherwise bare plot is fully exposed, which is the
/// classic result and the reason undersowing works at all. Green area is the full area of every
/// planted bed. Host area is each planted bed's area weighted by the share of its plantings that
/// are the host family.
///
/// The studies are brassica and allium studies, and every family here gets the same dilution
/// response. That's the general form of "every crop has specialists and monoculture concentrates
/// them", and more than any one of those papers measured. `family_of` is the caller's lookup, as
/// the TypeScript's is, `None` for an id the catalog doesn't carry
pub fn crowding_of(
    plot: &GardenPlot,
    family: &str,
    family_of: &dyn Fn(&str) -> Option<String>,
) -> Crowding {
    let mut host_area_m2 = 0.0;
    let mut green_area_m2 = 0.0;
    for bed in &plot.beds {
        if bed.plantings.is_empty() {
            continue;
        }
        let host = bed
            .plantings
            .iter()
            .filter(|planting| family_of(&planting.crop_id).as_deref() == Some(family))
            .count();
        host_area_m2 += (bed.area_m2 * host as f64) / bed.plantings.len() as f64;
        green_area_m2 += bed.area_m2;
    }
    Crowding {
        crowding: if green_area_m2 <= 0.0 {
            1.0
        } else {
            host_area_m2 / green_area_m2
        },
        host_area_m2,
        green_area_m2,
    }
}

/// How many more times over the same arrangement gets tested in this year than in a typical one.
///
/// Insect development rate is close to linear in accumulated heat above a threshold, which is
/// what extension IPM programs forecast generations from, and 10 C is the conventional base for
/// the pests these companion rules are about. The site's own typical year is the reference, so
/// nothing here says how many generations a season fits, only that a hotter year here fits more
/// of them than a cooler one here. Between sites the crowding term alone speaks. A typical year
/// with less than one degree-day is read as one. Both seasons are read at the default frost risk
pub fn heat_ratio(year: &Site, typical: &Site) -> f64 {
    let heat = |site: &Site| site.season_gdd.at(DEFAULT_FROST_PERCENTILE).base_10c;
    heat(year) / heat(typical).max(1.0)
}

/// The pressure on a bed nothing treats: its crowding times the year's heat, at most 1
pub fn untreated_pressure(crowding: f64, ratio: f64) -> f64 {
    f64::min(1.0, crowding * ratio)
}

const PEST_YIELD_LOSS_AT_FULL_PRESSURE: f64 = 0.4;

/// The one number in the season simulation with no source, declared as such (Decision Record
/// 14.2).
///
/// The companion rules measure pest density, and nothing in this repository publishes what a
/// given density costs a harvest: that's a dose-response curve per pest and per crop that the
/// corpus doesn't hold. It's a scale. Which practice suppresses pests, and by how much, is read
/// off the rules themselves, and the figure appears in the provenance ledger with the other gaps
pub fn pest_yield_loss_at_full_pressure() -> Cited<f64> {
    unsourced_claim(
        PEST_YIELD_LOSS_AT_FULL_PRESSURE,
        "The companion rules measure pest density, and no cited source converts a density into a share of harvest lost. Four tenths of a crop at full pressure is a scale chosen so that a bed hemmed in by its own family still brings something in",
        None,
    )
}

/// The share of a harvest the pests take at this pressure, in proportion up to the unsourced
/// share at full pressure
pub fn pest_yield_loss(pressure: f64) -> f64 {
    pressure * PEST_YIELD_LOSS_AT_FULL_PRESSURE
}

/// A measured band on pest density, applied as measured. A band above one is counting enemies
fn density_multiplier(midpoint: f64) -> f64 {
    if midpoint >= 1.0 {
        1.0
    } else {
        midpoint
    }
}

/// What a rule about pests multiplies a bed's pest pressure by, and 1 for a rule of any other
/// kind.
///
/// The harvest's three-grade epistemics, pointed at the other half of the corpus: a measured
/// effect is applied as measured, a mechanism with no measured effect does nothing the numbers can
/// see, and an untested claim does what the hidden truth of this garden says. A band is read at
/// `band_midpoint`, the twin of the TypeScript's `unsafeBandMidpoint` (Decision Record 7).
///
/// The trap this exists to avoid: `insectary-strip-enemy-abundance` is grade A off 43 studies,
/// measures `pest-density-pct`, and its band is 1.5 to 3.0. Multiply pest pressure by that and
/// the best-evidenced rule on the list more than doubles the pests. It counts natural enemies.
/// Its own notes say the translation into suppression is a separate grade B claim, and that claim
/// is `insectary-pest-suppression`, 0.7 to 0.95. So a band at or above one on this metric is read
/// as counting the wrong animal and applied to nothing
pub fn pest_suppression(
    rule: &CompanionRule,
    scorable: &[ScorableCompanionRule],
    seed: u32,
) -> f64 {
    if !is_pest_kind(rule.core().kind()) {
        return 1.0;
    }
    match rule {
        CompanionRule::Scorable(measured) => {
            if measured.effect_metric == EffectMetric::PestDensityPct {
                density_multiplier(band_midpoint(&measured.effect))
            } else {
                1.0
            }
        }
        CompanionRule::Experimental(_) => 1.0,
        CompanionRule::Folklore(untested) => {
            if !hidden_truth(untested, seed) {
                return 1.0;
            }
            // borrowed from the measured pest-density rules that point the right way, so a true
            // folklore claim is worth what a measured one of its kind is worth
            let peers = scorable.iter().filter(|peer| {
                peer.effect_metric == EffectMetric::PestDensityPct
                    && band_midpoint(&peer.effect) < 1.0
            });
            measured_effect_like(untested, peers).map_or(1.0, |lender| {
                density_multiplier(band_midpoint(&lender.effect))
            })
        }
    }
}
