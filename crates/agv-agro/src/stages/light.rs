//! The light gate, stage 2 of Decision Record 10, from `src/recommend/stages/light-gate.ts`: the
//! light a bed gets at a crop's own height over the months the crop could be in the ground at this
//! site, against the crop's floor, its two ceilings and the design limit on the shade panels may
//! cast, with the bonus a shade-benefiting crop earns on a hot, water-limited site.
//!
//! It's the one gate read per bed. Decision Record 2.7 keeps every climate gate on the site's own
//! figures, because the measured under-panel temperature effects contradict each other between
//! climates. The sums run in the TypeScript's order, so the season means agree to the last digit

use std::borrow::Cow;

use agv_sim::units::relative_shade_ratio;
use serde::{Deserialize, Serialize};

use super::climate::growing_window_for;
use crate::cited::{unsourced_claim, Cited};
use crate::clock::{
    forward_days, months_in_window, season_anchors, wrap_day_of_year, MONTH_LENGTH_DAYS,
    MONTH_NAMES, MONTH_START_DAY,
};
use crate::text::to_fixed;
use crate::types::{
    BedLight, BedLightAtHeight, Crop, ExceedancePercentile, GrowingWindow, LifeCycle,
    LimitingFactor, LimitingFactorKind, PipelineStage, SeasonLight, Site,
};
use crate::water::shade_benefit_status_of;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LightGateOutcome {
    pub passed: bool,
    pub light: SeasonLight,
    pub fit: f64,
    pub shade_benefit_bonus: f64,
    pub limiting: Option<LimitingFactor>,
}

/// Heat days at or above this count make panel shade a meaningful mitigation
pub const HEAT_DAY_BONUS_THRESHOLD: u32 = 30;

/// The heat-day count at which the bonus reaches its full size
pub const HEAT_DAY_BONUS_SATURATION: u32 = 90;

/// The most the shade benefit adds to a crop's light score
pub const MAX_SHADE_BENEFIT_BONUS: f64 = 0.15;

/// The three figures the shade-benefit bonus is built from, `{ maxBonus, heatDayThreshold,
/// heatDaySaturation }` in the TypeScript
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ShadeBenefitBonusFigures {
    pub max_bonus: f64,
    pub heat_day_threshold: u32,
    pub heat_day_saturation: u32,
}

/// The three figures are this app's own, declared unsourced so they reach the sources step's
/// ledger beside the ranking weights and the crowding penalty. The TypeScript's
/// `SHADE_BENEFIT_BONUS_CLAIM`, a function here because the record holds strings (Decision
/// Record 23)
pub fn shade_benefit_bonus_claim() -> Cited<ShadeBenefitBonusFigures> {
    unsourced_claim(
        ShadeBenefitBonusFigures {
            max_bonus: MAX_SHADE_BENEFIT_BONUS,
            heat_day_threshold: HEAT_DAY_BONUS_THRESHOLD,
            heat_day_saturation: HEAT_DAY_BONUS_SATURATION,
        },
        "The shade-benefit bonus (at most 0.15 of the light score, rising as heat days above 30 C go from 30 to 90) is a design choice of this app. Studies report where a shade benefit appears, and no cited study sets its size for a given count of heat days",
        None,
    )
}

/// `values[month - 1] ?? 0`: a month from 1 to 12 read off a January-first list
fn month_value(values: &[f64], month: u32) -> f64 {
    month
        .checked_sub(1)
        .and_then(|index| values.get(index as usize))
        .copied()
        .unwrap_or(0.0)
}

/// The month's name, or `month 13` for one past December, as the TypeScript's
/// `` MONTH_NAMES[month - 1] ?? `month ${String(month)}` `` reads it
fn month_name(month: u32) -> String {
    month
        .checked_sub(1)
        .and_then(|index| MONTH_NAMES.get(index as usize))
        .map_or_else(|| format!("month {month}"), |name| (*name).to_owned())
}

