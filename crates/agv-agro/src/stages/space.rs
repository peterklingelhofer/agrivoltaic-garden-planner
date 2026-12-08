//! Whether a crop fits a bed, from `src/recommend/stages/space.ts`: its canopy tier under the
//! arrays, how crowded it grows at catalog spacing, its mature footprint against the bed's area and
//! its roots against the bed's soil.
//!
//! The arithmetic is the TypeScript's in its order, with `powi` for `** 2` and `powf` for `** 0.8`
//! as `water/` maps them. `f64::min` and `max` stand for `Math.min` and `Math.max`, which differ
//! only on a NaN, and no catalog crop or drawn bed holds one. The clearance comes from `agv-sim`
//! through the array's `From` conversion, so the physics has one geometry

use std::f64::consts::PI;

use agv_sim::geometry::{self as sim, edge_reach_m};
use serde::{Deserialize, Serialize};

use crate::cited::{unsourced_claim, Cited};
use crate::types::{
    Bed, CanopyTier, Crop, LimitingFactor, LimitingFactorKind, PipelineStage, PvArray,
};
use crate::water::to_fixed;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SpaceOutcome {
    pub passed: bool,
    pub tier: CanopyTier,
    pub crowding_index: f64,
    pub shades_panels: bool,
    pub limiting: Option<LimitingFactor>,
}

/// Fraction of the array clearance height a plant may reach before it shades the modules
pub const PANEL_SHADING_HEIGHT_FRACTION: f64 = 0.85;

const MAX_CROWDING_YIELD_PENALTY: f64 = 0.45;

/// The most crowding at catalog spacing may cost a crop, declared unsourced so it appears in the
/// provenance ledger: no work in the corpus measures a garden bed's yield against its planting
/// density, and the index it scales is this app's own too
pub fn max_crowding_yield_penalty() -> Cited<f64> {
    unsourced_claim(
        MAX_CROWDING_YIELD_PENALTY,
        "The most that crowding may cost a crop, 45 percent at a crowding index of 2, is this app’s own figure. No cited source measures a garden bed’s yield against its planting density. The crowding index is this app’s own as well: the overlap of catalog spacings plus the bed’s own area limit",
        None,
    )
}

/// The soil depth below which a crop's roots are refused outright, in meters.
///
/// A crop's `max_effective_depth_m` is FAO-56 Table 22's Zr, the effective rooting depth for
/// water-balance work, and the table's own note says the smaller values apply in restricted
/// soils: it's not a minimum soil depth, and tomatoes grow in 30 cm of soil. So a bed shallower
/// than the roots would reach LIMITS a crop, which the ranking reports as marginal with the
/// reason, and only a bed shallower than this refuses it (Decision Record 16). A tray of seed
/// compost isn't a bed
pub const ROOT_DEPTH_FLOOR_M: f64 = 0.2;

/// The crop's width in its `target_year`, reaching the typical mature width at `years_to_mature`
/// and never less than 15 percent of it. A crop with no maturing time is full width at once
pub fn mature_width_at(crop: &Crop, target_year: f64) -> f64 {
    match crop.footprint.years_to_mature {
        None => crop.footprint.width_m.typical_m,
        Some(years) if years <= 0.0 => crop.footprint.width_m.typical_m,
        Some(years) => crop.footprint.width_m.typical_m * (target_year / years).clamp(0.15, 1.0),
    }
}

/// The crop's height in its `target_year`, grown as `mature_width_at` grows its width
pub fn mature_height_at(crop: &Crop, target_year: f64) -> f64 {
    match crop.footprint.years_to_mature {
        None => crop.footprint.height_m.typical_m,
        Some(years) if years <= 0.0 => crop.footprint.height_m.typical_m,
        Some(years) => crop.footprint.height_m.typical_m * (target_year / years).clamp(0.15, 1.0),
    }
}

/// Each plant is an exclusion disc of radius spacing/2. The index is the share of a plant's own
/// area that its neighbors overlap when the bed is filled at catalog spacing, plus the share of the
/// bed one plant's square of spacing takes, held between 0 and 2
pub fn crowding_index(crop: &Crop, bed: &Bed) -> f64 {
    let spacing_m = crop.spacing.equidistant_cm / 100.0;
    if spacing_m <= 0.0 {
        return 0.0;
    }
    let own_area = PI * (spacing_m / 2.0).powi(2);
    let canopy_area = PI * (crop.footprint.width_m.typical_m / 2.0).powi(2);
    let overlap = (canopy_area - own_area).max(0.0);
    let area_limit = if bed.area_m2 <= 0.0 {
        1.0
    } else {
        (spacing_m.powi(2) / bed.area_m2).max(0.0)
    };
    (overlap / own_area + area_limit).clamp(0.0, 2.0)
}

/// The share of yield crowding takes, rising as the 0.8 power of half the index to the whole of
/// `max_crowding_yield_penalty` at an index of 2
pub fn crowding_yield_penalty(index: f64) -> f64 {
    (index / 2.0).clamp(0.0, 1.0).powf(0.8) * MAX_CROWDING_YIELD_PENALTY
}

