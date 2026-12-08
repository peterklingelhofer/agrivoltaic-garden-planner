//! The soil and water stage, stage 3 of Decision Record 10, from
//! `src/recommend/stages/soil-water.ts`: the bed's pH against the crop's ECOCROP pH trapezoid, and
//! a penalty for a drought-sensitive crop in an unirrigated bed on a dry site

use serde::{Deserialize, Serialize};

use super::membership::trapezoid_membership;
use crate::types::{Bed, Crop, LimitingFactor, LimitingFactorKind, PipelineStage, Site};
use crate::water::to_fixed;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SoilWaterOutcome {
    pub passed: bool,
    pub fit: f64,
    pub drought_penalty: f64,
    pub limiting: Option<LimitingFactor>,
}

/// A pH envelope this narrow or narrower is a real physiological constraint, so it stays hard.
/// Blueberry at 4.5 to 5.5 is the case
pub const HARD_PH_ENVELOPE_WIDTH: f64 = 2.0;

/// The most a drought-sensitive crop in an unirrigated bed loses
pub const MAX_DROUGHT_PENALTY: f64 = 0.35;

/// The band a vegetable bed is usually limed to, which a map pH is measured against in words
pub const LIMED_BED_PH_MIN: f64 = 6.0;
pub const LIMED_BED_PH_MAX: f64 = 7.0;

/// The single test for a crop whose pH range is physiology: an absolute range that spans
/// `HARD_PH_ENVELOPE_WIDTH` or less
pub fn hard_ph_envelope(crop: &Crop) -> bool {
    crop.envelope.soil_ph.absolute_max - crop.envelope.soil_ph.absolute_min
        <= HARD_PH_ENVELOPE_WIDTH
}

/// A bed outside a hard envelope's absolute range
pub fn hard_ph_constraint(crop: &Crop, bed: &Bed) -> bool {
    let envelope = &crop.envelope.soil_ph;
    if !hard_ph_envelope(crop) {
        return false;
    }
    bed.soil.ph_units < envelope.absolute_min || bed.soil.ph_units > envelope.absolute_max
}

/// Dryness at a water-limitation index of 0. The ramp on the graded index runs from here to 1
pub const DRYNESS_FLOOR: f64 = 0.4;

pub fn dryness_of(site: &Site) -> f64 {
    DRYNESS_FLOOR + (1.0 - DRYNESS_FLOOR) * site.water_limitation.index.clamp(0.0, 1.0)
}

/// Crops with a low FAO-56 depletion fraction p use little of the available soil water before they
/// stress. They're the drought-sensitive ones, and the crops that gain most from panel shade
/// cutting evaporative demand. An irrigated bed costs nothing
pub fn drought_penalty_for(crop: &Crop, bed: &Bed, site: &Site) -> f64 {
    if bed.irrigation.available {
        return 0.0;
    }
    let sensitivity = ((0.5 - crop.roots.depletion_fraction) / 0.3).clamp(0.0, 1.0);
    sensitivity * dryness_of(site) * MAX_DROUGHT_PENALTY
}

/// A finding of the soil and water stage, a refusal or a reason beside a pass
fn limit(
    cause: LimitingFactorKind,
    membership: f64,
    explanation: String,
) -> Option<LimitingFactor> {
    Some(LimitingFactor {
        stage: PipelineStage::SoilWater,
        cause,
        membership,
        explanation,
    })
}

/// Stage 3 of Decision Record 10. A map pH is the native soil's estimate on a 250 m pixel, and a
/// vegetable bed is usually limed, so a map reading lowers a crop's standing through the same
/// trapezoid and only a typed value can refuse it (Decision Record 24). A drought-sensitive crop
/// with no irrigation on a water-limited site passes, with the reason
pub fn soil_water_stage(crop: &Crop, bed: &Bed, site: &Site) -> SoilWaterOutcome {
    let ph = bed.soil.ph_units;
    let envelope = &crop.envelope.soil_ph;
    let ph_fit = trapezoid_membership(ph, envelope);
    let drought_penalty = drought_penalty_for(crop, bed, site);

    if bed.soil.is_map_soil() && (hard_ph_constraint(crop, bed) || ph_fit == 0.0) {
        return SoilWaterOutcome {
            passed: true,
            fit: ph_fit,
            drought_penalty,
            limiting: limit(
                LimitingFactorKind::SoilPh,
                ph_fit,
                // `String(6)` and `String(7)` print as the whole numbers `{}` prints
                format!(
                    "The soil map reads pH {} here, outside the {} to {} this crop tolerates. Vegetable beds are usually limed to {LIMED_BED_PH_MIN} to {LIMED_BED_PH_MAX}, so this lowers the score and doesn't rule the crop out",
                    to_fixed(ph, 1),
                    to_fixed(envelope.absolute_min, 1),
                    to_fixed(envelope.absolute_max, 1),
                ),
            ),
        };
    }

    if hard_ph_constraint(crop, bed) {
        return SoilWaterOutcome {
            passed: false,
            fit: ph_fit,
            drought_penalty,
            limiting: limit(
                LimitingFactorKind::SoilPh,
                ph_fit,
                format!(
                    "This crop needs soil between pH {} and {}. This bed measures {}",
                    to_fixed(envelope.absolute_min, 1),
                    to_fixed(envelope.absolute_max, 1),
                    to_fixed(ph, 1),
                ),
            ),
        };
    }

    if ph_fit == 0.0 {
        return SoilWaterOutcome {
            passed: false,
            fit: ph_fit,
            drought_penalty,
            limiting: limit(
                LimitingFactorKind::SoilPh,
                ph_fit,
                format!(
                    "Bed pH {} is outside this crop's tolerated range",
                    to_fixed(ph, 1)
                ),
            ),
        };
    }

    if !bed.irrigation.available
        && site.water_limitation.limited
        && crop.roots.depletion_fraction <= 0.3
    {
        return SoilWaterOutcome {
            passed: true,
            fit: ph_fit,
            drought_penalty,
            limiting: limit(
                LimitingFactorKind::Water,
                1.0 - drought_penalty,
                format!(
                    "Drought-sensitive crop with no irrigation on a site whose season deficit index is {}. Panel shade cuts evaporative demand and doesn't replace watering",
                    to_fixed(site.water_limitation.index, 2),
                ),
            ),
        };
    }

    SoilWaterOutcome {
        passed: true,
        fit: ph_fit,
        drought_penalty,
        limiting: None,
    }
}