/// The share of its full height at which a crop that grows up from the soil each year is read all
/// season, this app's own figure. A top that climbs evenly from June to the start of August and
/// stands through September gets, over that season, the light of this height to within a point of
/// the open sky's. Where the climb runs through August it can be 3 points off
const GROWING_HEIGHT_SHARE: f64 = 0.75;

/// How high above the ground a crop meets a bed's light: the bed's soil plus the crop's typical
/// height, whole for a tree or a shrub, which stands at it all season
fn reading_height_m(light: &BedLight, crop: &Crop) -> f64 {
    let share = match crop.life_cycle {
        LifeCycle::WoodyPerennial => 1.0,
        LifeCycle::Annual | LifeCycle::Biennial | LifeCycle::Perennial => GROWING_HEIGHT_SHARE,
    };
    light.raised_height_m + crop.footprint.height_m.typical_m * share
}

/// The bed's light as a crop meets it. A crop's leaves stand above the soil, so the mean light,
/// with and without the surroundings' share, is read at the crop's own height (`reading_height_m`)
/// on the straight line between the two planes around it, the ground standing for the plane at
/// 0 m. A crop above the highest plane reads that plane's figures. The shade ratio follows the new
/// mean, and every other figure stays the ground's, which nothing that judges a crop reads. The
/// answer holds no planes, so reading it again changes nothing, and a light with none is borrowed
/// as it is
pub fn light_for_crop<'a>(light: &'a BedLight, crop: &Crop) -> Cow<'a, BedLight> {
    if light.at_heights.is_empty() {
        return Cow::Borrowed(light);
    }
    let height_m = reading_height_m(light, crop);
    let ground = BedLightAtHeight {
        height_m: 0.0,
        monthly_mean_dli_mol_m2_day: light.monthly_mean_dli_mol_m2_day,
        monthly_baked_mean_dli_mol_m2_day: light.monthly_baked_mean_dli_mol_m2_day,
    };
    // the planes run from the lowest, so the ones at or under the crop's top come first
    let next = light
        .at_heights
        .partition_point(|plane| plane.height_m <= height_m);
    let below = next
        .checked_sub(1)
        .and_then(|index| light.at_heights.get(index))
        .unwrap_or(&ground);
    let (above, share) = match light.at_heights.get(next) {
        Some(above) => (
            above,
            (height_m - below.height_m) / (above.height_m - below.height_m),
        ),
        None => (below, 0.0),
    };
    let between = |from: &[f64; 12], to: &[f64; 12]| -> [f64; 12] {
        std::array::from_fn(|month| from[month] + (to[month] - from[month]) * share)
    };
    let mean = between(
        &below.monthly_mean_dli_mol_m2_day,
        &above.monthly_mean_dli_mol_m2_day,
    );
    Cow::Owned(BedLight {
        monthly_mean_dli_mol_m2_day: mean,
        monthly_baked_mean_dli_mol_m2_day: between(
            &below.monthly_baked_mean_dli_mol_m2_day,
            &above.monthly_baked_mean_dli_mol_m2_day,
        ),
        monthly_rsr: std::array::from_fn(|month| {
            relative_shade_ratio(mean[month], light.monthly_open_sky_dli_mol_m2_day[month])
        }),
        at_heights: Vec::new(),
        ..light.clone()
    })
}

/// The months of the crop's catalog window that reach at least one day into the site's own season
/// for this crop: from the last spring freeze, brought forward for a crop hardy enough to be sown
/// before it (a negative `frost_offset_days`, the sign the calendar's planting floor reads), to the
/// first fall freeze. Membership is a forward distance from the season's own start, so a season
/// that crosses December 31, as a southern-hemisphere one does, still reads right. A frost-free
/// site skips nothing, since no month there is measured against a frost that never comes, and a
/// window the season would empty is read whole, so no crop is refused on a check with nothing left
/// in it. The months count from 1
fn season_months_for(
    crop: &Crop,
    site: &Site,
    window: GrowingWindow,
    percentile: ExceedancePercentile,
) -> Vec<u32> {
    let months: Vec<u32> = months_in_window(window)
        .into_iter()
        .map(|month| month + 1)
        .collect();
    let anchors = season_anchors(site, percentile);
    if anchors.frost_free {
        return months;
    }
    let season_start =
        wrap_day_of_year(anchors.last_spring_freeze + crop.frost_offset_days.min(0.0));
    let span = forward_days(season_start, anchors.first_fall_freeze);
    let touches_season = |month: u32| {
        let index = month as usize - 1;
        let first = MONTH_START_DAY[index] + 1;
        let last = first + MONTH_LENGTH_DAYS[index] - 1;
        (first..=last).any(|day| forward_days(season_start, f64::from(day)) <= span)
    };
    let kept: Vec<u32> = months
        .iter()
        .copied()
        .filter(|&month| touches_season(month))
        .collect();
    if kept.is_empty() {
        months
    } else {
        kept
    }
}