/// The lowest any panel edge comes, which on a tracker is its lower edge at the stop. Infinite
/// with no array, so no plant reaches it
fn clearance_of(arrays: &[PvArray]) -> f64 {
    let lowest = arrays.iter().fold(f64::INFINITY, |lowest, array| {
        lowest.min(edge_reach_m(&sim::PvArray::from(array)).0)
    });
    if lowest.is_finite() {
        lowest
    } else {
        f64::INFINITY
    }
}

/// TEK (traditional ecological knowledge) rule 1, vertical stratification: two to four explicit
/// tiers keyed to the light level under the array. Tier follows mature height relative to the
/// array clearance
pub fn assign_canopy_tier(crop: &Crop, arrays: &[PvArray]) -> CanopyTier {
    let height = crop.footprint.height_m.typical_m;
    let clearance = clearance_of(arrays);
    if clearance.is_finite() && height >= clearance {
        CanopyTier::Overstory
    } else if height >= 2.0 {
        CanopyTier::MidCanopy
    } else if height >= 0.6 {
        CanopyTier::Shrub
    } else {
        CanopyTier::HerbGround
    }
}

/// Stage 4 of Decision Record 10. A crop whose mature spread covers more ground than the bed has
/// is refused. Roots that would go deeper than the bed's soil limit the crop, with the reason and
/// how close it came, and only a bed shallower than `ROOT_DEPTH_FLOOR_M` refuses it (Decision
/// Record 16)
pub fn space_stage(crop: &Crop, bed: &Bed, arrays: &[PvArray], target_year: f64) -> SpaceOutcome {
    let tier = assign_canopy_tier(crop, arrays);
    let index = crowding_index(crop, bed);
    let width = mature_width_at(crop, target_year);
    let height = mature_height_at(crop, target_year);
    let clearance = clearance_of(arrays);
    let shades_panels = clearance.is_finite() && height > clearance * PANEL_SHADING_HEIGHT_FRACTION;

    let footprint_area = PI * (width / 2.0).powi(2);
    if footprint_area > bed.area_m2 {
        return SpaceOutcome {
            passed: false,
            tier,
            crowding_index: index,
            shades_panels,
            limiting: Some(LimitingFactor {
                stage: PipelineStage::SpaceStructure,
                cause: LimitingFactorKind::Footprint,
                membership: (bed.area_m2 / footprint_area.max(0.01)).clamp(0.0, 1.0),
                explanation: format!(
                    "At year {target_year} this crop spreads to about {} m across, more than the {} square meter bed can hold",
                    to_fixed(width, 1),
                    to_fixed(bed.area_m2, 1),
                ),
            }),
        };
    }

    let effective_depth = (bed.soil.effective_depth_m + bed.raised_height_m).min(99.0);
    let root_depth = crop.roots.max_effective_depth_m;
    if root_depth > effective_depth {
        let shallow = effective_depth < ROOT_DEPTH_FLOOR_M;
        let explanation = if shallow {
            format!(
                "This bed offers {} m of soil, less than the {} m minimum for a bed, and roots would reach {} m in deep soil",
                to_fixed(effective_depth, 2),
                to_fixed(ROOT_DEPTH_FLOOR_M, 2),
                to_fixed(root_depth, 2),
            )
        } else {
            format!(
                "Roots would reach {} m in deep soil and this bed offers {} m, so it will need watering more often",
                to_fixed(root_depth, 2),
                to_fixed(effective_depth, 2),
            )
        };
        return SpaceOutcome {
            passed: !shallow,
            tier,
            crowding_index: index,
            shades_panels,
            limiting: Some(LimitingFactor {
                stage: PipelineStage::SpaceStructure,
                cause: LimitingFactorKind::RootDepth,
                membership: (effective_depth / root_depth).clamp(0.0, 1.0),
                explanation,
            }),
        };
    }

    SpaceOutcome {
        passed: true,
        tier,
        crowding_index: index,
        shades_panels,
        limiting: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `toFixed`'s own answers, read off JavaScript, at the ties where Rust's formatter alone
    /// rounds to the even neighbor and at the near ties it rounds the same way
    #[test]
    fn prints_one_and_two_decimals_as_to_fixed_does() {
        let cases = [
            (0.125, 2, "0.13"),
            (0.375, 2, "0.38"),
            (-0.125, 2, "-0.13"),
            (1.005, 2, "1.00"),
            (1.115, 2, "1.11"),
            (0.25, 1, "0.3"),
            (1.25, 1, "1.3"),
            (0.15, 1, "0.1"),
            (3.524, 1, "3.5"),
            (652.5, 0, "653"),
            (-0.001, 2, "-0.00"),
            (-0.0, 2, "0.00"),
            (0.3, 2, "0.30"),
        ];
        for (value, digits, printed) in cases {
            assert_eq!(
                to_fixed(value, digits),
                printed,
                "{value} to {digits} places"
            );
        }
    }
}