/// Season light for one crop in one bed, over only the months of the crop's own growing window
/// that the site's own season reaches (`season_months_for`). Cumulative RSR is the day-weighted
/// photon deficit across those months, the quantity the Laub curves are defined on. `baked_rsr` is
/// the same deficit read off the bake's own mean, before the surroundings answer, and it's the
/// share the design ceiling reads
pub fn season_light_for(
    crop: &Crop,
    light: &BedLight,
    site: &Site,
    percentile: ExceedancePercentile,
) -> SeasonLight {
    let light: &BedLight = &light_for_crop(light, crop);
    let window = growing_window_for(crop, site.location.latitude_deg);
    let months = season_months_for(crop, site, window, percentile);
    let ceiling = crop
        .light
        .dli_max_before_disorder_mol_m2_day
        .as_ref()
        .map(|ceiling| *ceiling.value());

    let mut weighted_dli = 0.0;
    let mut under_array_mol = 0.0;
    let mut baked_mol = 0.0;
    let mut open_sky_mol = 0.0;
    let mut days = 0;
    let mut min_monthly = f64::INFINITY;
    let mut max_monthly = f64::NEG_INFINITY;
    let mut days_above_ceiling = 0;

    for &month in &months {
        let month_days = MONTH_LENGTH_DAYS
            .get(month as usize - 1)
            .copied()
            .unwrap_or(30);
        let weight = f64::from(month_days);
        let mean = month_value(&light.monthly_mean_dli_mol_m2_day, month);
        let open = month_value(&light.monthly_open_sky_dli_mol_m2_day, month);
        let floor = month_value(&light.monthly_min_dli_mol_m2_day, month);
        weighted_dli += mean * weight;
        under_array_mol += mean * weight;
        baked_mol += month_value(&light.monthly_baked_mean_dli_mol_m2_day, month) * weight;
        open_sky_mol += open * weight;
        days += month_days;
        min_monthly = min_monthly.min(floor);
        max_monthly = max_monthly.max(mean);
        if ceiling.is_some_and(|ceiling| mean > ceiling) {
            days_above_ceiling += month_days;
        }
    }

    let deficit = |mol: f64| {
        let shade = if open_sky_mol <= 0.0 {
            0.0
        } else {
            1.0 - mol / open_sky_mol
        };
        shade.clamp(0.0, 1.0)
    };
    SeasonLight {
        bed_id: light.bed_id.clone(),
        window,
        mean_dli_mol_m2_day: if days == 0 {
            0.0
        } else {
            weighted_dli / f64::from(days)
        },
        min_monthly_dli_mol_m2_day: if min_monthly.is_finite() {
            min_monthly
        } else {
            0.0
        },
        max_monthly_dli_mol_m2_day: if max_monthly.is_finite() {
            max_monthly
        } else {
            0.0
        },
        cumulative_rsr: deficit(under_array_mol),
        baked_rsr: deficit(baked_mol),
        days_above_disorder_ceiling: days_above_ceiling,
    }
}

/// How well the season's mean light suits the crop, 0 to 1: rising from the floor to the target,
/// then marked down past the disorder ceiling by the share it overshoots, at most by half. The
/// floor test is the one the refusal makes, so a bed exactly at the floor is on the same side in
/// both: admitted, at the bottom of its band, scoring 0 on light
pub fn dli_fit(
    season_light: &SeasonLight,
    min_mol_m2_day: f64,
    target_mol_m2_day: f64,
    disorder_ceiling_mol_m2_day: Option<f64>,
) -> f64 {
    let mean = season_light.mean_dli_mol_m2_day;
    if mean < min_mol_m2_day {
        return 0.0;
    }
    let span = target_mol_m2_day - min_mol_m2_day;
    let rising = if span <= 0.0 {
        1.0
    } else {
        ((mean - min_mol_m2_day) / span).clamp(0.0, 1.0)
    };
    let Some(ceiling) = disorder_ceiling_mol_m2_day.filter(|&ceiling| mean > ceiling) else {
        return rising;
    };
    let overshoot = (mean - ceiling) / ceiling.max(1.0);
    (rising * (1.0 - overshoot.min(0.5))).clamp(0.0, 1.0)
}

/// The design ceiling reads the bake's own share of the shade, the panels and anything drawn,
/// before the surroundings answer. Its source limits the shading PV systems cause, and a fence
/// isn't a panel (Decision Record 25)
pub fn rsr_within_design_ceiling(season_light: &SeasonLight, max_design_rsr: f64) -> bool {
    season_light.baked_rsr <= max_design_rsr
}

/// The shade-benefit bonus scales with the graded water-limitation index, with heat days and with
/// the shade the bed has. The mechanism is relieved heat and evaporative stress, so the bonus stays
/// at 0 on a cool humid site and reaches its full size only where rainfall covers none of season
/// demand (Decision Record 6).
///
/// The bonus claims that shade helps this crop here, so a bed with no shade has nothing to award.
/// Paid on site heat and water alone, it handed the full bonus to every shade-tolerant crop in open
/// sun: measured at Phoenix on a bed reading 42 mol/m2/d at a cumulative RSR of 0.02, that put
/// ramps, an eastern North American woodland ephemeral, above okra, cowpea and sorghum, which beat
/// it on climate fit 0.840 to 0.700 and lost on a 0.114 bonus they couldn't receive. Scaling by
/// `cumulative_rsr` uses the quantity the Laub curves are defined on and `max_design_rsr` is
/// written in, so the bonus grows with the shade as the yield response it stands for does
pub fn shade_benefit_bonus(crop: &Crop, site: &Site, season_light: &SeasonLight) -> f64 {
    if !crop.light.shade_benefiting_when_water_limited {
        return 0.0;
    }
    let water = shade_benefit_status_of(&site.water_limitation);
    if !water.active {
        return 0.0;
    }
    if site.heat_days_above_30c < f64::from(HEAT_DAY_BONUS_THRESHOLD) {
        return 0.0;
    }
    let span = f64::from(HEAT_DAY_BONUS_SATURATION - HEAT_DAY_BONUS_THRESHOLD);
    let heat =
        ((site.heat_days_above_30c - f64::from(HEAT_DAY_BONUS_THRESHOLD)) / span).clamp(0.0, 1.0);
    let shade = season_light.cumulative_rsr.clamp(0.0, 1.0);
    heat * water.scale * shade * MAX_SHADE_BENEFIT_BONUS
}

/// A refusal or an advisory from the light gate
fn limit(
    cause: LimitingFactorKind,
    membership: f64,
    explanation: String,
) -> Option<LimitingFactor> {
    Some(LimitingFactor {
        stage: PipelineStage::LightGate,
        cause,
        membership,
        explanation,
    })
}

/// Stage 2 of Decision Record 10, for one crop in one bed. It refuses, in this order, a month of the
/// season whose mean sits below the crop's floor, a bed the bake shades past the design ceiling and
/// a season mean at or above the survival ceiling. A whole month above the disorder ceiling passes
/// with an advisory, since the crop has already passed and the bed is no reason to move it
pub fn light_gate(
    crop: &Crop,
    light: &BedLight,
    site: &Site,
    percentile: ExceedancePercentile,
) -> LightGateOutcome {
    let light: &BedLight = &light_for_crop(light, crop);
    let season_light = season_light_for(crop, light, site, percentile);
    let minimum = *crop.light.dli_min_mol_m2_day.value();
    let target = *crop.light.dli_target_mol_m2_day.value();
    let ceiling = crop
        .light
        .dli_max_before_disorder_mol_m2_day
        .as_ref()
        .map(|ceiling| *ceiling.value());
    let fit = dli_fit(&season_light, minimum, target, ceiling);
    let bonus = shade_benefit_bonus(crop, site, &season_light);
    // the same months `season_light` was built from, so the floor check below and the ceiling
    // search further down read what the fit was scored on
    let months = season_months_for(crop, site, season_light.window, percentile);

    for &month in &months {
        let mean = month_value(&light.monthly_mean_dli_mol_m2_day, month);
        if mean < minimum {
            return LightGateOutcome {
                passed: false,
                light: season_light,
                fit,
                shade_benefit_bonus: bonus,
                limiting: limit(
                    LimitingFactorKind::DliMinimum { month },
                    (mean / minimum.max(1.0)).clamp(0.0, 1.0),
                    format!(
                        "Only {} mol/m²/d reaches this crop's height in {}, and the crop needs at least {}",
                        to_fixed(mean, 1),
                        month_name(month),
                        to_fixed(minimum, 1),
                    ),
                ),
            };
        }
    }

    let max_design_rsr = *crop.light.max_design_rsr.value();
    if !rsr_within_design_ceiling(&season_light, max_design_rsr) {
        let limiting = limit(
            LimitingFactorKind::MaxDesignRsr,
            (max_design_rsr / season_light.baked_rsr.max(0.001)).clamp(0.0, 1.0),
            format!(
                "Panels and anything drawn take {} percent of the light at this crop's height over the season, above the {} percent limit set for this kind of crop",
                to_fixed(season_light.baked_rsr * 100.0, 0),
                to_fixed(max_design_rsr * 100.0, 0),
            ),
        );
        return LightGateOutcome {
            passed: false,
            light: season_light,
            fit,
            shade_benefit_bonus: bonus,
            limiting,
        };
    }

    let survival_ceiling = crop
        .light
        .dli_max_before_survival_loss_mol_m2_day
        .as_ref()
        .map(|ceiling| *ceiling.value());
    let mean = season_light.mean_dli_mol_m2_day;
    if let Some(survival_ceiling) = survival_ceiling.filter(|&survival| mean >= survival) {
        let limiting = limit(
            LimitingFactorKind::DliSurvivalCeiling,
            (survival_ceiling / mean.max(0.001)).clamp(0.0, 1.0),
            format!(
                "The light at this crop's height averages {} mol/m²/d over the season, at or above the {} at which a field study saw this plant's survival fall",
                to_fixed(mean, 1),
                to_fixed(survival_ceiling, 1),
            ),
        );
        return LightGateOutcome {
            passed: false,
            light: season_light,
            fit,
            shade_benefit_bonus: bonus,
            limiting,
        };
    }

    // a whole month of the crop's window whose mean sits above the ceiling. The counter adds month
    // lengths, so it reads 0 or at least 28
    if let Some(ceiling) = ceiling.filter(|_| season_light.days_above_disorder_ceiling > 0) {
        let offender = months
            .iter()
            .copied()
            .find(|&month| month_value(&light.monthly_mean_dli_mol_m2_day, month) > ceiling);
        let month = offender.or_else(|| months.first().copied()).unwrap_or(1);
        return LightGateOutcome {
            passed: true,
            light: season_light,
            fit,
            shade_benefit_bonus: bonus,
            limiting: limit(
                LimitingFactorKind::DliDisorderCeiling { month },
                fit,
                format!(
                    "The light at this crop's height averages above {} mol/m²/d for a whole month, where greenhouse trials saw tipburn in lettuce. Outdoors the cultivar and the airflow matter more than the number, so treat it as a reason to pick a variety that resists tipburn or to sow earlier",
                    to_fixed(ceiling, 0),
                ),
            ),
        };
    }

    LightGateOutcome {
        passed: true,
        light: season_light,
        fit,
        shade_benefit_bonus: bonus,
        limiting: None,
    }
}
